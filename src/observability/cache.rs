//! Fail-open, owner-scoped read-through metadata caching over `laravel::cache`.
//! PostgreSQL remains authoritative for all durable state; cache errors fall back cleanly.
use laravel::cache;
use laravel::time::ToSpan;
use serde::{Serialize, de::DeserializeOwned};
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};

static CACHE_HITS: AtomicU64 = AtomicU64::new(0);
static CACHE_MISSES: AtomicU64 = AtomicU64::new(0);
static CACHE_ERRORS: AtomicU64 = AtomicU64::new(0);
static CACHE_INVALIDATIONS: AtomicU64 = AtomicU64::new(0);
static CATALOG_EPOCH_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CacheMetricsSnapshot {
    pub hits: u64,
    pub misses: u64,
    pub errors: u64,
    pub invalidations: u64,
    pub hit_rate_percent: Option<f64>,
}

pub fn snapshot() -> CacheMetricsSnapshot {
    let hits = CACHE_HITS.load(Ordering::Relaxed);
    let misses = CACHE_MISSES.load(Ordering::Relaxed);
    let total = hits + misses;
    let hit_rate_percent = (total > 0).then(|| (hits as f64 * 100.0) / total as f64);
    CacheMetricsSnapshot {
        hits,
        misses,
        errors: CACHE_ERRORS.load(Ordering::Relaxed),
        invalidations: CACHE_INVALIDATIONS.load(Ordering::Relaxed),
        hit_rate_percent,
    }
}

pub fn reset_metrics() {
    CACHE_HITS.store(0, Ordering::Relaxed);
    CACHE_MISSES.store(0, Ordering::Relaxed);
    CACHE_ERRORS.store(0, Ordering::Relaxed);
    CACHE_INVALIDATIONS.store(0, Ordering::Relaxed);
}

pub fn tags_key(owner: i64) -> String {
    format!("roxi:v1:u{owner}:tags")
}

pub fn saved_searches_key(owner: i64) -> String {
    format!("roxi:v1:u{owner}:saved_searches")
}

pub fn media_chats_key(owner: i64) -> String {
    format!("roxi:v1:u{owner}:media_chats")
}

pub fn music_stats_key(owner: i64) -> String {
    format!("roxi:v1:u{owner}:music_stats")
}

pub fn storage_capabilities_key(owner: i64) -> String {
    format!("roxi:v1:u{owner}:storage_caps")
}

pub fn catalog_epoch_key(owner: i64) -> String {
    format!("roxi:v1:u{owner}:cat_epoch")
}

pub fn catalog_files_key(owner: i64, epoch: u64, fp: &str, scope: &str) -> String {
    format!("roxi:v1:u{owner}:e{epoch}:fp{fp}:files:{scope}")
}

pub fn catalog_dirs_key(owner: i64, epoch: u64, fp: &str, scope: &str) -> String {
    format!("roxi:v1:u{owner}:e{epoch}:fp{fp}:dirs:{scope}")
}

pub fn catalog_breadcrumbs_key(owner: i64, epoch: u64, fp: &str, dir_id: i64) -> String {
    format!("roxi:v1:u{owner}:e{epoch}:fp{fp}:crumbs:{dir_id}")
}

pub fn file_properties_key(owner: i64, epoch: u64, fp: &str, file_id: i64) -> String {
    format!("roxi:v1:u{owner}:e{epoch}:fp{fp}:props:{file_id}")
}

pub fn storage_quota_key(owner: i64, epoch: u64, fp: &str) -> String {
    format!("roxi:v1:u{owner}:e{epoch}:fp{fp}:quota")
}

pub fn metadata_ttl() -> laravel::time::Span {
    60.seconds()
}

pub fn media_ttl() -> laravel::time::Span {
    45.seconds()
}

pub fn capabilities_ttl() -> laravel::time::Span {
    30.seconds()
}

pub fn catalog_ttl() -> laravel::time::Span {
    30.seconds()
}

pub fn quota_ttl() -> laravel::time::Span {
    30.seconds()
}

pub async fn get_or_load<T, F, Fut>(key: &str, ttl: laravel::time::Span, loader: F) -> laravel::Result<T>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Fut,
    Fut: Future<Output = laravel::Result<T>>,
{
    match cache::get::<T>(key).await {
        Ok(Some(value)) => {
            CACHE_HITS.fetch_add(1, Ordering::Relaxed);
            return Ok(value);
        }
        Ok(None) => {
            CACHE_MISSES.fetch_add(1, Ordering::Relaxed);
        }
        Err(_) => {
            CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
        }
    }

    let fresh = loader().await?;
    if cache::put(key, &fresh, ttl).await.is_err() {
        CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
    }
    Ok(fresh)
}

pub async fn forget(key: &str) {
    match cache::forget(key).await {
        Ok(_) => {
            CACHE_INVALIDATIONS.fetch_add(1, Ordering::Relaxed);
        }
        Err(_) => {
            CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub async fn invalidate_tags(owner: i64) {
    forget(&tags_key(owner)).await;
}

pub async fn invalidate_saved_searches(owner: i64) {
    forget(&saved_searches_key(owner)).await;
}

pub async fn invalidate_media_chats(owner: i64) {
    forget(&media_chats_key(owner)).await;
}

pub async fn invalidate_music_stats(owner: i64) {
    forget(&music_stats_key(owner)).await;
}

pub async fn invalidate_storage_capabilities(owner: i64) {
    forget(&storage_capabilities_key(owner)).await;
}

pub async fn catalog_epoch(owner: i64) -> u64 {
    match cache::get::<u64>(&catalog_epoch_key(owner)).await {
        Ok(Some(v)) => v,
        Ok(None) => 0,
        Err(_) => {
            CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

pub async fn bump_catalog_epoch(owner: i64) {
    let next = CATALOG_EPOCH_SEQ.fetch_add(1, Ordering::Relaxed);
    match cache::put(&catalog_epoch_key(owner), &next, 3600.seconds()).await {
        Ok(_) => {
            CACHE_INVALIDATIONS.fetch_add(1, Ordering::Relaxed);
        }
        Err(_) => {
            CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
        }
    }
}
