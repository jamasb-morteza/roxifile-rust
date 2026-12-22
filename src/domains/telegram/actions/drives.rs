use crate::domains::{
    identity,
    telegram::{
        actions::connections::{
            count_user_channel_drives, require_verified_owner, validate_destination, validate_label,
            validate_positive_opt,
        },
        dto::{
            discovery::DialogListPage,
            drives::{CreateTelegramDriveDto, DriveDialogs, TelegramDriveItem, UpdateTelegramDriveDto},
        },
    },
};
use crate::models::User;
use laravel::{crypt, db};
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Serialize, Deserialize)]
struct RecipientProof {
    drive_owner: i64,
    session: i64,
    sender: i64,
    recipient: i64,
    kind: String,
    title: String,
    expires: i64,
}

pub(crate) async fn drive_dialogs(actor: &User, session: i64, page: DialogListPage) -> laravel::Result<DriveDialogs> {
    let owner = require_verified_owner(actor).await?;
    let sender = db::query!(
        "SELECT telegram_account_id FROM telegram_sessions s
         WHERE s.id={session} AND s.user_id={owner} AND s.kind='personal' AND s.state='authorized'
           AND s.telegram_account_id IS NOT NULL AND s.invalid_session_at IS NULL
           AND s.authentication_required_at IS NULL AND s.dc_migration_required_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM managed_telegram_accounts m WHERE m.session_id=s.id)"
    )
    .scalar::<i64>()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    let mut recipient_tokens = std::collections::BTreeMap::new();
    let expires = laravel::now().timestamp().as_second() + 600;
    for chat in &page.data {
        let (Some(bot), Ok(recipient)) = (chat.is_bot, chat.external_chat_id.parse::<i64>()) else {
            continue;
        };
        if chat.peer_kind != "user"
            || recipient <= 0
            || recipient == sender
            || chat.title.trim().is_empty()
            || chat.title.trim() == chat.external_chat_id
            || chat.title.chars().count() > 200
        {
            continue;
        }
        let token = crypt::encrypt(RecipientProof {
            drive_owner: owner,
            session,
            sender,
            recipient,
            kind: if bot { "bot_chat" } else { "private_chat" }.to_owned(),
            title: chat.title.trim().to_owned(),
            expires,
        })?;
        recipient_tokens.insert(chat.external_chat_id.clone(), token);
    }
    Ok(DriveDialogs { page, recipient_tokens })
}

