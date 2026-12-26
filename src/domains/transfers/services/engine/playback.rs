//! Ephemeral owner-scoped playback pressure. No listening history, file
//! identifiers, remote calls or transfer state are stored in these hints.
use laravel::redis;
use std::time::Duration;

const TTL_SECONDS: u32 = 15;
const TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Pressure {
    #[default]
    Idle,
    Active,
    AtRisk,
}

pub fn enabled() -> bool {
    laravel::config()
        .section::<crate::config::TusProtocol>()
        .music_aware_adaptive
}

pub fn classify(buffer_ms: u32, wait_ms: u32) -> Pressure {
    if buffer_ms < 1500 || wait_ms >= 250 {
        Pressure::AtRisk
    } else {
        Pressure::Active
    }
}

fn keys(owner: i64) -> (String, String) {
    // Shared cache connection across HTTP and worker processes. Dedicated
    // environment Redis DB required, same as the existing queue/cache setup.
    (
        format!("roxifile:playback:v1:{{{owner}}}:active"),
        format!("roxifile:playback:v1:{{{owner}}}:pressure"),
    )
}

pub async fn record(owner: i64, pressure: Pressure) -> laravel::Result<()> {
    if !enabled() || owner <= 0 || pressure == Pressure::Idle {
        return Ok(());
    }
    let (active, risk) = keys(owner);
    // Healthy activity never clears a concurrent tab's pressure.
    let key = if pressure == Pressure::AtRisk { risk } else { active };
    laravel::task::timeout(TIMEOUT, async {
        let _: String = redis::connection("cache")?
            .command("SET")
            .arg(key)
            .arg("1")
            .arg("EX")
            .arg(TTL_SECONDS)
            .await?;
        Ok::<(), laravel::Error>(())
    })
    .await??;
    Ok(())
}

pub async fn read(owner: i64) -> Pressure {
    if !enabled() || owner <= 0 {
        return Pressure::Idle;
    }
    let (active, risk) = keys(owner);
    let result = laravel::task::timeout(TIMEOUT, async {
        let values: Vec<Option<String>> = redis::connection("cache")?
            .command("MGET")
            .arg(active)
            .arg(risk)
            .await?;
        Ok::<_, laravel::Error>(values)
    })
    .await;
    match result {
        Ok(Ok(values)) if values.get(1).is_some_and(|v| v.as_deref() == Some("1")) => Pressure::AtRisk,
        Ok(Ok(values)) if values.first().is_some_and(|v| v.as_deref() == Some("1")) => Pressure::Active,
        // Advisory data unavailable: preserve ordinary adaptive policy, not
        // a transport failure or a new reason to retry a durable attempt.
        _ => Pressure::Idle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn thresholds_distinguish_buffer_risk_and_waiting() {
        assert_eq!(classify(1499, 0), Pressure::AtRisk);
        assert_eq!(classify(1500, 249), Pressure::Active);
        assert_eq!(classify(60_000, 250), Pressure::AtRisk);
        assert_eq!(classify(60_000, 0), Pressure::Active);
    }
}
