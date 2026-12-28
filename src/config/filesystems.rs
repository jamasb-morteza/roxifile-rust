use laravel::config::filesystems::{Filesystems, LocalDisk};
use laravel::config::{self, Env, Section};

#[config::section]
fn filesystems(env: &Env) -> Filesystems {
    let mut filesystems = Filesystems::from_env(env);
    let path = env
        .get::<String>("ROXIFILE_LOCAL_STORAGE_PATH")
        .unwrap_or_else(|| "storage/app/volumes/local".to_owned());
    filesystems.add_disk("roxifile_volume", LocalDisk::new(path));
    filesystems
}

#[derive(Clone, Section)]
pub struct LocalVolumeStorage {
    #[env("ROXIFILE_LOCAL_STORAGE_ENABLED", default = false)]
    pub enabled: bool,

    #[env("ROXIFILE_LOCAL_STORAGE_PATH", default = "storage/app/volumes/local")]
    pub path: String,

    #[env("ROXIFILE_LOCAL_VOLUME_LABEL", default = "Local Volume")]
    pub label: String,

    #[env("ROXIFILE_LOCAL_STORAGE_MAX_BYTES", default = 10737418240)]
    pub max_bytes: u64,

    #[env("ROXIFILE_LOCAL_STORAGE_READONLY", default = false)]
    pub readonly: bool,

    #[env("ROXIFILE_LOCAL_STORAGE_REQUIRE_MARKER", default = false)]
    pub require_existing_marker: bool,
}
