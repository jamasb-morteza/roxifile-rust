use crate::{
    domains::{
        networking::{proxy::ProxyRoute, proxy_registry},
        telegram::registry::{self, ConnectionKind},
    },
    models::User,
};
use laravel::db;

// Browser creates only a pending personal session. No login RPC or secrets from requests.
pub(in crate::domains::identity) async fn create_pending(actor: &User) -> laravel::Result<i64> {
    let owner = i64::try_from(actor.id)?;
    db::transaction(async |_| {
        db::query!("SELECT id FROM users WHERE id={owner} AND email_verified_at IS NOT NULL FOR UPDATE").scalar::<i64>().await?.ok_or_else(||laravel::abort(403))?;
        if let Some(id)=db::query!("SELECT id FROM telegram_sessions WHERE user_id={owner} AND kind='personal' AND state='pending' ORDER BY id LIMIT 1").scalar::<i64>().await? {
            return Ok(id);
        }
        let count=db::query!("SELECT count(*) FROM telegram_sessions WHERE user_id={owner} AND state<>'invalidated'").scalar::<i64>().await?.unwrap_or(0);
        if count>=10 {return Err(laravel::abort_with(409,"Connection limit reached."));}
        let id=registry::create(owner,ConnectionKind::Personal).await?;
        // Use the operator-configured route only on the local development host.
        // Never accept a client-supplied SOCKS URL or expose its credentials.
        if laravel::config().app.env.is_local() {
            let app_config=laravel::config();
            let config=app_config.section::<crate::config::TelegramLogin>();
            let route=ProxyRoute::parse(&config.proxy_url)?;
            let proxy=proxy_registry::create(owner,"Local storage route",&route).await?;
            proxy_registry::assign(owner,id,Some(proxy)).await?;
        }
        Ok(id)
    }).await
}
