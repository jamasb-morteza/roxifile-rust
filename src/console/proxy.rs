use crate::domains::networking::{proxy::ProxyFile, proxy_probe, proxy_registry};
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
async fn probe(user_id: i64, proxy_id: i64, #[arg(long)] extended: bool, console: &mut Console) -> laravel::Result<()> {
    let samples = if extended {
        proxy_probe::run_extended(user_id, proxy_id).await?
    } else {
        proxy_probe::run(user_id, proxy_id).await?
    };
    if samples.is_empty() {
        console.line("Probe deferred: not due, already active, or both admission slots busy.");
    }
    for s in samples {
        console.line(format!(
            "{} {} {} ms{}",
            s.layer,
            s.outcome,
            s.duration_ms,
            evidence(&s)
        ));
    }
    Ok(())
}
/// Show redacted recent probe samples for the current route revision.
#[command("proxy:history")]
async fn history(user_id: i64, proxy_id: i64, console: &mut Console) -> laravel::Result<()> {
    for s in proxy_probe::history(user_id, proxy_id).await? {
        console.line(format!(
            "{} {} {} {} ms{}",
            s.finished_ms,
            s.layer,
            s.outcome,
            s.duration_ms,
            evidence(&s)
        ));
    }
    Ok(())
}

fn evidence(s: &proxy_probe::Sample) -> String {
    let mut result = format!(" destination={}", s.destination());
    if let Some(status) = s.http_status {
        result.push_str(&format!(" http_status={status}"));
    }
    if let Some(count) = s.answer_count {
        result.push_str(&format!(" answers={count}"));
    }
    if let (Some(out), Some(retrans)) = (s.out_segments, s.retransmitted_segments) {
        result.push_str(&format!(
            " host_out_segments={out} host_retransmitted_segments={retrans}"
        ));
    }
    result
}

/// Show recent run-level evidence including interrupted attempts.
#[command("proxy:runs")]
async fn runs(user_id: i64, proxy_id: i64, console: &mut Console) -> laravel::Result<()> {
    for r in proxy_probe::run_history(user_id, proxy_id).await? {
        console.line(format!(
            "{} rev={} {} {} {} result={} started_ms={} finished_ms={} duration_ms={} failure={}/{}",
            r.token,
            r.revision,
            r.source,
            r.mode,
            r.state,
            r.result.as_deref().unwrap_or("-"),
            r.started_ms,
            r.finished_ms.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            r.duration_ms.map(|v| v.to_string()).unwrap_or_else(|| "-".into()),
            r.failure_layer.as_deref().unwrap_or("-"),
            r.failure_code.as_deref().unwrap_or("-")
        ));
    }
    Ok(())
}
/// Observed reachability over retained runs started in the last 24 hours.
#[command("proxy:availability")]
async fn availability(user_id: i64, proxy_id: i64, console: &mut Console) -> laravel::Result<()> {
    let a = proxy_probe::availability(user_id, proxy_id).await?;
    console.line(format!("revision={} enabled={} scheduled={} next_due_ms={} reachable={} unreachable={} unknown={} running={} latest_measurement_ms={}",
        a.revision,a.enabled,a.scheduled,a.next_due_ms,a.reachable,a.unreachable,a.unknown,a.running,a.latest_ms.map(|v|v.to_string()).unwrap_or_else(||"-".into())));
    console.line(match a.percent() {
        Some(p) => format!("Observed reachability: {p:.2}% (not time-based uptime)"),
        None => "Observed reachability: unknown (no measured runs)".into(),
    });
    Ok(())
}
