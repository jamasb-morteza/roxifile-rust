use super::providers::{BoxFuture, StorageProviderAdapter};
use crate::config::LocalVolumeStorage;
use crate::domains::storage::actions::cross_provider::hex_lower;
use crate::domains::transfers::durable::spool::VerifiedSource;
use futures_util::stream;
use laravel::config::filesystems::LocalDisk;
use laravel::storage::{self, Bytes, Disk};
use laravel::stream::TryStreamExt;
use roxifile_core::storage_contracts::{
    ProviderCapabilities, ProviderHealthSnapshot, ProviderQuotaSnapshot, ProviderWriteReceipt, StorageObjectMetadata,
    capability_matrix, validate_confined_object_key,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use tokio::io::{AsyncReadExt, AsyncSeekExt};

pub const VOLUME_MARKER_FILE: &str = ".roxifile-volume.json";
pub const VOLUME_MARKER_SCHEMA: &str = "roxifile.local-volume.v1";
const MAX_RANGE_RESPONSE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VolumeMarker {
    pub schema: String,
    pub volume_id: String,
    pub label: String,
    pub created_at_unix: i64,
}

#[derive(Clone)]
pub struct LocalVolumeProvider {
    config: LocalVolumeStorage,
    disk: Disk,
    marker: VolumeMarker,
}

fn generate_volume_id() -> laravel::Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| laravel::abort_with(500, "Random generator failed."))?;
    Ok(format!("vol-{}", hex_lower(&bytes)))
}

fn generate_temp_suffix() -> laravel::Result<String> {
    let mut bytes = [0u8; 12];
    getrandom::fill(&mut bytes).map_err(|_| laravel::abort_with(500, "Random generator failed."))?;
    Ok(hex_lower(&bytes))
}

fn validate_sha256_hex(raw: &str) -> laravel::Result<String> {
    let s = raw.trim().to_ascii_lowercase();
    if s.len() != 64 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(laravel::abort_with(422, "Invalid SHA-256 digest."));
    }
    Ok(s)
}

fn owner_rel_path(owner: i64, object_key: &str) -> laravel::Result<String> {
    if owner <= 0 {
        return Err(laravel::abort_with(400, "Invalid owner."));
    }
    let key = validate_confined_object_key(object_key).map_err(|msg| laravel::abort_with(422, msg))?;
    Ok(format!("owners/{owner}/{key}"))
}

fn owner_temp_path(owner: i64) -> laravel::Result<String> {
    let suffix = generate_temp_suffix()?;
    Ok(format!("owners/{owner}/.tmp/{suffix}.part"))
}

impl LocalVolumeProvider {
    pub async fn open(config: &LocalVolumeStorage) -> laravel::Result<Self> {
        if !config.enabled {
            return Err(laravel::abort_with(409, "Local volume storage is disabled."));
        }
        let path = config.path.trim();
        if path.is_empty() || path.contains('\0') {
            return Err(laravel::abort_with(500, "Local volume path is not configured."));
        }
        let disk = storage::build(LocalDisk::new(path))?;
        let exists = disk.exists(VOLUME_MARKER_FILE).await?;
        let marker = if exists {
            let marker: VolumeMarker = disk
                .json(VOLUME_MARKER_FILE)
                .await
                .map_err(|_| laravel::abort_with(503, "Persistent volume marker invalid; mount not verified."))?;
            if marker.schema != VOLUME_MARKER_SCHEMA || marker.volume_id.trim().is_empty() {
                return Err(laravel::abort_with(
                    503,
                    "Persistent volume marker invalid; mount not verified.",
                ));
            }
            marker
        } else {
            if config.require_existing_marker || config.readonly {
                return Err(laravel::abort_with(
                    503,
                    "Persistent volume marker missing; mount not verified.",
                ));
            }
            let marker = VolumeMarker {
                schema: VOLUME_MARKER_SCHEMA.to_owned(),
                volume_id: generate_volume_id()?,
                label: config.label.trim().to_owned(),
                created_at_unix: laravel::now().timestamp().as_second(),
            };
            let json = serde_json::to_string_pretty(&marker)?;
            disk.put(VOLUME_MARKER_FILE, json).await?;
            marker
        };

        Ok(Self {
            config: config.clone(),
            disk,
            marker,
        })
    }

