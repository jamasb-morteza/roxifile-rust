use crate::support::telegram::{proxy::ProxyFile, proxy_probe, proxy_registry};
use laravel::console::{Console, command};
use std::path::Path;

/// Register a SOCKS5 route from a private 0600 file; the URL is never a CLI argument.
#[command("proxy:create")]
async fn create(user_id: i64, name: String, route_file: String, console: &mut Console) -> laravel::Result<()> {
    let route = ProxyFile::open(Path::new(&route_file))?.read()?;
    let id = proxy_registry::create(user_id, &name, &route).await?;
    console.success(format!("Registered proxy {id}; scheduled probes disabled."));
    Ok(())
}
/// Replace a registered route from a private file.
#[command("proxy:update")]
async fn update(user_id: i64, proxy_id: i64, name: String, route_file: String) -> laravel::Result<()> {
    let route = ProxyFile::open(Path::new(&route_file))?.read()?;
    proxy_registry::update(user_id, proxy_id, &name, &route).await
}
/// Enable or disable a proxy; explicitly opt in to scheduled probes.
#[command("proxy:configure")]
async fn configure(
    user_id: i64,
    proxy_id: i64,
    #[arg(long)] enabled: bool,
    #[arg(long)] scheduled: bool,
) -> laravel::Result<()> {
    proxy_registry::configure(user_id, proxy_id, enabled, scheduled).await
}
/// Delete an unassigned proxy and its probe history.
#[command("proxy:delete")]
async fn delete(user_id: i64, proxy_id: i64) -> laravel::Result<()> {
    proxy_registry::delete(user_id, proxy_id).await
}
/// Assign or clear a session's managed proxy.
#[command("proxy:assign")]
async fn assign(user_id: i64, session_id: i64, proxy_id: Option<i64>) -> laravel::Result<()> {
    proxy_registry::assign(user_id, session_id, proxy_id).await
}
/// Owner-scoped redacted registry and latest DC2 TCP tunnel status.
#[command("proxy:list")]
async fn list(
    user_id: i64,
    #[arg(long, default_value_t = 0)] after: i64,
    console: &mut Console,
) -> laravel::Result<()> {
    for p in proxy_registry::list(user_id, after).await? {
        console.line(format!(
            "{} {} enabled={} scheduled={} revision={} dc2_tunnel={} mtproto={}",
            p.id,
            p.name,
            p.enabled,
            p.scheduled,
            p.revision,
            p.latest.as_deref().unwrap_or("unknown"),
            p.mtproto.as_deref().unwrap_or("unknown")
        ));
    }
    Ok(())
}
/// Probe the fixed DC2 tunnel through a registered proxy; no Telegram login or message.
#[command("proxy:probe")]
async fn probe(user_id: i64, proxy_id: i64, console: &mut Console) -> laravel::Result<()> {
    let samples = proxy_probe::run(user_id, proxy_id).await?;
    if samples.is_empty() {
        console.line("Probe not due; minimum interval is five minutes.");
    }
    for s in samples {
        console.line(format!("{} {} {} ms", s.layer, s.outcome, s.duration_ms));
    }
    Ok(())
}
/// Show redacted recent probe samples for the current route revision.
#[command("proxy:history")]
async fn history(user_id: i64, proxy_id: i64, console: &mut Console) -> laravel::Result<()> {
    for s in proxy_probe::history(user_id, proxy_id).await? {
        console.line(format!(
            "{} {} {} {} ms",
            s.finished_ms, s.layer, s.outcome, s.duration_ms
        ));
    }
    Ok(())
}
