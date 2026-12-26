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
static CACHE_OVERSIZED_SKIPS: AtomicU64 = AtomicU64::new(0);
static CACHE_ESTIMATED_ENTRIES: AtomicU64 = AtomicU64::new(0);
static ADMIN_DASHBOARD_EPOCH_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct CacheMetricsSnapshot {
    pub hits: u64,
    pub misses: u64,
    pub errors: u64,
    pub invalidations: u64,
    pub oversized_skips: u64,
    pub estimated_entries: u64,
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
        oversized_skips: CACHE_OVERSIZED_SKIPS.load(Ordering::Relaxed),
        estimated_entries: CACHE_ESTIMATED_ENTRIES.load(Ordering::Relaxed),
        hit_rate_percent,
    }
}

pub fn reset_metrics() {
    CACHE_HITS.store(0, Ordering::Relaxed);
    CACHE_MISSES.store(0, Ordering::Relaxed);
    CACHE_ERRORS.store(0, Ordering::Relaxed);
    CACHE_INVALIDATIONS.store(0, Ordering::Relaxed);
    CACHE_OVERSIZED_SKIPS.store(0, Ordering::Relaxed);
    CACHE_ESTIMATED_ENTRIES.store(0, Ordering::Relaxed);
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

pub fn admin_dashboard_ttl() -> laravel::time::Span {
    15.seconds()
}

pub fn max_cache_value_bytes() -> u64 {
    laravel::config()
        .get::<crate::config::ResourceBudgets>()
        .map(|b| b.normalized().max_cache_value_bytes)
        .unwrap_or_else(|| crate::config::ResourceBudgets::default().max_cache_value_bytes)
}

pub fn admin_dashboard_epoch_key() -> &'static str {
    "roxi:v1:admin:dashboard:epoch"
}

pub fn admin_dashboard_epoch() -> u64 {
    ADMIN_DASHBOARD_EPOCH_SEQ.load(Ordering::Relaxed)
}

pub async fn admin_dashboard_epoch_async() -> u64 {
    let local = ADMIN_DASHBOARD_EPOCH_SEQ.load(Ordering::Relaxed);
    match cache::get::<i64>(admin_dashboard_epoch_key()).await {
        Ok(Some(v)) => u64::try_from(v).unwrap_or(0).max(local),
        Ok(None) => local,
        Err(_) => {
            CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
            local
        }
    }
}

pub fn bump_admin_dashboard_epoch() -> u64 {
    CACHE_INVALIDATIONS.fetch_add(1, Ordering::Relaxed);
    ADMIN_DASHBOARD_EPOCH_SEQ.fetch_add(1, Ordering::Relaxed) + 1
}

pub async fn bump_admin_dashboard_epoch_async() -> u64 {
    let local = ADMIN_DASHBOARD_EPOCH_SEQ.fetch_add(1, Ordering::Relaxed) + 1;
    CACHE_INVALIDATIONS.fetch_add(1, Ordering::Relaxed);
    match cache::increment_or_add(admin_dashboard_epoch_key(), 1, 3600.seconds()).await {
        Ok(v) => u64::try_from(v).unwrap_or(local).max(local),
        Err(_) => {
            CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
            local
        }
    }
}

pub fn admin_dashboard_stats_key(epoch: u64, fp: &str) -> String {
    format!("roxi:v1:admin:dashboard:e{epoch}:fp{fp}")
}