    pub fn volume_key(&self) -> &str {
        &self.marker.volume_id
    }

    pub fn config(&self) -> &LocalVolumeStorage {
        &self.config
    }

    pub fn root_path(&self) -> laravel::Result<PathBuf> {
        self.disk
            .path("")?
            .ok_or_else(|| laravel::abort_with(500, "Local volume root path unavailable."))
    }

    pub fn filesystem_space(&self) -> (Option<u64>, Option<u64>) {
        let Ok(root) = self.root_path() else {
            return (None, None);
        };
        let Ok(stat) = rustix::fs::statvfs(&root) else {
            return (None, None);
        };
        let frsize = if stat.f_frsize > 0 { stat.f_frsize } else { stat.f_bsize };
        let total = stat.f_blocks.saturating_mul(frsize);
        let free = stat.f_bavail.saturating_mul(frsize);
        (Some(total), Some(free))
    }

    fn require_writable(&self) -> laravel::Result<()> {
        if self.config.readonly {
            return Err(laravel::abort_with(409, "Local volume storage is read-only."));
        }
        Ok(())
    }

    async fn readback_verify(&self, rel_path: &str, expected_size: u64, expected_sha: &str) -> laravel::Result<()> {
        let mut file = self.disk.read_stream(rel_path).await?;
        let mut hasher = Sha256::new();
        let mut read_bytes = 0_u64;
        while let Some(chunk) = file.stream.try_next().await? {
            read_bytes = read_bytes.saturating_add(chunk.len() as u64);
            hasher.update(&chunk);
        }
        let actual_sha = hex_lower(&hasher.finalize());
        if read_bytes != expected_size || actual_sha != expected_sha {
            return Err(laravel::abort_with(409, "Local volume integrity verification failed."));
        }
        Ok(())
    }

