//! Owner-scoped, bounded metadata. Never expose provider credentials or locators.
use super::*;
use crate::observability::cache::{bump_catalog_epoch, catalog_epoch, catalog_ttl, file_properties_key, get_or_load};
use laravel::model::update;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub type Metadata = BTreeMap<String, String>;

#[derive(Clone, Serialize, Deserialize)]
pub struct Properties {
    pub id: String,
    pub name: String,
    pub original_name: String,
    pub directory_id: Option<String>,
    pub extension: Option<String>,
    pub mime_type: String,
    pub mime_source: String,
    pub size_bytes: String,
    pub sha256: String,
    pub created_at_unix: String,
    pub updated_at_unix: String,
    pub verified_at_unix: String,
    pub provider: String,
    pub connection_id: String,
    pub connection_state: String,
    pub connection_kind: String,
    pub encryption_status: String,
    pub trashed: bool,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub custom_metadata: Metadata,
    pub metadata_revision: String,
}

pub fn parse_tags(value: Option<&str>) -> Vec<String> {
    value
        .into_iter()
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .filter(|tag| !tag.is_empty())
        .map(str::to_owned)
        .collect()
}

pub fn validate_metadata(metadata: &Metadata) -> laravel::Result<()> {
    let bad = metadata.len() > 16
        || metadata.iter().any(|(key, value)| {
            key.is_empty()
                || key.len() > 64
                || !key.as_bytes()[0].is_ascii_alphabetic()
                || !key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                || value.len() > 256
                || value
                    .chars()
                    .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        });
    if bad || serde_json::to_string(metadata)?.len() > 4096 {
        return Err(laravel::abort_with(
            422,
            "Invalid custom metadata (maximum 16 fields and 4096 encoded bytes).",
        ));
    }
    Ok(())
}

