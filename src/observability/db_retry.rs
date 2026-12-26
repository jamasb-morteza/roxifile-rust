//! Bounded retry helpers for PostgreSQL serialization failures & deadlocks (`ROXI-18C.11`).
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

static DB_DEADLOCK_RETRIES: AtomicU64 = AtomicU64::new(0);

pub fn deadlock_retries_total() -> u64 {
    DB_DEADLOCK_RETRIES.load(Ordering::Relaxed)
}

pub fn reset_metrics() {
    DB_DEADLOCK_RETRIES.store(0, Ordering::Relaxed);
}

pub fn is_retryable_pg_conflict(err: &laravel::Error) -> bool {
    let text = format!("{err:#}").to_ascii_lowercase();
    text.contains("40p01")
        || text.contains("deadlock detected")
        || text.contains("40001")
        || text.contains("could not serialize access")
}

pub async fn retry_on_deadlock<T, F, Fut>(max_attempts: usize, mut op: F) -> laravel::Result<T>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = laravel::Result<T>>,
{
    let attempts = max_attempts.clamp(1, 8);
    let mut attempt = 0_usize;
    loop {
        attempt += 1;
        match op().await {
            Ok(value) => return Ok(value),
            Err(err) if attempt < attempts && is_retryable_pg_conflict(&err) => {
                DB_DEADLOCK_RETRIES.fetch_add(1, Ordering::Relaxed);
                tracing::warn!(
                    attempt,
                    max_attempts = attempts,
                    "Retryable PostgreSQL deadlock/serialization conflict"
                );
                laravel::task::sleep(Duration::from_millis((attempt as u64) * 15)).await;
            }
            Err(err) => return Err(err),
        }
    }
}