    pub async fn put_verified_source(
        &self,
        owner: i64,
        object_key: &str,
        source: &VerifiedSource,
        expected_sha256_hex: &str,
    ) -> laravel::Result<ProviderWriteReceipt> {
        self.require_writable()?;
        let expected_sha = validate_sha256_hex(expected_sha256_hex)?;
        let clean_key = validate_confined_object_key(object_key).map_err(|msg| laravel::abort_with(422, msg))?;
        let final_rel = owner_rel_path(owner, &clean_key)?;
        let tmp_rel = owner_temp_path(owner)?;

        let (tx, rx) = tokio::sync::mpsc::channel::<laravel::Result<Bytes>>(2);
        let byte_stream = stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|item| (item, rx)) });
        let write_fut = self.disk.write_stream(&tmp_rel, byte_stream);
        let feed_fut = async {
            let mut offset = 0_u64;
            let mut hasher = Sha256::new();
            while offset < source.size {
                let chunk = source.read_next(offset, source.size).await?;
                if chunk.is_empty() {
                    return Err(laravel::abort_with(409, "Local volume integrity verification failed."));
                }
                hasher.update(&chunk);
                offset = offset.saturating_add(chunk.len() as u64);
                if tx.send(Ok(Bytes::from(chunk))).await.is_err() {
                    return Err(laravel::abort_with(500, "Local volume write stream interrupted."));
                }
            }
            drop(tx);
            let source_sha = hex_lower(&hasher.finalize());
            if offset != source.size || source_sha != expected_sha {
                return Err(laravel::abort_with(409, "Local volume integrity verification failed."));
            }
            Ok::<_, laravel::Error>(())
        };

        let (feed_res, write_res) = tokio::join!(feed_fut, write_fut);
        if let Err(err) = feed_res.and(write_res) {
            let _ = self.disk.delete(&tmp_rel).await;
            return Err(err);
        }

        if let Err(err) = self.readback_verify(&tmp_rel, source.size, &expected_sha).await {
            let _ = self.disk.delete(&tmp_rel).await;
            return Err(err);
        }

        if let Err(err) = self.disk.move_to(&tmp_rel, &final_rel).await {
            let _ = self.disk.delete(&tmp_rel).await;
            return Err(err);
        }

        Ok(ProviderWriteReceipt {
            provider_kind: "local".to_owned(),
            volume_key: Some(self.marker.volume_id.clone()),
            object_key: clean_key,
            size_bytes: source.size,
            sha256_hex: expected_sha,
        })
    }

    pub async fn copy_object(&self, owner: i64, from_key: &str, to_key: &str) -> laravel::Result<()> {
        self.require_writable()?;
        let src = owner_rel_path(owner, from_key)?;
        let dst = owner_rel_path(owner, to_key)?;
        if !self.disk.exists(&src).await? {
            return Err(laravel::abort_with(404, "Local volume object not found."));
        }
        self.disk.copy(&src, &dst).await?;
        Ok(())
    }

    pub async fn read_object_range(
        &self,
        owner: i64,
        object_key: &str,
        start: u64,
        end: u64,
    ) -> laravel::Result<Vec<u8>> {
        if end < start {
            return Err(laravel::abort_with(416, "Requested range not satisfiable."));
        }
        let len = end.saturating_sub(start);
        if len > MAX_RANGE_RESPONSE_BYTES {
            return Err(laravel::abort_with(416, "Requested range exceeds maximum size."));
        }
        let rel = owner_rel_path(owner, object_key)?;
        if !self.disk.exists(&rel).await? {
            return Err(laravel::abort_with(404, "Local volume object not found."));
        }
        let root_canon = tokio::fs::canonicalize(self.root_path()?).await?;
        let abs = self
            .disk
            .path(&rel)?
            .ok_or_else(|| laravel::abort_with(500, "Local volume path unavailable."))?;
        let file_canon = tokio::fs::canonicalize(&abs).await?;
        if !file_canon.starts_with(&root_canon) {
            return Err(laravel::abort_with(403, "Path escapes local volume root."));
        }
        let mut file = tokio::fs::File::open(&file_canon).await?;
        let meta = file.metadata().await?;
        if end > meta.len() {
            return Err(laravel::abort_with(416, "Requested range not satisfiable."));
        }
        file.seek(std::io::SeekFrom::Start(start)).await?;
        let mut buf = vec![0u8; usize::try_from(len).unwrap_or(0)];
        file.read_exact(&mut buf).await?;
        Ok(buf)
    }

    pub async fn delete_object(&self, owner: i64, object_key: &str) -> laravel::Result<()> {
        self.require_writable()?;
        let rel = owner_rel_path(owner, object_key)?;
        self.disk.delete(&rel).await?;
        Ok(())
    }
}