/// Fail-open single-flight read-through loader backed by `laravel::cache::lock`
/// to prevent cache stampedes on expensive aggregate queries while preserving
/// bounded-size enforcement and hit/miss/error metrics.
pub async fn get_or_load_locked<T, F, Fut>(
    key: &str,
    ttl: laravel::time::Span,
    lock_ttl: laravel::time::Span,
    loader: F,
) -> laravel::Result<T>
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
        Ok(None) => {}
        Err(_) => {
            CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
            return loader().await;
        }
    }

    let lock_name = format!("{key}:lock");
    let lock = match cache::lock(&lock_name, lock_ttl) {
        Ok(lock) => lock,
        Err(_) => {
            CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
            return get_or_load(key, ttl, loader).await;
        }
    };

    let mut loader = Some(loader);
    match lock
        .block(2.seconds())
        .get(|| async {
            let loader = loader.take().expect("lock callback runs at most once");
            get_or_load(key, ttl, loader).await
        })
        .await
    {
        Ok(value) => Ok(value),
        Err(err) => {
            if let Some(loader) = loader.take() {
                CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
                if let Ok(Some(value)) = cache::get::<T>(key).await {
                    CACHE_HITS.fetch_add(1, Ordering::Relaxed);
                    return Ok(value);
                }
                return loader().await;
            }
            Err(err)
        }
    }
}

pub async fn get_or_load<T, F, Fut>(key: &str, ttl: laravel::time::Span, loader: F) -> laravel::Result<T>
where
    T: Serialize + DeserializeOwned,
    F: FnOnce() -> Fut,
    Fut: Future<Output = laravel::Result<T>>,
{
    get_or_load_bounded(key, ttl, max_cache_value_bytes(), loader).await
}

pub async fn get_or_load_bounded<T, F, Fut>(
    key: &str,
    ttl: laravel::time::Span,
    max_value_bytes: u64,
    loader: F,
) -> laravel::Result<T>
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
    let limit = max_value_bytes.max(1);
    let oversized = match serde_json::to_vec(&fresh) {
        Ok(bytes) => u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit,
        Err(_) => false,
    };
    if oversized {
        CACHE_OVERSIZED_SKIPS.fetch_add(1, Ordering::Relaxed);
        return Ok(fresh);
    }

    match cache::put(key, &fresh, ttl).await {
        Ok(_) => {
            CACHE_ESTIMATED_ENTRIES.fetch_add(1, Ordering::Relaxed);
        }
        Err(_) => {
            CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
        }
    }
    Ok(fresh)
}

pub async fn forget(key: &str) {
    match cache::forget(key).await {
        Ok(_) => {
            CACHE_INVALIDATIONS.fetch_add(1, Ordering::Relaxed);
            let _ = CACHE_ESTIMATED_ENTRIES.try_update(Ordering::Relaxed, Ordering::Relaxed, |v| v.checked_sub(1));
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
    match cache::get::<i64>(&catalog_epoch_key(owner)).await {
        Ok(Some(v)) => u64::try_from(v).unwrap_or(0),
        Ok(None) => 0,
        Err(_) => {
            CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
            0
        }
    }
}

pub async fn bump_catalog_epoch(owner: i64) {
    match cache::increment_or_add(&catalog_epoch_key(owner), 1, 3600.seconds()).await {
        Ok(_) => {
            CACHE_INVALIDATIONS.fetch_add(1, Ordering::Relaxed);
        }
        Err(_) => {
            CACHE_ERRORS.fetch_add(1, Ordering::Relaxed);
        }
    }
}

pub async fn apply_invalidation(scope: crate::events::CacheInvalidationScope) {
    use crate::events::CacheInvalidationScope;
    match scope {
        CacheInvalidationScope::Tags { owner } => invalidate_tags(owner).await,
        CacheInvalidationScope::SavedSearches { owner } => invalidate_saved_searches(owner).await,
        CacheInvalidationScope::MediaChats { owner } => invalidate_media_chats(owner).await,
        CacheInvalidationScope::MusicStats { owner } => invalidate_music_stats(owner).await,
        CacheInvalidationScope::StorageCapabilities { owner } => invalidate_storage_capabilities(owner).await,
        CacheInvalidationScope::CatalogEpoch { owner } => bump_catalog_epoch(owner).await,
        CacheInvalidationScope::AdminDashboard => {
            let _ = bump_admin_dashboard_epoch_async().await;
        }
    }
}

pub async fn request_invalidation(scope: crate::events::CacheInvalidationScope) {
    if (crate::events::CacheInvalidationRequested { scope })
        .dispatch()
        .await
        .is_err()
    {
        apply_invalidation(scope).await;
    }
}
