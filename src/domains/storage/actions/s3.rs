use crate::domains::identity;
use crate::domains::storage::dto::mesh::validate_label;
use crate::domains::storage::dto::s3::{
    CreateS3ConnectionDto, S3ConnectionSummary, UpdateS3ConnectionPolicyDto, mask_access_key, validate_bucket_name,
    validate_optional_quota, validate_region,
};
use crate::domains::storage::services::s3 as svc;
use crate::models::User;
use laravel::db;

fn map_s3_row(row: &laravel::db::Row) -> laravel::Result<S3ConnectionSummary> {
    let raw_key: String = row.try_get("access_key_id")?;
    Ok(S3ConnectionSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        label: row.try_get("label")?,
        endpoint_url: row.try_get("endpoint_url")?,
        region: row.try_get("region")?,
        bucket: row.try_get("bucket")?,
        key_prefix: row.try_get("key_prefix")?,
        access_key_id_masked: mask_access_key(&raw_key),
        path_style: row.try_get("path_style")?,
        enabled: row.try_get("enabled")?,
        quota_bytes: row.try_get::<Option<i64>>("quota_bytes")?.map(|q| q.to_string()),
        last_probe_ok: row.try_get("last_probe_ok")?,
        last_probe_at_unix: row
            .try_get::<Option<i64>>("last_probe_at_unix")?
            .map(|ts| ts.to_string()),
    })
}

pub(crate) async fn list_s3_for_owner(owner_id: i64) -> laravel::Result<Vec<S3ConnectionSummary>> {
    let rows = db::query!(
        "SELECT id, label, endpoint_url, region, bucket, key_prefix, access_key_id,
                path_style, enabled, quota_bytes, last_probe_ok,
                floor(extract(epoch FROM last_probe_at))::bigint AS last_probe_at_unix
         FROM s3_storage_connections
         WHERE user_id = {owner_id}
         ORDER BY id DESC
         LIMIT 20"
    )
    .select()
    .await?;
    rows.iter().map(map_s3_row).collect()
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

    let row = db::query!(
        "INSERT INTO s3_storage_connections
         (user_id, label, endpoint_url, region, bucket, key_prefix, access_key_id, secret_access_key, path_style, quota_bytes)
         VALUES ({owner}, {label}, {endpoint_str}, {region}, {bucket}, {prefix}, {access_key}, {secret_key}, {dto.path_style}, {quota_bytes})
         RETURNING id, label, endpoint_url, region, bucket, key_prefix, access_key_id,
                   path_style, enabled, quota_bytes, last_probe_ok,
                   floor(extract(epoch FROM last_probe_at))::bigint AS last_probe_at_unix"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Failed to save S3 connection."))?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    map_s3_row(&row)
}

pub(crate) async fn probe_s3_connection(user: &User, conn_id: i64) -> laravel::Result<S3ConnectionSummary> {
    let owner = identity::owner(user)?;
    if conn_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid S3 connection identifier."));
    }
    let row = db::query!(
        "SELECT endpoint_url, region, bucket, key_prefix, access_key_id, secret_access_key, path_style
         FROM s3_storage_connections
         WHERE id = {conn_id} AND user_id = {owner}
         LIMIT 1"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "S3 connection not found."))?;

    let cfg = svc::S3ClientConfig {
        endpoint_url: row.try_get("endpoint_url")?,
        region: row.try_get("region")?,
        bucket: row.try_get("bucket")?,
        key_prefix: row.try_get("key_prefix")?,
        access_key_id: row.try_get("access_key_id")?,
        secret_access_key: row.try_get("secret_access_key")?,
        path_style: row.try_get("path_style")?,
    };
    let ok = svc::probe_bucket(&cfg).await;

    let updated = db::query!(
        "UPDATE s3_storage_connections
         SET last_probe_ok = {ok},
             last_probe_at = clock_timestamp(),
             updated_at = clock_timestamp()
         WHERE id = {conn_id} AND user_id = {owner}
         RETURNING id, label, endpoint_url, region, bucket, key_prefix, access_key_id,
                   path_style, enabled, quota_bytes, last_probe_ok,
                   floor(extract(epoch FROM last_probe_at))::bigint AS last_probe_at_unix"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "S3 connection not found."))?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    map_s3_row(&updated)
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

    let updated = db::query!(
        "UPDATE s3_storage_connections
         SET enabled = COALESCE({dto.enabled}, enabled),
             quota_bytes = CASE
                 WHEN {dto.clear_quota} THEN NULL
                 WHEN CAST({quota_bytes} AS bigint) IS NOT NULL THEN CAST({quota_bytes} AS bigint)
                 ELSE quota_bytes
             END,
             updated_at = clock_timestamp()
         WHERE id = {conn_id} AND user_id = {owner}
         RETURNING id, label, endpoint_url, region, bucket, key_prefix, access_key_id,
                   path_style, enabled, quota_bytes, last_probe_ok,
                   floor(extract(epoch FROM last_probe_at))::bigint AS last_probe_at_unix"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "S3 connection not found."))?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    map_s3_row(&updated)
}

pub(crate) async fn delete_s3_connection(user: &User, conn_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if conn_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid S3 connection identifier."));
    }
    let deleted = db::query!("DELETE FROM s3_storage_connections WHERE id = {conn_id} AND user_id = {owner}")
        .delete()
        .await?;
    if deleted == 0 {
        return Err(laravel::abort_with(404, "S3 connection not found."));
    }
    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    Ok(())
}
