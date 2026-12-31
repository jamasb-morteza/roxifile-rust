use crate::domains::catalog::{
    self,
    dto::{SyncChangeEntry, SyncChangesPage},
};
use crate::models::{ProtectionDevice, ProtectionDeviceStatus, User};
use laravel::db;

pub async fn delta_changes(
    user: &User,
    since_unix: i64,
    directory_id: Option<i64>,
    limit: i64,
) -> laravel::Result<SyncChangesPage> {
    if since_unix < 0 {
        return Err(laravel::abort_with(422, "Sync cursor must be non-negative."));
    }
    let owner = catalog::owner(user)?;
    let clamped_limit = limit.clamp(1, 200);
    crate::domains::identity::require_feature_gate(owner, roxifile_core::billing::GatedFeature::CrossDeviceSync)
        .await?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        catalog::require_visible(owner, directory_id).await?;

        let file_rows = db::query!(
            "SELECT f.id, f.directory_id, f.name, f.metadata_revision,
                o.size_bytes::text AS size_bytes, encode(o.sha256, 'hex') AS sha256,
                (f.deleted_at IS NOT NULL) AS trashed,
                floor(extract(epoch FROM f.updated_at))::bigint AS updated_at_unix
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             WHERE f.user_id = {owner}
               AND floor(extract(epoch FROM f.updated_at))::bigint >= {since_unix}
               AND ({directory_id}::bigint IS NULL OR f.directory_id IS NOT DISTINCT FROM {directory_id}::bigint)
             ORDER BY floor(extract(epoch FROM f.updated_at))::bigint ASC, f.id ASC
             LIMIT {clamped_limit}"
        )
        .select()
        .await?;

        let dir_rows = db::query!(
            "SELECT id, parent_id, name, (deleted_at IS NOT NULL) AS trashed,
                floor(extract(epoch FROM updated_at))::bigint AS updated_at_unix
             FROM directories
             WHERE user_id = {owner}
               AND floor(extract(epoch FROM updated_at))::bigint >= {since_unix}
               AND ({directory_id}::bigint IS NULL OR parent_id IS NOT DISTINCT FROM {directory_id}::bigint)
             ORDER BY floor(extract(epoch FROM updated_at))::bigint ASC, id ASC
             LIMIT {clamped_limit}"
        )
        .select()
        .await?;

        let active_devices = i64::try_from(
            ProtectionDevice::query()
                .filter(
                    ProtectionDevice::user_id.eq(user.id) & ProtectionDevice::status.eq(ProtectionDeviceStatus::Active),
                )
                .count()
                .await?,
        )?;

        let mut changes = Vec::with_capacity(dir_rows.len() + file_rows.len());
        let mut next_cursor_unix = since_unix;

        for r in &dir_rows {
            let ts: i64 = r.try_get("updated_at_unix")?;
            if ts > next_cursor_unix {
                next_cursor_unix = ts;
            }
            changes.push(SyncChangeEntry {
                kind: "directory".to_owned(),
                id: r.try_get::<i64>("id")?.to_string(),
                directory_id: r.try_get::<Option<i64>>("parent_id")?.map(|v| v.to_string()),
                name: r.try_get("name")?,
                size_bytes: None,
                sha256: None,
                metadata_revision: None,
                trashed: r.try_get("trashed")?,
                updated_at_unix: ts,
            });
        }

        for r in &file_rows {
            let ts: i64 = r.try_get("updated_at_unix")?;
            if ts > next_cursor_unix {
                next_cursor_unix = ts;
            }
            changes.push(SyncChangeEntry {
                kind: "file".to_owned(),
                id: r.try_get::<i64>("id")?.to_string(),
                directory_id: r.try_get::<Option<i64>>("directory_id")?.map(|v| v.to_string()),
                name: r.try_get("name")?,
                size_bytes: Some(r.try_get("size_bytes")?),
                sha256: Some(r.try_get("sha256")?),
                metadata_revision: Some(r.try_get::<i64>("metadata_revision")?.to_string()),
                trashed: r.try_get("trashed")?,
                updated_at_unix: ts,
            });
        }

        Ok(SyncChangesPage {
            changes,
            next_cursor_unix,
            active_devices,
            conflict_policy: "server_revision_fenced",
        })
    })
    .await
}
