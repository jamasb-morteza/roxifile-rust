use super::super::dto::account::{
    AccountDetails, GetAccountDetailsDto, TelegramConnectionSummary, TelegramIdentitySummary, UpdateProfileDto,
    WebSession,
};
use laravel::config::session::Driver as SessionDriver;
use laravel::db;
use laravel::model::update;

pub(crate) async fn get_account_details(dto: GetAccountDetailsDto<'_>) -> laravel::Result<AccountDetails> {
    let config = laravel::config();
    let owner = i64::try_from(dto.actor.id)?;
    let inventory_supported = config.session.driver == SessionDriver::Database
        && config.session.table == "sessions"
        && config.session.connection.is_none();
    let sessions = if inventory_supported {
        let current_session = dto.current_session_id;
        let lifetime_seconds = config.session.lifetime.as_secs() as f64;
        db::query!("SELECT id,ip_address,left(user_agent,256) AS user_agent,floor(extract(epoch FROM last_activity))::bigint AS last_activity_unix FROM sessions WHERE user_id={owner} AND last_activity > clock_timestamp() - make_interval(secs=>{lifetime_seconds}) ORDER BY last_activity DESC,id DESC LIMIT 25")
            .select()
            .await?
            .into_iter()
            .map(|row| {
                Ok::<_, laravel::Error>(WebSession {
                    current: row.try_get::<String>("id")? == current_session,
                    ip_address: row.try_get("ip_address")?,
                    user_agent: row.try_get("user_agent")?,
                    last_activity_unix: row.try_get::<i64>("last_activity_unix")?.to_string(),
                })
            })
            .collect::<laravel::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };
    let telegram_connections = list_connections_for_user(dto.actor).await?;
    let telegram_identity = db::query!(
        "SELECT telegram_user_id, username, first_name FROM account_telegram_identities WHERE user_id = {owner} LIMIT 1"
    )
    .select()
    .await?
    .into_iter()
    .next()
    .map(|row| {
        Ok::<_, laravel::Error>(TelegramIdentitySummary {
            telegram_user_id: row.try_get::<Option<i64>>("telegram_user_id")?.map(|id| id.to_string()),
            username: row.try_get("username")?,
            first_name: row.try_get("first_name")?,
        })
    })
    .transpose()?;
    Ok(AccountDetails {
        session_inventory_supported: inventory_supported,
        sessions,
        telegram_connections,
        telegram_identity,
    })
}

pub(crate) async fn list_connections_for_user(
    actor: &crate::models::User,
) -> laravel::Result<Vec<TelegramConnectionSummary>> {
    let owner = i64::try_from(actor.id)?;
    db::query!(
        "SELECT id, kind, label,
                CASE WHEN invalid_session_at IS NOT NULL AND state <> 'invalidated' THEN 'invalid_session' ELSE state END AS state,
                telegram_account_id, verified_home_dc, (owner_token IS NOT NULL) AS in_use,
                is_default, destination_kind, destination_title, quota_bytes, shared_enabled
         FROM telegram_sessions
         WHERE user_id={owner}
         ORDER BY is_default DESC, id DESC
         LIMIT 50"
    )
    .select()
    .await?
    .into_iter()
    .map(|row| {
        Ok::<_, laravel::Error>(TelegramConnectionSummary {
            id: row.try_get::<i64>("id")?.to_string(),
            kind: row.try_get("kind")?,
            label: row.try_get("label")?,
            state: row.try_get("state")?,
            account_id: row.try_get::<Option<i64>>("telegram_account_id")?.map(|id| id.to_string()),
            home_dc: row.try_get("verified_home_dc")?,
            in_use: row.try_get("in_use")?,
            is_default: row.try_get("is_default")?,
            destination_kind: row.try_get("destination_kind")?,
            destination_title: row.try_get("destination_title")?,
            quota_bytes: row.try_get::<Option<i64>>("quota_bytes")?.map(|b| b.to_string()),
            shared_enabled: row.try_get("shared_enabled")?,
        })
    })
    .collect::<laravel::Result<Vec<_>>>()
}

pub(crate) async fn update_profile(dto: UpdateProfileDto<'_>) -> laravel::Result<()> {
    let user = dto.actor;
    update!(user { name: &dto.name }).await?;
    Ok(())
}
