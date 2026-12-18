use crate::domains::{
    identity,
    telegram::{
        actions::connections::{require_verified_owner, validate_destination, validate_label, validate_positive_opt},
        dto::drives::{CreateTelegramDriveDto, TelegramDriveItem, UpdateTelegramDriveDto},
    },
};
use crate::models::User;
use laravel::db;
use serde_json::json;

const MAX_DRIVES_PER_SESSION: i64 = 20;

fn default_drive_label(raw_label: &str, dest_kind: &str, dest_title: Option<&str>) -> String {
    let trimmed = raw_label.trim();
    if !trimmed.is_empty() {
        return trimmed.to_owned();
    }
    if let Some(title) = dest_title.map(str::trim).filter(|t| !t.is_empty()) {
        return title.to_owned();
    }
    match dest_kind {
        "channel" => "Telegram Channel".to_owned(),
        "group" => "Telegram Group".to_owned(),
        _ => "Saved Messages".to_owned(),
    }
}

fn map_drive_row(row: &laravel::db::Row) -> laravel::Result<TelegramDriveItem> {
    Ok(TelegramDriveItem {
        id: row.try_get::<i64>("id")?.to_string(),
        session_id: row.try_get::<i64>("session_id")?.to_string(),
        account_kind: row.try_get("account_kind")?,
        account_label: row.try_get("account_label")?,
        account_state: row.try_get("account_state")?,
        label: row.try_get("label")?,
        destination_kind: row.try_get("destination_kind")?,
        destination_chat_id: row
            .try_get::<Option<i64>>("destination_chat_id")?
            .map(|id| id.to_string()),
        destination_title: row.try_get("destination_title")?,
        quota_bytes: row.try_get::<Option<i64>>("quota_bytes")?.map(|b| b.to_string()),
        used_bytes: row.try_get::<i64>("used_bytes")?.to_string(),
        max_upload_bytes: row.try_get::<Option<i64>>("max_upload_bytes")?.map(|b| b.to_string()),
        is_default: row.try_get("is_default")?,
        created_at: row.try_get("created_at")?,
    })
}

