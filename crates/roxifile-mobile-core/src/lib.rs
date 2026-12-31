uniffi::setup_scaffolding!();

pub mod billing;
pub mod budget;
pub mod catalog;
pub mod error;
pub mod ffi;
pub mod lan_p2p;
pub mod mtproto;
pub mod offline_cache;
pub mod recommendations;
pub mod sharing;
pub mod vault;

use std::path::Path;

pub use roxifile_core;
pub use roxifile_mesh_core;

use budget::{MobilePlatform, MobilePowerBudget};
use catalog::MobileCatalog;
use error::MobileResult;
use offline_cache::{OfflineCacheConfig, OfflineCacheStore};

pub struct MobileCore {
    pub platform: MobilePlatform,
    pub budget: MobilePowerBudget,
    pub catalog: MobileCatalog,
    pub cache: OfflineCacheStore,
}

impl MobileCore {
    pub fn open(data_dir: impl AsRef<Path>, cache_budget_bytes: u64, platform: MobilePlatform) -> MobileResult<Self> {
        let root = data_dir.as_ref();
        let catalog = MobileCatalog::open(root.join("catalog.sqlite3"))?;
        let cache = OfflineCacheStore::open(OfflineCacheConfig::new(root.join("offline_cache"), cache_budget_bytes)?)?;
        Ok(Self {
            platform,
            budget: MobilePowerBudget::default(),
            catalog,
            cache,
        })
    }
}