impl StorageProviderAdapter for LocalVolumeProvider {
    fn kind(&self) -> &'static str {
        "local"
    }

    fn capabilities(&self) -> ProviderCapabilities {
        capability_matrix()
            .into_iter()
            .find(|c| c.provider_kind == "local")
            .expect("local capability exists")
    }

    fn probe(&self) -> BoxFuture<'_, laravel::Result<ProviderHealthSnapshot>> {
        Box::pin(async move {
            let ok = self.disk.exists(VOLUME_MARKER_FILE).await.unwrap_or(false);
            Ok(ProviderHealthSnapshot {
                provider_kind: "local".to_owned(),
                healthy: ok,
                readonly: self.config.readonly,
                volume_key: Some(self.marker.volume_id.clone()),
                message: if ok {
                    None
                } else {
                    Some("Persistent volume marker missing; mount not verified.".to_owned())
                },
            })
        })
    }

    fn exists(&self, owner: i64, object_key: &str) -> BoxFuture<'_, laravel::Result<bool>> {
        let object_key = object_key.to_owned();
        Box::pin(async move {
            let rel = owner_rel_path(owner, &object_key)?;
            self.disk.exists(&rel).await
        })
    }

    fn metadata(&self, owner: i64, object_key: &str) -> BoxFuture<'_, laravel::Result<StorageObjectMetadata>> {
        let object_key = object_key.to_owned();
        Box::pin(async move {
            let clean_key = validate_confined_object_key(&object_key).map_err(|msg| laravel::abort_with(422, msg))?;
            let rel = owner_rel_path(owner, &clean_key)?;
            if !self.disk.exists(&rel).await? {
                return Err(laravel::abort_with(404, "Local volume object not found."));
            }
            let meta = self.disk.metadata(&rel).await?;
            let last_modified_unix = meta
                .last_modified
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
            Ok(StorageObjectMetadata {
                object_key: clean_key,
                size_bytes: meta.size,
                mime_type: meta
                    .content_type
                    .unwrap_or_else(|| "application/octet-stream".to_owned()),
                sha256_hex: None,
                last_modified_unix,
            })
        })
    }

    fn put_bytes_verified<'a>(
        &'a self,
        owner: i64,
        object_key: &'a str,
        bytes: &'a [u8],
        expected_sha256_hex: &'a str,
    ) -> BoxFuture<'a, laravel::Result<ProviderWriteReceipt>> {
        Box::pin(async move {
            self.require_writable()?;
            let expected_sha = validate_sha256_hex(expected_sha256_hex)?;
            let clean_key = validate_confined_object_key(object_key).map_err(|msg| laravel::abort_with(422, msg))?;
            let actual_sha = hex_lower(&Sha256::digest(bytes));
            if actual_sha != expected_sha {
                return Err(laravel::abort_with(409, "Local volume integrity verification failed."));
            }
            let final_rel = owner_rel_path(owner, &clean_key)?;
            let tmp_rel = owner_temp_path(owner)?;
            self.disk.put(&tmp_rel, bytes.to_vec()).await?;
            if let Err(err) = self.readback_verify(&tmp_rel, bytes.len() as u64, &expected_sha).await {
                let _ = self.disk.delete(&tmp_rel).await;
                return Err(err);
            }
            if let Err(err) = self.disk.move_to(&tmp_rel, &final_rel).await {
                let _ = self.disk.delete(&tmp_rel).await;
                return Err(err);
            }
            Ok(ProviderWriteReceipt {
                provider_kind: "local".to_owned(),
                volume_key: Some(self.marker.volume_id.clone()),
                object_key: clean_key,
                size_bytes: bytes.len() as u64,
                sha256_hex: expected_sha,
            })
        })
    }

    fn read_range<'a>(
        &'a self,
        owner: i64,
        object_key: &'a str,
        start: u64,
        end: u64,
    ) -> BoxFuture<'a, laravel::Result<Vec<u8>>> {
        Box::pin(self.read_object_range(owner, object_key, start, end))
    }

    fn delete<'a>(&'a self, owner: i64, object_key: &'a str) -> BoxFuture<'a, laravel::Result<()>> {
        Box::pin(self.delete_object(owner, object_key))
    }

    fn quota(&self, _owner: i64) -> BoxFuture<'_, laravel::Result<ProviderQuotaSnapshot>> {
        Box::pin(async move {
            let (disk_total_bytes, disk_free_bytes) = self.filesystem_space();
            Ok(ProviderQuotaSnapshot {
                used_bytes: 0,
                limit_bytes: Some(self.config.max_bytes),
                disk_total_bytes,
                disk_free_bytes,
            })
        })
    }
}
