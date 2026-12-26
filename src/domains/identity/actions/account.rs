use super::super::dto::account::{
    AccountDetails, GetAccountDetailsDto, TelegramConnectionSummary, TelegramIdentitySummary, UpdateProfileDto,
    WebSession,
};
use crate::models::{AccountTelegramIdentity, TelegramSession, TelegramSessionState};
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
    let telegram_identity =
        AccountTelegramIdentity::find(dto.actor.id)
            .await?
            .map(|identity| TelegramIdentitySummary {
                telegram_user_id: identity.telegram_user_id.map(|id| id.to_string()),
                username: identity.username,
                first_name: identity.first_name,
            });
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
    let sessions = actor
        .telegram_sessions()
        .order_by(TelegramSession::is_default.desc())
        .order_by(TelegramSession::id.desc())
        .limit(50)
        .get()
        .await?;
    Ok(sessions
        .into_iter()
        .map(|s| {
            let state = if s.invalid_session_at.is_some() && s.state != TelegramSessionState::Invalidated {
                "invalid_session".to_owned()
            } else {
                s.state.as_str().to_owned()
            };
            TelegramConnectionSummary {
                id: s.id.to_string(),
                kind: s.kind.as_str().to_owned(),
                label: s.label,
                state,
                account_id: s.telegram_account_id.map(|id| id.to_string()),
                home_dc: s.verified_home_dc,
                in_use: s.owner_token.is_some(),
                is_default: s.is_default,
                destination_kind: s.destination_kind.as_str().to_owned(),
                destination_title: s.destination_title,
                quota_bytes: s.quota_bytes.map(|b| b.to_string()),
                shared_enabled: s.shared_enabled,
            }
        })
        .collect())
}

pub(crate) async fn update_profile(dto: UpdateProfileDto<'_>) -> laravel::Result<()> {
    let user = dto.actor;
    update!(user { name: &dto.name }).await?;
    Ok(())
}
