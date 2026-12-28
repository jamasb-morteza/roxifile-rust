use std::future::Future;
use std::pin::Pin;

pub use roxifile_core::storage_contracts::*;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait StorageProviderAdapter: Send + Sync {
    fn kind(&self) -> &'static str;

    fn capabilities(&self) -> ProviderCapabilities;

    fn probe(&self) -> BoxFuture<'_, laravel::Result<ProviderHealthSnapshot>>;

    fn exists(&self, owner: i64, object_key: &str) -> BoxFuture<'_, laravel::Result<bool>>;

    fn metadata(&self, owner: i64, object_key: &str) -> BoxFuture<'_, laravel::Result<StorageObjectMetadata>>;

    fn put_bytes_verified<'a>(
        &'a self,
        owner: i64,
        object_key: &'a str,
        bytes: &'a [u8],
        expected_sha256_hex: &'a str,
    ) -> BoxFuture<'a, laravel::Result<ProviderWriteReceipt>>;

    fn read_range<'a>(
        &'a self,
        owner: i64,
        object_key: &'a str,
        start: u64,
        end: u64,
    ) -> BoxFuture<'a, laravel::Result<Vec<u8>>>;

    fn delete<'a>(&'a self, owner: i64, object_key: &'a str) -> BoxFuture<'a, laravel::Result<()>>;

    fn quota(&self, owner: i64) -> BoxFuture<'_, laravel::Result<ProviderQuotaSnapshot>>;
}