pub(crate) async fn load_drive_item(owner: i64, drive_id: i64) -> laravel::Result<TelegramDriveItem> {
    let row = db::query!(
        "SELECT d.id, d.session_id, s.kind AS account_kind, s.label AS account_label,
            CASE WHEN s.invalid_session_at IS NOT NULL AND s.state <> 'invalidated' THEN 'invalid_session' ELSE s.state END AS account_state,
            d.label, d.destination_kind, d.destination_chat_id, d.destination_title,
            d.quota_bytes, d.max_upload_bytes, d.is_default,
            to_char(d.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
            COALESCE((
                SELECT SUM(t.total_bytes)::bigint
                FROM telegram_upload_bindings b
                JOIN upload_transfers t ON t.id = b.transfer_id AND t.user_id = b.user_id
                WHERE b.user_id = d.user_id
                  AND b.session_id = d.session_id
                  AND (
                      b.drive_id = d.id
                      OR (
                          b.drive_id IS NULL
                          AND b.destination = d.destination_kind
                          AND b.destination_chat_id IS NOT DISTINCT FROM d.destination_chat_id
                      )
                  )
                  AND t.tus_terminated_at IS NULL
                  AND t.state IN ('queued','uploading','finalizing','completed')
            ), 0)::bigint AS used_bytes
         FROM telegram_drives d
         JOIN telegram_sessions s ON s.id = d.session_id AND s.user_id = d.user_id
         WHERE d.id = {drive_id} AND d.user_id = {owner}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    map_drive_row(&row)
}

pub(crate) async fn list_owner_drives(owner: i64) -> laravel::Result<Vec<TelegramDriveItem>> {
    let rows = db::query!(
        "SELECT d.id, d.session_id, s.kind AS account_kind, s.label AS account_label,
            CASE WHEN s.invalid_session_at IS NOT NULL AND s.state <> 'invalidated' THEN 'invalid_session' ELSE s.state END AS account_state,
            d.label, d.destination_kind, d.destination_chat_id, d.destination_title,
            d.quota_bytes, d.max_upload_bytes, d.is_default,
            to_char(d.created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS created_at,
            COALESCE((
                SELECT SUM(t.total_bytes)::bigint
                FROM telegram_upload_bindings b
                JOIN upload_transfers t ON t.id = b.transfer_id AND t.user_id = b.user_id
                WHERE b.user_id = d.user_id
                  AND b.session_id = d.session_id
                  AND (
                      b.drive_id = d.id
                      OR (
                          b.drive_id IS NULL
                          AND b.destination = d.destination_kind
                          AND b.destination_chat_id IS NOT DISTINCT FROM d.destination_chat_id
                      )
                  )
                  AND t.tus_terminated_at IS NULL
                  AND t.state IN ('queued','uploading','finalizing','completed')
            ), 0)::bigint AS used_bytes
         FROM telegram_drives d
         JOIN telegram_sessions s ON s.id = d.session_id AND s.user_id = d.user_id
         WHERE d.user_id = {owner}
           AND NOT EXISTS (SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id=s.id)
           AND s.state <> 'invalidated'
         ORDER BY d.is_default DESC, d.session_id DESC, d.id ASC
         LIMIT 200"
    )
    .select()
    .await?;

    rows.iter().map(map_drive_row).collect()
}

pub async fn list_drives(actor: &User) -> laravel::Result<Vec<TelegramDriveItem>> {
    let owner = identity::owner(actor)?;
    list_owner_drives(owner).await
}

pub(crate) struct UpsertDriveParams {
    pub session_id: i64,
    pub label: String,
    pub dest_kind: String,
    pub dest_chat_id: Option<i64>,
    pub dest_title: Option<String>,
    pub quota_bytes: Option<i64>,
    pub max_upload_bytes: Option<i64>,
    pub make_default: bool,
}

pub(crate) async fn upsert_drive_in_tx(owner: i64, params: UpsertDriveParams) -> laravel::Result<i64> {
    let UpsertDriveParams {
        session_id,
        label,
        dest_kind,
        dest_chat_id,
        dest_title,
        quota_bytes,
        max_upload_bytes,
        make_default,
    } = params;
    let has_default = db::query!("SELECT EXISTS(SELECT 1 FROM telegram_drives WHERE user_id={owner} AND is_default)")
        .scalar::<bool>()
        .await?
        == Some(true);
    let next_default = make_default || !has_default;
    if next_default {
        db::query!("UPDATE telegram_drives SET is_default=FALSE WHERE user_id={owner} AND is_default")
            .update()
            .await?;
    }

    let existing_id = if dest_kind == "saved_messages" {
        db::query!(
            "SELECT id FROM telegram_drives
             WHERE session_id={session_id} AND user_id={owner} AND destination_kind='saved_messages'"
        )
        .scalar::<i64>()
        .await?
    } else {
        db::query!(
            "SELECT id FROM telegram_drives
             WHERE session_id={session_id} AND user_id={owner}
               AND destination_kind={dest_kind} AND destination_chat_id={dest_chat_id}"
        )
        .scalar::<i64>()
        .await?
    };

    if let Some(drive_id) = existing_id {
        db::query!(
            "UPDATE telegram_drives
             SET label=CASE WHEN {label} <> '' THEN {label} ELSE label END,
                 destination_title=COALESCE({dest_title}, destination_title),
                 quota_bytes=COALESCE({quota_bytes}, quota_bytes),
                 max_upload_bytes=COALESCE({max_upload_bytes}, max_upload_bytes),
                 is_default={next_default},
                 updated_at=clock_timestamp()
             WHERE id={drive_id} AND user_id={owner}"
        )
        .update()
        .await?;
        return Ok(drive_id);
    }

    let row = db::query!(
        "INSERT INTO telegram_drives
         (session_id, user_id, label, destination_kind, destination_chat_id, destination_title,
          quota_bytes, max_upload_bytes, is_default)
         VALUES ({session_id}, {owner}, {label}, {dest_kind}, {dest_chat_id}, {dest_title},
                 {quota_bytes}, {max_upload_bytes}, {next_default})
         RETURNING id"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort(500))?;
    row.try_get("id")
}

pub async fn create_drive(
    actor: &User,
    session_id: i64,
    dto: CreateTelegramDriveDto,
) -> laravel::Result<TelegramDriveItem> {
    let owner = require_verified_owner(actor).await?;
    if session_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid connection identifier."));
    }
    let clean_label = validate_label(&dto.label)?;
    let quota_bytes = validate_positive_opt(dto.quota_bytes, "Quota bytes")?;
    let max_upload_bytes = validate_positive_opt(dto.max_upload_bytes, "Max upload bytes")?;
    if let (Some(quota), Some(max_up)) = (quota_bytes, max_upload_bytes)
        && max_up > quota
    {
        return Err(laravel::abort_with(
            422,
            "Maximum upload size cannot exceed drive quota.",
        ));
    }

    let drive_id = db::transaction(async |_| {
        let session = db::query!(
            "SELECT kind, state FROM telegram_sessions WHERE id={session_id} AND user_id={owner} FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        if db::query!("SELECT EXISTS (SELECT 1 FROM managed_telegram_accounts WHERE session_id={session_id})")
            .scalar::<bool>().await? != Some(false) {
            return Err(laravel::abort(409));
        }
        let account_kind: String = session.try_get("kind")?;
        let state: String = session.try_get("state")?;
        if state == "invalidated" {
            return Err(laravel::abort_with(
                409,
                "Reconnect this Telegram account before adding a Drive.",
            ));
        }
        let (dest_kind, dest_chat_id, dest_title) = validate_destination(
            &account_kind,
            &dto.destination_kind,
            dto.destination_chat_id,
            dto.destination_title.as_deref(),
        )?;

        let duplicate = if dest_kind == "saved_messages" {
            db::query!(
                "SELECT EXISTS(SELECT 1 FROM telegram_drives WHERE session_id={session_id} AND user_id={owner} AND destination_kind='saved_messages')"
            )
            .scalar::<bool>()
            .await?
                == Some(true)
        } else {
            db::query!(
                "SELECT EXISTS(SELECT 1 FROM telegram_drives WHERE session_id={session_id} AND user_id={owner} AND destination_kind={dest_kind} AND destination_chat_id={dest_chat_id})"
            )
            .scalar::<bool>()
            .await?
                == Some(true)
        };
        if duplicate {
            return Err(laravel::abort_with(
                409,
                "A Telegram Drive for this destination already exists on this account.",
            ));
        }

        let count = db::query!("SELECT count(*) FROM telegram_drives WHERE session_id={session_id} AND user_id={owner}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        if count >= MAX_DRIVES_PER_SESSION {
            return Err(laravel::abort_with(
                409,
                "Maximum number of Telegram Drives reached for this account.",
            ));
        }

        let final_label = default_drive_label(&clean_label, &dest_kind, dest_title.as_deref());
        let id = upsert_drive_in_tx(
            owner,
            UpsertDriveParams {
                session_id,
                label: final_label,
                dest_kind: dest_kind.clone(),
                dest_chat_id,
                dest_title: dest_title.clone(),
                quota_bytes,
                max_upload_bytes,
                make_default: dto.is_default,
            },
        )
        .await?;

        if count == 0 || dto.is_default {
            db::query!(
                "UPDATE telegram_sessions
                 SET destination_kind={dest_kind},
                     destination_chat_id={dest_chat_id},
                     destination_title={dest_title},
                     updated_at=clock_timestamp()
                 WHERE id={session_id} AND user_id={owner}"
            )
            .update()
            .await?;
        }

        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_drive_created",
            "Telegram storage Drive created",
            json!({
                "drive_id": id,
                "session_id": session_id,
                "destination_kind": dest_kind,
                "destination_chat_id": dest_chat_id,
            }),
        )
        .await?;

        Ok(id)
    })
    .await?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    load_drive_item(owner, drive_id).await
}

pub async fn update_drive(
    actor: &User,
    drive_id: i64,
    dto: UpdateTelegramDriveDto,
) -> laravel::Result<TelegramDriveItem> {
    let owner = require_verified_owner(actor).await?;
    if drive_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Drive identifier."));
    }

    db::transaction(async |_| {
        let row = db::query!(
            "SELECT session_id, label, quota_bytes, max_upload_bytes, is_default,
                    destination_kind, destination_chat_id, destination_title
             FROM telegram_drives WHERE id={drive_id} AND user_id={owner} FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;

        let session_id: i64 = row.try_get("session_id")?;
        let next_label = match &dto.label {
            Some(raw) => {
                let clean = validate_label(raw)?;
                if clean.is_empty() {
                    let dk: String = row.try_get("destination_kind")?;
                    let dt: Option<String> = row.try_get("destination_title")?;
                    default_drive_label("", &dk, dt.as_deref())
                } else {
                    clean
                }
            }
            None => row.try_get("label")?,
        };
        let next_quota = match dto.quota_bytes {
            Some(inner) => validate_positive_opt(inner, "Quota bytes")?,
            None => row.try_get("quota_bytes")?,
        };
        let next_max_upload = match dto.max_upload_bytes {
            Some(inner) => validate_positive_opt(inner, "Max upload bytes")?,
            None => row.try_get("max_upload_bytes")?,
        };
        if let (Some(q), Some(m)) = (next_quota, next_max_upload)
            && m > q
        {
            return Err(laravel::abort_with(
                422,
                "Maximum upload size cannot exceed drive quota.",
            ));
        }

        let current_default: bool = row.try_get("is_default")?;
        let next_default = dto.is_default.unwrap_or(current_default);
        if dto.is_default == Some(true) {
            db::query!(
                "UPDATE telegram_drives SET is_default=FALSE WHERE user_id={owner} AND id <> {drive_id} AND is_default"
            )
            .update()
            .await?;
            let dk: String = row.try_get("destination_kind")?;
            let dc: Option<i64> = row.try_get("destination_chat_id")?;
            let dt: Option<String> = row.try_get("destination_title")?;
            db::query!("UPDATE telegram_sessions SET is_default=FALSE WHERE user_id={owner} AND id <> {session_id} AND is_default")
                .update()
                .await?;
            db::query!(
                "UPDATE telegram_sessions
                 SET is_default=TRUE, destination_kind={dk}, destination_chat_id={dc}, destination_title={dt}, updated_at=clock_timestamp()
                 WHERE id={session_id} AND user_id={owner} AND state <> 'invalidated'"
            )
            .update()
            .await?;
        }

        db::query!(
            "UPDATE telegram_drives
             SET label={next_label}, quota_bytes={next_quota}, max_upload_bytes={next_max_upload},
                 is_default={next_default}, updated_at=clock_timestamp()
             WHERE id={drive_id} AND user_id={owner}"
        )
        .update()
        .await?;

        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_drive_updated",
            "Telegram storage Drive updated",
            json!({ "drive_id": drive_id, "is_default": next_default }),
        )
        .await?;

        Ok(())
    })
    .await?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    load_drive_item(owner, drive_id).await
}

pub async fn delete_drive(actor: &User, drive_id: i64) -> laravel::Result<()> {
    let owner = require_verified_owner(actor).await?;
    if drive_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid Drive identifier."));
    }

    db::transaction(async |_| {
        let row = db::query!(
            "SELECT session_id, is_default FROM telegram_drives WHERE id={drive_id} AND user_id={owner} FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let session_id: i64 = row.try_get("session_id")?;
        let was_default: bool = row.try_get("is_default")?;

        let in_flight = db::query!(
            "SELECT EXISTS(
                SELECT 1
                FROM telegram_upload_bindings b
                JOIN upload_transfers t ON t.id = b.transfer_id AND t.user_id = b.user_id
                WHERE b.drive_id = {drive_id}
                  AND b.user_id = {owner}
                  AND t.tus_terminated_at IS NULL
                  AND t.state IN ('queued','uploading','finalizing')
            )"
        )
        .scalar::<bool>()
        .await?
            == Some(true);
        if in_flight {
            return Err(laravel::abort_with(
                409,
                "Wait for active uploads to this Telegram Drive to finish before removing it.",
            ));
        }

        db::query!("DELETE FROM telegram_drives WHERE id={drive_id} AND user_id={owner}")
            .delete()
            .await?;

        if was_default {
            db::query!(
                "UPDATE telegram_drives
                 SET is_default=TRUE, updated_at=clock_timestamp()
                 WHERE id = (
                     SELECT d.id
                     FROM telegram_drives d
                     JOIN telegram_sessions s ON s.id = d.session_id AND s.user_id = d.user_id
                     WHERE d.user_id={owner} AND s.state <> 'invalidated'
                     ORDER BY (d.session_id = {session_id}) DESC, d.id ASC
                     LIMIT 1
                 )"
            )
            .update()
            .await?;
        }

        identity::record_audit_event(
            Some(owner),
            Some(owner),
            "telegram_drive_deleted",
            "Telegram storage Drive deleted",
            json!({ "drive_id": drive_id, "session_id": session_id }),
        )
        .await?;

        Ok(())
    })
    .await?;

    crate::observability::cache::invalidate_storage_capabilities(owner).await;
    Ok(())
}
