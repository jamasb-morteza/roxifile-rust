use crate::domains::identity;
use crate::domains::storage::dto::mesh::validate_label;
use crate::domains::storage::dto::s3::{
    CreateS3ConnectionDto, S3ConnectionSummary, UpdateS3ConnectionPolicyDto, mask_access_key, validate_bucket_name,
    validate_optional_quota, validate_region,
};
use crate::domains::storage::services::s3 as svc;
use crate::models::{S3StorageConnection, S3StorageConnectionPolicy, User};
use laravel::auth::Authorizable;
use laravel::model::{create, update};

fn map_s3_model(conn: S3StorageConnection) -> S3ConnectionSummary {
    S3ConnectionSummary {
        id: conn.id.to_string(),
        label: conn.label,
        endpoint_url: conn.endpoint_url,
        region: conn.region,
        bucket: conn.bucket,
        key_prefix: conn.key_prefix,
        access_key_id_masked: mask_access_key(&conn.access_key_id),
        path_style: conn.path_style,
        enabled: conn.enabled,
        quota_bytes: conn.quota_bytes.map(|q| q.to_string()),
        last_probe_ok: conn.last_probe_ok,
        last_probe_at_unix: conn.last_probe_at.map(|ts| ts.as_second().to_string()),
    }
}

pub(crate) async fn list_s3_for_owner(owner_id: i64) -> laravel::Result<Vec<S3ConnectionSummary>> {
    let uid = u64::try_from(owner_id).map_err(|_| laravel::abort_with(400, "Invalid owner."))?;
    let rows = S3StorageConnection::query()
        .filter(S3StorageConnection::user_id.eq(uid))
        .order_by(S3StorageConnection::id.desc())
        .limit(20)
        .get()
        .await?;
    Ok(rows.into_iter().map(map_s3_model).collect())
}

pub(crate) async fn list_s3_connections(user: &User) -> laravel::Result<Vec<S3ConnectionSummary>> {
    let owner = identity::owner(user)?;
    list_s3_for_owner(owner).await
}

pub(crate) async fn create_s3_connection(
    user: &User,
    dto: CreateS3ConnectionDto,
) -> laravel::Result<S3ConnectionSummary> {
    let owner = identity::owner(user)?;
    let label = validate_label(&dto.label, "S3 connection label")?;
    let endpoint = svc::validate_s3_endpoint(&dto.endpoint_url)?;
    let endpoint_str = endpoint.as_str().trim_end_matches('/').to_owned();
    let region = validate_region(&dto.region)?;
    let bucket = validate_bucket_name(&dto.bucket)?;
    let prefix = dto.key_prefix.trim().trim_matches('/').to_owned();
    if prefix.chars().count() > 255 || prefix.contains('\0') {
        return Err(laravel::abort_with(422, "Invalid S3 key prefix."));
    }
    let access_key = dto.access_key_id.trim();
    let secret_key = dto.secret_access_key.trim();
    if access_key.is_empty() || access_key.len() > 255 || secret_key.is_empty() || secret_key.len() > 512 {
        return Err(laravel::abort_with(422, "Invalid S3 credentials."));
    }
    let quota_bytes = validate_optional_quota(dto.quota_bytes)?;

    let created = create!(S3StorageConnection {
        user,
        label,
        endpoint_url: endpoint_str,
        region,
        bucket,
        key_prefix: prefix,
        access_key_id: access_key.to_owned(),
        secret_access_key: secret_key.to_owned(),
        path_style: dto.path_style,
        quota_bytes,
    })
    .await?;

    crate::observability::cache::request_invalidation(crate::events::CacheInvalidationScope::StorageCapabilities {
        owner,
    })
    .await;
    let _ = crate::events::StorageNetworkUpdated {
        user_id: owner,
        provider: "s3".to_owned(),
        action: "created".to_owned(),
        resource_id: created.id,
    }
    .dispatch()
    .await;
    Ok(map_s3_model(created))
}

