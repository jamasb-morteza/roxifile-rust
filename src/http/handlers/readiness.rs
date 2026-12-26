use std::time::Duration;

use laravel::prelude::*;
use laravel::task::{join, timeout};
use laravel::{db, redis};
use serde::Serialize;

const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Serialize)]
pub struct Readiness {
    status: &'static str,
}

pub async fn show() -> (StatusCode, Json<Readiness>) {
    let (postgres, queue_redis, cache_redis) = join!(
        timeout(PROBE_TIMEOUT, db::query!("SELECT 1").select_one()),
        timeout(PROBE_TIMEOUT, redis_ping("default")),
        timeout(PROBE_TIMEOUT, redis_ping("cache")),
    );
    let database_ready = matches!(postgres, Ok(Ok(Some(_))));
    let queue_ready = matches!(queue_redis, Ok(Ok(true)));
    let cache_ready = matches!(cache_redis, Ok(Ok(true)));

    response(database_ready, queue_ready, cache_ready)
}

async fn redis_ping(name: &str) -> laravel::Result<bool> {
    let connection = redis::connection(name)?;
    let reply: String = connection.command("PING").await?;
    Ok(reply == "PONG")
}

fn response(postgres: bool, queue_redis: bool, cache_redis: bool) -> (StatusCode, Json<Readiness>) {
    let (code, status) = if postgres && queue_redis && cache_redis {
        (StatusCode::OK, "ready")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "unavailable")
    };
    (code, Json(Readiness { status }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_requires_every_dependency() {
        for postgres in [false, true] {
            for queue in [false, true] {
                for cache in [false, true] {
                    let (code, Json(body)) = response(postgres, queue, cache);
                    if postgres && queue && cache {
                        assert_eq!(code, StatusCode::OK);
                        assert_eq!(body.status, "ready");
                    } else {
                        assert_eq!(code, StatusCode::SERVICE_UNAVAILABLE);
                        assert_eq!(body.status, "unavailable");
                    }
                }
            }
        }
    }
}