async fn read_locked(user: &User, id: i64) -> laravel::Result<Properties> {
    let owner = owner(user)?;
    let entry = file(user, id).await?;
    require_visible(owner, entry.directory_id).await?;
    let row=db::query!("SELECT f.name,f.directory_id,f.favorite,f.deleted_at IS NOT NULL AS trashed,
        o.original_name,o.mime_type,o.mime_source,o.size_bytes,encode(o.sha256,'hex') AS sha256,
        floor(extract(epoch FROM f.created_at))::bigint AS created_at,
        floor(extract(epoch FROM f.updated_at))::bigint AS updated_at,
        floor(extract(epoch FROM o.verified_at))::bigint AS verified_at,
        f.custom_metadata::text AS custom_metadata,f.metadata_revision,
        b.managed_generation,COALESCE(b.available,false) AS route_available,b.session_id,s.kind,s.state,
        sb.s3_connection_id,sc.enabled AS s3_enabled
        FROM files f JOIN storage_objects o ON o.id=f.object_id AND o.user_id=f.user_id
        JOIN upload_transfers t ON t.id=o.id AND t.user_id=o.user_id
        LEFT JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id
        LEFT JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND s.telegram_account_id=b.account_id
        LEFT JOIN s3_upload_bindings sb ON sb.transfer_id=t.id AND sb.user_id=t.user_id
        LEFT JOIN s3_storage_connections sc ON sc.id=sb.s3_connection_id AND sc.user_id=sb.user_id
        WHERE f.id={id} AND f.user_id={owner}
        AND ((b.transfer_id IS NOT NULL AND s.id IS NOT NULL) OR (sb.transfer_id IS NOT NULL AND sc.id IS NOT NULL))
        AND t.state='completed' AND t.total_bytes=o.size_bytes
        AND t.verified_bytes=o.size_bytes AND t.verified_digest=o.sha256 AND t.source_digest=o.sha256
        AND t.destination_verified_at=o.verified_at AND t.file_identifier IS NOT NULL
        AND NOT EXISTS(SELECT 1 FROM storage_object_deletion_requests r WHERE r.object_id=o.id AND r.user_id=o.user_id)")
        .select_one().await?.ok_or_else(||laravel::abort_with(404,"Verified object unavailable."))?;
    let s3_conn_id = row.try_get::<Option<i64>>("s3_connection_id")?;
    let name = row.try_get::<String>("name")?;
    let metadata: Metadata = serde_json::from_str(&row.try_get::<String>("custom_metadata")?)?;
    let (provider, connection_id, connection_kind, connection_state) = if let Some(conn_id) = s3_conn_id {
        let enabled = row.try_get::<Option<bool>>("s3_enabled")?.unwrap_or(false);
        (
            "s3".to_owned(),
            conn_id.to_string(),
            "s3_compatible".to_owned(),
            if enabled { "available" } else { "disabled" }.to_owned(),
        )
    } else {
        let managed = row.try_get::<Option<i64>>("managed_generation")?.is_some();
        let connection_id = if managed {
            "managed".to_owned()
        } else {
            row.try_get::<Option<i64>>("session_id")?
                .ok_or_else(|| laravel::abort_with(404, "Verified object unavailable."))?
                .to_string()
        };
        let connection_kind = if managed {
            "managed".to_owned()
        } else {
            row.try_get::<Option<String>>("kind")?.unwrap_or_default()
        };
        let connection_state = if managed {
            if row.try_get::<bool>("route_available")? {
                "available"
            } else {
                "unavailable"
            }
            .to_owned()
        } else {
            row.try_get::<Option<String>>("state")?.unwrap_or_default()
        };
        ("telegram".to_owned(), connection_id, connection_kind, connection_state)
    };
    Ok(Properties {
        id: id.to_string(),
        extension: extension(&name),
        name,
        original_name: row.try_get("original_name")?,
        directory_id: row.try_get::<Option<i64>>("directory_id")?.map(|v| v.to_string()),
        mime_type: row.try_get("mime_type")?,
        mime_source: row.try_get("mime_source")?,
        size_bytes: row.try_get::<i64>("size_bytes")?.to_string(),
        sha256: row.try_get("sha256")?,
        created_at_unix: row.try_get::<i64>("created_at")?.to_string(),
        updated_at_unix: row.try_get::<i64>("updated_at")?.to_string(),
        verified_at_unix: row.try_get::<i64>("verified_at")?.to_string(),
        provider,
        connection_id,
        connection_kind,
        connection_state,
        encryption_status: "not_managed".to_owned(),
        trashed: row.try_get("trashed")?,
        favorite: row.try_get("favorite")?,
        tags: parse_tags(metadata.get("tags").map(String::as_str)),
        custom_metadata: metadata,
        metadata_revision: row.try_get::<i64>("metadata_revision")?.to_string(),
    })
}

pub async fn properties(user: &User, id: i64) -> laravel::Result<Properties> {
    let owner = owner(user)?;
    let epoch = catalog_epoch(owner).await;
    let fp = super::listing::owner_catalog_fingerprint(owner).await?;
    let key = file_properties_key(owner, epoch, &fp, id);
    let user_snapshot = user.clone();
    get_or_load(&key, catalog_ttl(), || async move {
        db::transaction(async |_| {
            lock_owner(owner).await?;
            read_locked(&user_snapshot, id).await
        })
        .await
    })
    .await
}
pub async fn replace_metadata(user: &User, id: i64, revision: i64, metadata: &Metadata) -> laravel::Result<Properties> {
    validate_metadata(metadata)?;
    let owner = owner(user)?;
    let encoded = serde_json::to_string(metadata)?;
    let updated = db::transaction(async |_|{
        lock_owner(owner).await?;
        let current=read_locked(user,id).await?;
        if current.trashed{return Err(laravel::abort_with(404,"File unavailable."));}
        if db::query!("UPDATE files SET custom_metadata=CAST({encoded} AS jsonb),metadata_revision=metadata_revision+1,updated_at=clock_timestamp()
            WHERE id={id} AND user_id={owner} AND deleted_at IS NULL AND metadata_revision={revision}").update().await?!=1{
            return Err(laravel::abort_with(409,"Metadata changed. Reload properties."));
        }
        read_locked(user,id).await
    }).await?;
    bump_catalog_epoch(owner).await;
    Ok(updated)
}

/// Personal catalog marker, independent of immutable content and copy metadata.
pub async fn set_favorite(user: &User, id: i64, favorite: bool) -> laravel::Result<Properties> {
    let owner = owner(user)?;
    let updated = db::transaction(async |_| {
        lock_owner(owner).await?;
        let current = read_locked(user, id).await?;
        if current.trashed {
            return Err(laravel::abort_with(404, "File unavailable."));
        }
        let mut target = file(user, id).await?;
        if target.deleted_at.is_some() {
            return Err(laravel::abort_with(404, "File unavailable."));
        }
        update!(target {
            favorite,
            updated_at: laravel::now(),
        })
        .await?;
        read_locked(user, id).await
    })
    .await?;
    bump_catalog_epoch(owner).await;
    Ok(updated)
}

/// Merge or remove one metadata field across a bounded selection, atomically.
pub async fn bulk_metadata(
    user: &User,
    items: &[(i64, i64)],
    key: &str,
    value: Option<&str>,
) -> laravel::Result<usize> {
    let owner = owner(user)?;
    if items.is_empty()
        || items.len() > 100
        || items.iter().any(|(id, rev)| *id <= 0 || *rev < 0)
        || items
            .iter()
            .map(|(id, _)| id)
            .collect::<std::collections::BTreeSet<_>>()
            .len()
            != items.len()
    {
        return Err(laravel::abort_with(422, "Invalid bulk metadata selection."));
    }
    validate_metadata(&Metadata::from([(
        key.to_owned(),
        value.unwrap_or_default().to_owned(),
    )]))?;
    let count = db::transaction(async |_| {
        lock_owner(owner).await?;
        let mut updates = Vec::with_capacity(items.len());
        // Preflight every target before changing anything.
        for &(id, revision) in items {
            let current = read_locked(user, id).await?;
            if current.trashed { return Err(laravel::abort_with(404, "File unavailable.")); }
            if current.metadata_revision != revision.to_string() {
                return Err(laravel::abort_with(409, "Metadata changed. Reload selection."));
            }
            let mut metadata = current.custom_metadata;
            if let Some(value) = value { metadata.insert(key.to_owned(), value.to_owned()); }
            else { metadata.remove(key); }
            validate_metadata(&metadata)?;
            updates.push((id, revision, serde_json::to_string(&metadata)?));
        }
        for (id, revision, encoded) in updates {
            if db::query!("UPDATE files SET custom_metadata=CAST({encoded} AS jsonb), metadata_revision=metadata_revision+1, updated_at=clock_timestamp()
                WHERE id={id} AND user_id={owner} AND deleted_at IS NULL AND metadata_revision={revision}").update().await? != 1 {
                return Err(laravel::abort_with(409, "Metadata changed. Reload selection."));
            }
        }
        Ok(items.len())
    }).await?;
    bump_catalog_epoch(owner).await;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::parse_tags;

    #[test]
    fn tag_projection_preserves_order_and_legacy_values() {
        assert_eq!(parse_tags(None), Vec::<String>::new());
        assert_eq!(parse_tags(Some("")), Vec::<String>::new());
        assert_eq!(
            parse_tags(Some("notes, فارسی,, notes ")),
            vec!["notes".to_owned(), "فارسی".to_owned(), "notes".to_owned()]
        );
    }
}
