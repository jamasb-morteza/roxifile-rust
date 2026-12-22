//! Owner-scoped persistence of opaque client-side vault envelopes per Telegram connection.
use crate::domains::identity;
use crate::domains::protection::dto::vaults::{VaultEnvelope, VaultSummary};
use crate::models::{TelegramSession, User};
use laravel::db;

pub async fn list_vaults(user: &User) -> laravel::Result<Vec<VaultSummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT s.id, s.kind, s.telegram_account_id, v.envelope_json,
                floor(extract(epoch FROM v.updated_at))::bigint::text AS updated_at_unix
         FROM telegram_sessions s
         LEFT JOIN protection_vault_envelopes v ON v.connection_id = s.id AND v.user_id = s.user_id
         WHERE s.user_id = {owner} AND s.state = 'authorized'
         ORDER BY s.id"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let kind: String = row.try_get("kind")?;
        let account: Option<i64> = row.try_get("telegram_account_id")?;
        let envelope = row
            .try_get::<Option<String>>("envelope_json")?
            .map(|raw| serde_json::from_str::<VaultEnvelope>(&raw))
            .transpose()?;
        out.push(VaultSummary {
            connection_id: row.try_get::<i64>("id")?.to_string(),
            label: match account {
                Some(id) => format!("{kind} #{id}"),
                None => kind,
            },
            envelope,
            updated_at_unix: row.try_get("updated_at_unix")?,
        });
    }
    Ok(out)
}

async fn require_owned_connection(user: &User, connection_id: i64) -> laravel::Result<()> {
    let owned = TelegramSession::query()
        .filter(
            TelegramSession::id.eq(connection_id)
                & TelegramSession::user_id.eq(user.id)
                & TelegramSession::state.eq("authorized"),
        )
        .exists()
        .await?;
    if owned {
        Ok(())
    } else {
        Err(laravel::abort_with(404, "Storage connection not found."))
    }
}

pub async fn create_vault(user: &User, connection_id: i64, envelope: &VaultEnvelope) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if !envelope.validate() {
        return Err(laravel::abort_with(422, "Invalid vault envelope."));
    }
    require_owned_connection(user, connection_id).await?;
    let json = serde_json::to_string(envelope)?;
    let inserted = db::query!(
        "INSERT INTO protection_vault_envelopes(user_id, connection_id, envelope_json)
         VALUES({owner}, {connection_id}, {json})
         ON CONFLICT (user_id, connection_id) DO NOTHING
         RETURNING connection_id"
    )
    .scalar::<i64>()
    .await?;
    if inserted.is_none() {
        return Err(laravel::abort_with(409, "A vault already exists for this connection."));
    }
    Ok(())
}

/// Replaces an existing envelope after a password change or recovery-kit rotation.
pub async fn replace_vault(user: &User, connection_id: i64, envelope: &VaultEnvelope) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if !envelope.validate() {
        return Err(laravel::abort_with(422, "Invalid vault envelope."));
    }
    let json = serde_json::to_string(envelope)?;
    let updated = db::query!(
        "UPDATE protection_vault_envelopes
         SET envelope_json = {json}, updated_at = clock_timestamp()
         WHERE user_id = {owner} AND connection_id = {connection_id}
         RETURNING connection_id"
    )
    .scalar::<i64>()
    .await?;
    if updated.is_none() {
        return Err(laravel::abort_with(404, "Vault not found."));
    }
    Ok(())
}