pub(crate) async fn probe_s3_connection(user: &User, conn_id: i64) -> laravel::Result<S3ConnectionSummary> {
    let owner = identity::owner(user)?;
    if conn_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid S3 connection identifier."));
    }
    let Some(mut conn) = S3StorageConnection::find(conn_id).await? else {
        return Err(laravel::abort_with(404, "S3 connection not found."));
    };
    if !user.can(S3StorageConnectionPolicy::update, &conn).await? {
        return Err(laravel::abort_with(404, "S3 connection not found."));
    }

    let cfg = svc::S3ClientConfig {
        endpoint_url: conn.endpoint_url.clone(),
        region: conn.region.clone(),
        bucket: conn.bucket.clone(),
        key_prefix: conn.key_prefix.clone(),
        access_key_id: conn.access_key_id.clone(),
        secret_access_key: conn.secret_access_key.clone(),
        path_style: conn.path_style,
    };
    let ok = svc::probe_bucket(&cfg).await;

    let now = laravel::now().timestamp();
    update!(conn {
        last_probe_ok: Some(ok),
        last_probe_at: Some(now),
        updated_at: now,
    })
    .await?;

    crate::observability::cache::request_invalidation(crate::events::CacheInvalidationScope::StorageCapabilities {
        owner,
    })
    .await;
    let _ = crate::events::StorageNetworkUpdated {
        user_id: owner,
        provider: "s3".to_owned(),
        action: "probed".to_owned(),
        resource_id: conn.id,
    }
    .dispatch()
    .await;
    Ok(map_s3_model(conn))
}

pub(crate) async fn update_s3_connection_policy(
    user: &User,
    conn_id: i64,
    dto: UpdateS3ConnectionPolicyDto,
) -> laravel::Result<S3ConnectionSummary> {
    let owner = identity::owner(user)?;
    if conn_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid S3 connection identifier."));
    }
    let quota_bytes = validate_optional_quota(dto.quota_bytes)?;
    let Some(mut conn) = S3StorageConnection::find(conn_id).await? else {
        return Err(laravel::abort_with(404, "S3 connection not found."));
    };
    if !user.can(S3StorageConnectionPolicy::update, &conn).await? {
        return Err(laravel::abort_with(404, "S3 connection not found."));
    }

    let next_enabled = dto.enabled.unwrap_or(conn.enabled);
    let next_quota = if dto.clear_quota {
        None
    } else if quota_bytes.is_some() {
        quota_bytes
    } else {
        conn.quota_bytes
    };
    update!(conn {
        enabled: next_enabled,
        quota_bytes: next_quota,
        updated_at: laravel::now(),
    })
    .await?;

    crate::observability::cache::request_invalidation(crate::events::CacheInvalidationScope::StorageCapabilities {
        owner,
    })
    .await;
    let _ = crate::events::StorageNetworkUpdated {
        user_id: owner,
        provider: "s3".to_owned(),
        action: "updated".to_owned(),
        resource_id: conn.id,
    }
    .dispatch()
    .await;
    Ok(map_s3_model(conn))
}

pub(crate) async fn delete_s3_connection(user: &User, conn_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if conn_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid S3 connection identifier."));
    }
    let Some(conn) = S3StorageConnection::find(conn_id).await? else {
        return Err(laravel::abort_with(404, "S3 connection not found."));
    };
    if !user.can(S3StorageConnectionPolicy::delete, &conn).await? {
        return Err(laravel::abort_with(404, "S3 connection not found."));
    }
    let deleted_id = conn.id;
    conn.delete().await?;
    crate::observability::cache::request_invalidation(crate::events::CacheInvalidationScope::StorageCapabilities {
        owner,
    })
    .await;
    let _ = crate::events::StorageNetworkUpdated {
        user_id: owner,
        provider: "s3".to_owned(),
        action: "deleted".to_owned(),
        resource_id: deleted_id,
    }
    .dispatch()
    .await;
    Ok(())
}
