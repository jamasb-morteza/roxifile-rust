use crate::{
    domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::registry::{self, ConnectionKind},
    },
    models::{TelegramSession, TelegramSessionState, User},
};
use laravel::db;

// Browser creates only a pending personal session. No login RPC or secrets from requests.
pub(in crate::domains::identity) async fn create_pending(actor: &User) -> laravel::Result<i64> {
    let owner = i64::try_from(actor.id)?;
    db::transaction(async |_| {
        let _verified = User::query()
            .filter(User::id.eq(actor.id) & User::verified())
            .lock_for_update()
            .first()
            .await?
            .ok_or_else(|| laravel::abort(403))?;
        if let Some(pending) = actor
            .telegram_sessions()
            .filter(TelegramSession::personal() & TelegramSession::state.eq(TelegramSessionState::Pending))
            .order_by(TelegramSession::id)
            .first()
            .await?
        {
            return Ok(pending.id);
        }
        let count = actor
            .telegram_sessions()
            .filter(TelegramSession::active())
            .count()
            .await?;
        if count >= 10 {
            return Err(laravel::abort_with(409, "Connection limit reached."));
        }
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        // Use the operator-configured route only on the local development host.
        // Never accept a client-supplied SOCKS URL or expose its credentials.
        if laravel::config().app.env.is_local() {
            let app_config = laravel::config();
            let config = app_config.section::<crate::config::TelegramLogin>();
            let route = ProxyRoute::parse(&config.proxy_url)?;
            let proxy = proxy_registry::create(owner, "Local storage route", &route).await?;
            proxy_registry::assign(owner, id, Some(proxy)).await?;
        }
        Ok(id)
    })
    .await
}
