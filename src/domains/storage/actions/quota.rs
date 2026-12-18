//! Durable application storage quota, independent of temporary disk capacity.
//! Charge each bound transfer once, not every logical file/version reference.
use laravel::db;
use serde::{Deserialize, Serialize};

#[derive(Debug, thiserror::Error)]
#[error("Storage quota exceeded")]
pub struct QuotaExceeded;

fn default_limit() -> laravel::Result<i64> {
    i64::try_from(
        laravel::config()
            .section::<crate::config::StorageQuota>()
            .default_user_limit_bytes,
    )
    .map_err(|_| laravel::abort_with(500, "Invalid storage quota configuration."))
}

/// Called only in the binding transaction for a new immutable binding.
/// A no-op UPDATE on conflict serializes owners' admissions, including
/// independent direct binding calls and callers at stricter isolation.
pub(crate) async fn admit(owner: i64, size: i64) -> laravel::Result<()> {
    let default = default_limit()?;
    let limit = db::query!(
        "INSERT INTO storage_quota_limits(user_id,limit_bytes) VALUES({owner},{default})
        ON CONFLICT(user_id) DO UPDATE SET limit_bytes=storage_quota_limits.limit_bytes RETURNING limit_bytes"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "Storage quota unavailable."))?
    .try_get::<i64>("limit_bytes")?;
    let fits = db::query!(
        "SELECT COALESCE(sum(total_bytes),0)+{size}<={limit} FROM storage_quota_charges WHERE user_id={owner}"
    )
    .scalar::<bool>()
    .await?;
    if fits != Some(true) {
        return Err(QuotaExceeded.into());
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Usage {
    pub limit_bytes: String,
    pub charged_bytes: String,
    pub remaining_bytes: String,
    pub reserved_bytes: String,
    pub verified_bytes: String,
    pub retirement_pending_bytes: String,
    pub logical_file_bytes: String,
    pub logical_file_count: String,
}

/// One statement/snapshot. All aggregate arithmetic is PostgreSQL numeric;
/// return decimal strings to preserve BIGINT and larger sums in JavaScript.
pub async fn usage(user: &crate::models::User) -> laravel::Result<Usage> {
    let owner = crate::domains::identity::owner(user)?;
    let default = default_limit()?;
    let epoch = crate::observability::cache::catalog_epoch(owner).await;
    let fp = db::query!(
        "SELECT
            (SELECT count(*)::bigint || ':' || count(*) FILTER (WHERE state='completed')::bigint || ':' || count(*) FILTER (WHERE state='cancelled')::bigint || ':' || count(*) FILTER (WHERE spool_state='cleaned')::bigint || ':' || count(*) FILTER (WHERE publication_key IS NOT NULL)::bigint || ':' || count(*) FILTER (WHERE file_identifier IS NOT NULL)::bigint || ':' || COALESCE(sum(total_bytes),0)::bigint FROM upload_transfers WHERE user_id={owner})
            || '|' || (SELECT count(*)::bigint FROM telegram_upload_bindings WHERE user_id={owner})
            || '|' || (SELECT count(*)::bigint FROM managed_telegram_uploads WHERE user_id={owner})
            || '|' || (SELECT count(*)::bigint || ':' || COALESCE(sum(size_bytes),0)::bigint FROM storage_objects WHERE user_id={owner})
            || '|' || (SELECT count(*)::bigint || ':' || count(*) FILTER (WHERE state='reclaimed')::bigint FROM storage_object_deletion_requests WHERE user_id={owner})
            || '|' || (SELECT COALESCE((SELECT limit_bytes FROM storage_quota_limits WHERE user_id={owner}), -1)::bigint)
            || '|' || (SELECT count(*)::bigint FROM files WHERE user_id={owner})
            || '|' || (SELECT count(*)::bigint FROM upload_transfer_parts p JOIN upload_transfers t ON t.id=p.transfer_id WHERE t.user_id={owner} AND p.acknowledged_at IS NULL)"
    )
    .scalar::<String>()
    .await?
    .unwrap_or_default();
    let cache_key = crate::observability::cache::storage_quota_key(owner, epoch, &fp);

    crate::observability::cache::get_or_load(&cache_key, crate::observability::cache::quota_ttl(), || async move {
        let row = db::query!(
            "WITH charges AS (
            SELECT COALESCE(sum(total_bytes),0) AS charged,
                COALESCE(sum(total_bytes) FILTER(WHERE charge_kind='reserved'),0) AS reserved,
                COALESCE(sum(total_bytes) FILTER(WHERE charge_kind='verified'),0) AS verified,
                COALESCE(sum(total_bytes) FILTER(WHERE charge_kind='retirement_pending'),0) AS pending
            FROM storage_quota_charges WHERE user_id={owner}
        ), policy AS (
            SELECT COALESCE((SELECT limit_bytes FROM storage_quota_limits WHERE user_id={owner}),{default}) AS lim
        ), logical AS (
            SELECT COALESCE(sum(o.size_bytes),0) AS bytes,count(*) AS entries
            FROM files f JOIN storage_objects o ON o.id=f.object_id AND o.user_id=f.user_id WHERE f.user_id={owner}
        ) SELECT lim::text AS limit_bytes,charged::text AS charged_bytes,
            GREATEST(lim-charged,0)::text AS remaining_bytes,reserved::text AS reserved_bytes,
            verified::text AS verified_bytes,pending::text AS retirement_pending_bytes,
            bytes::text AS logical_file_bytes,entries::text AS logical_file_count
            FROM charges,policy,logical"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Storage quota unavailable."))?;
        Ok(Usage {
            limit_bytes: row.try_get("limit_bytes")?,
            charged_bytes: row.try_get("charged_bytes")?,
            remaining_bytes: row.try_get("remaining_bytes")?,
            reserved_bytes: row.try_get("reserved_bytes")?,
            verified_bytes: row.try_get("verified_bytes")?,
            retirement_pending_bytes: row.try_get("retirement_pending_bytes")?,
            logical_file_bytes: row.try_get("logical_file_bytes")?,
            logical_file_count: row.try_get("logical_file_count")?,
        })
    })
    .await
}