fn confirmed_recipient(
    dto: &CreateTelegramDriveDto,
    owner: i64,
    session: i64,
    sender: i64,
) -> laravel::Result<RecipientProof> {
    let invalid = || laravel::abort_with(422, "Refresh your chats and confirm the exact Telegram recipient.");
    let proof: RecipientProof =
        crypt::decrypt(dto.recipient_token.as_deref().ok_or_else(invalid)?).map_err(|_| invalid())?;
    if !dto.recipient_confirmed
        || dto.is_default
        || proof.drive_owner != owner
        || proof.session != session
        || proof.sender != sender
        || proof.recipient == sender
        || proof.recipient <= 0
        || proof.kind != dto.destination_kind
        || Some(proof.recipient) != dto.destination_chat_id
        || Some(proof.title.as_str()) != dto.destination_title.as_deref().map(str::trim)
        || proof.expires <= laravel::now().timestamp().as_second()
    {
        return Err(invalid());
    }
    Ok(proof)
}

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
                JOIN personal_storage_quota_charges t ON t.transfer_id = b.transfer_id AND t.user_id = b.user_id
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
                JOIN personal_storage_quota_charges t ON t.transfer_id = b.transfer_id AND t.user_id = b.user_id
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
            "SELECT kind, state, telegram_account_id,
                    (invalid_session_at IS NULL AND authentication_required_at IS NULL AND dc_migration_required_at IS NULL) AS ready
             FROM telegram_sessions WHERE id={session_id} AND user_id={owner} FOR UPDATE"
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
        let personal_chat = matches!(dto.destination_kind.as_str(), "private_chat" | "bot_chat");
        let sender = session.try_get::<Option<i64>>("telegram_account_id")?;
        let (dest_kind, dest_chat_id, dest_title) = if personal_chat {
            if account_kind != "personal" || state != "authorized" || !session.try_get::<bool>("ready")? {
                return Err(laravel::abort_with(409, "Sign in to a personal Telegram connection first."));
            }
            let proof = confirmed_recipient(&dto, owner, session_id, sender.ok_or_else(|| laravel::abort(409))?)?;
            (proof.kind, Some(proof.recipient), Some(proof.title))
        } else {
            if dto.recipient_token.is_some() || dto.recipient_confirmed {
                return Err(laravel::abort(422));
            }
            validate_destination(
                &account_kind,
                &dto.destination_kind,
                dto.destination_chat_id,
                dto.destination_title.as_deref(),
            )?
        };

        let duplicate = if dest_kind == "saved_messages" {
            db::query!(
                "SELECT EXISTS(SELECT 1 FROM telegram_drives WHERE session_id={session_id} AND user_id={owner} AND destination_kind='saved_messages')"
            )
            .scalar::<bool>()
            .await?
                == Some(true)
        } else {
            db::query!(
                "SELECT EXISTS(SELECT 1 FROM telegram_drives
                 WHERE session_id={session_id} AND user_id={owner}
                   AND (destination_kind={dest_kind} OR ({personal_chat} AND confirmed_sender_id IS NOT NULL))
                   AND destination_chat_id={dest_chat_id})"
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

        let limits = identity::effective_limits(owner).await?;
        let count = db::query!("SELECT count(*) FROM telegram_drives WHERE session_id={session_id} AND user_id={owner}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
        if count >= i64::from(limits.max_drives_per_connection) {
            return Err(laravel::abort_with(
                409,
                "Maximum number of Telegram Drives reached for this connection.",
            ));
        }
        if dest_kind == "channel" && count_user_channel_drives(owner).await? >= i64::from(limits.max_channel_drives) {
            return Err(laravel::abort_with(
                409,
                "Dedicated channel limit reached for your plan.",
            ));
        }

        let id = if personal_chat {
            // Recipient drives are never a session fallback, even if this is the only drive.
            let label: String = dest_title.as_deref().unwrap_or_default().chars().take(120).collect();
            db::query!(
                "INSERT INTO telegram_drives
                 (session_id, user_id, label, destination_kind, destination_chat_id, destination_title,
                  quota_bytes, max_upload_bytes, confirmed_sender_id)
                 VALUES ({session_id}, {owner}, {label}, {dest_kind}, {dest_chat_id}, {dest_title},
                         {quota_bytes}, {max_upload_bytes}, {sender}) RETURNING id"
            )
            .scalar::<i64>()
            .await?
            .ok_or_else(|| laravel::abort(500))?
        } else {
            let final_label = default_drive_label(&clean_label, &dest_kind, dest_title.as_deref());
            upsert_drive_in_tx(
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
            .await?
        };

        if !personal_chat && (count == 0 || dto.is_default) {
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
                "destination_chat_id": if personal_chat { None } else { dest_chat_id },
                "recipient_confirmed": personal_chat,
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

        if matches!(row.try_get::<String>("destination_kind")?.as_str(), "private_chat" | "bot_chat")
            && (dto.is_default == Some(true) || dto.label.is_some()) {
            return Err(laravel::abort_with(422, "Recipient drives require manual selection and cannot be renamed."));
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
                  AND t.state NOT IN ('cancelled','failed','completed','cancellation_requested')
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
                     WHERE d.user_id={owner} AND s.state <> 'invalidated' AND d.confirmed_sender_id IS NULL
                     ORDER BY (d.session_id = {session_id}) DESC, d.id ASC
                     LIMIT 1
                 )"
            )
            .update()
            .await?;
        }

        let next_drive = db::query!(
            "SELECT destination_kind, destination_chat_id, destination_title
             FROM telegram_drives
             WHERE session_id={session_id} AND user_id={owner} AND confirmed_sender_id IS NULL
             ORDER BY is_default DESC, id ASC
             LIMIT 1"
        )
        .select_one()
        .await?;
        if let Some(next_row) = next_drive {
            let dk: String = next_row.try_get("destination_kind")?;
            let dc: Option<i64> = next_row.try_get("destination_chat_id")?;
            let dt: Option<String> = next_row.try_get("destination_title")?;
            db::query!(
                "UPDATE telegram_sessions
                 SET destination_kind={dk}, destination_chat_id={dc}, destination_title={dt},
                     updated_at=clock_timestamp()
                 WHERE id={session_id} AND user_id={owner}"
            )
            .update()
            .await?;
        } else {
            db::query!(
                "UPDATE telegram_sessions
                 SET destination_kind='saved_messages', destination_chat_id=NULL, destination_title=NULL,
                     is_default=FALSE, updated_at=clock_timestamp()
                 WHERE id={session_id} AND user_id={owner}"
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domains::telegram::dto::discovery::DiscoveredDialog;
    use laravel::testing::prelude::*;

    fn test_app() -> Application {
        crate::testing::create()
    }

    #[laravel::test(app = test_app)]
    async fn recipient_proof_is_scoped_to_owner_sender_session_and_expiration(
        _app: Application,
    ) -> laravel::Result<()> {
        let now = laravel::now().timestamp().as_second();
        let token = |expires| {
            crypt::encrypt(RecipientProof {
                drive_owner: 1,
                session: 2,
                sender: 3,
                recipient: 4,
                kind: "private_chat".into(),
                title: "Person".into(),
                expires,
            })
        };
        let mut dto = CreateTelegramDriveDto {
            recipient_token: Some(token(now + 600)?),
            recipient_confirmed: true,
            label: String::new(),
            destination_kind: "private_chat".into(),
            destination_chat_id: Some(4),
            destination_title: Some("Person".into()),
            quota_bytes: None,
            max_upload_bytes: None,
            is_default: false,
        };
        assert!(confirmed_recipient(&dto, 1, 2, 3).is_ok());
        for (owner, session, sender) in [(9, 2, 3), (1, 9, 3), (1, 2, 9)] {
            assert!(confirmed_recipient(&dto, owner, session, sender).is_err());
        }
        dto.recipient_token = Some(token(now - 1)?);
        assert!(confirmed_recipient(&dto, 1, 2, 3).is_err());
        Ok(())
    }

    #[laravel::test(app = test_app)]
    async fn owner_confirms_the_discovered_recipient_and_manual_drives_never_become_default(
        app: Application,
    ) -> laravel::Result<()> {
        let user = User::factory().create().await?;
        let other = User::factory().create().await?;
        let owner = i64::try_from(user.id)?;
        let connection = app
            .post("/account/telegram-connections")
            .acting_as(&user)
            .json(json!({"kind":"personal","label":"Work","is_default":true}))
            .await;
        connection.assert_created();
        let session: i64 = connection.json()["id"].as_str().unwrap().parse()?;
        db::query!(
            "UPDATE telegram_sessions SET state='authorized', telegram_account_id=81111,
            verified_home_dc=2, encrypted_snapshot='fixture' WHERE id={session} AND user_id={owner}"
        )
        .update()
        .await?;
        let default_id = db::query!("SELECT id FROM telegram_drives WHERE session_id={session} AND is_default")
            .scalar::<i64>()
            .await?
            .unwrap();
        let dialog = |id: &str, title: &str, is_bot| DiscoveredDialog {
            external_chat_id: id.to_owned(),
            peer_kind: "user".into(),
            title: title.to_owned(),
            is_bot,
            username: None,
            unread_count: 0,
        };
        let page = DialogListPage {
            data: vec![
                dialog("81111", "Self", Some(false)),
                dialog("81112", "Person", Some(false)),
                dialog("81113", "Robot", Some(true)),
                dialog("81114", "Unknown", None),
                dialog("81115", "81115", Some(false)),
            ],
            offset: 0,
            limit: 200,
            total: 5,
            has_more: false,
        };
        assert!(drive_dialogs(&other, session, page.clone()).await.is_err());
        let tokens = drive_dialogs(&user, session, page).await?.recipient_tokens;
        assert_eq!(tokens.len(), 2);
        let path = format!("/account/telegram-connections/{session}/drives");
        for (peer, title, kind) in [("81112", "Person", "private_chat"), ("81113", "Robot", "bot_chat")] {
            let valid = json!({"destination_kind":kind, "destination_chat_id":peer, "destination_title":title,
                "recipient_token":tokens[peer],"recipient_confirmed":true,"label":"Incorrect name"});
            app.post(&path)
                .acting_as(&other)
                .json(valid.clone())
                .await
                .assert_status(404);
            for (field, wrong) in [
                ("recipient_confirmed", json!(false)),
                ("recipient_token", json!(null)),
                ("destination_chat_id", json!("81114")),
                ("destination_title", json!("Different")),
                ("is_default", json!(true)),
                ("recipient_token", json!("invalid")),
                (
                    "destination_kind",
                    json!(if kind == "bot_chat" { "private_chat" } else { "bot_chat" }),
                ),
            ] {
                let mut invalid = valid.clone();
                invalid[field] = wrong;
                app.post(&path).acting_as(&user).json(invalid).await.assert_status(422);
            }
            let response = app.post(&path).acting_as(&user).json(valid.clone()).await;
            response.assert_created();
            assert_eq!(response.json()["label"], title);
            assert_eq!(response.json()["is_default"], false);
            let id = response.json()["id"].as_str().unwrap().to_owned();
            app.post(&path).acting_as(&user).json(valid).await.assert_status(409);
            for patch in [json!({"is_default":true}), json!({"label":"Saved Messages"})] {
                app.patch(format!("/account/telegram-drives/{id}"))
                    .acting_as(&user)
                    .json(patch)
                    .await
                    .assert_status(422);
            }
        }
        delete_drive(&user, default_id).await?;
        let drives = list_drives(&user).await?;
        assert_eq!(drives.len(), 2);
        assert!(drives.iter().all(|drive| !drive.is_default));
        assert_eq!(
            db::query!("SELECT destination_kind FROM telegram_sessions WHERE id={session}")
                .scalar::<String>()
                .await?
                .as_deref(),
            Some("saved_messages")
        );
        Ok(())
    }
}
