use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::catalog::{MobileCatalog, OfflineAssetKind, OfflineCacheEntry, now_unix};
use crate::error::{MobileCoreError, MobileResult};

pub const MIN_CACHE_BUDGET_BYTES: u64 = 1024 * 1024;
pub const MIN_CACHE_CHUNK_BYTES: usize = 16 * 1024;
pub const DEFAULT_CACHE_CHUNK_BYTES: usize = 64 * 1024;
pub const MAX_CACHE_CHUNK_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug)]
pub struct OfflineCacheConfig {
    pub root_dir: PathBuf,
    pub budget_bytes: u64,
    pub stream_chunk_bytes: usize,
}

impl OfflineCacheConfig {
    pub fn new(root_dir: impl Into<PathBuf>, budget_bytes: u64) -> MobileResult<Self> {
        Self::with_chunk_size(root_dir, budget_bytes, DEFAULT_CACHE_CHUNK_BYTES)
    }

    pub fn with_chunk_size(
        root_dir: impl Into<PathBuf>,
        budget_bytes: u64,
        stream_chunk_bytes: usize,
    ) -> MobileResult<Self> {
        if budget_bytes < MIN_CACHE_BUDGET_BYTES {
            return Err(MobileCoreError::InvalidInput(format!(
                "offline cache budget must be at least {MIN_CACHE_BUDGET_BYTES} bytes"
            )));
        }
        Ok(Self {
            root_dir: root_dir.into(),
            budget_bytes,
            stream_chunk_bytes: stream_chunk_bytes.clamp(MIN_CACHE_CHUNK_BYTES, MAX_CACHE_CHUNK_BYTES),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheUsage {
    pub used_bytes: u64,
    pub pinned_bytes: u64,
    pub budget_bytes: u64,
    pub entry_count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReconcileReport {
    pub removed_temp_files: usize,
    pub removed_orphan_blobs: usize,
    pub removed_stale_rows: usize,
}

fn validate_key(raw: &str, field: &str) -> MobileResult<()> {
    let valid = !raw.is_empty()
        && raw.len() <= 128
        && raw
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'.' | b'_' | b'-'));
    if !valid {
        return Err(MobileCoreError::InvalidInput(format!(
            "invalid {field}: allowed characters are [A-Za-z0-9:._-], length 1..=128"
        )));
    }
    Ok(())
}

fn normalize_sha256_hex(raw: &str) -> MobileResult<String> {
    let lower = raw.trim().to_ascii_lowercase();
    if lower.len() != 64 || !lower.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(MobileCoreError::InvalidInput(
            "expected_sha256_hex must be a 64-character hexadecimal SHA-256 digest".to_owned(),
        ));
    }
    Ok(lower)
}

fn hex_digest(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn blob_name_for(owner_scope: &str, cache_key: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(owner_scope.as_bytes());
    hasher.update([0u8]);
    hasher.update(cache_key.as_bytes());
    format!("{}.bin", hex_digest(&hasher.finalize()))
}

fn random_part_name() -> MobileResult<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|err| MobileCoreError::Storage(format!("random part name failed: {err}")))?;
    Ok(format!("{}.part", hex_digest(&bytes)))
}

fn compute_file_digest(path: &Path, chunk_size: usize) -> MobileResult<(u64, String)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; chunk_size];
    let mut total = 0u64;
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                hasher.update(&buf[..n]);
                total = total.saturating_add(n as u64);
            }
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err.into()),
        }
    }
    Ok((total, hex_digest(&hasher.finalize())))
}

pub struct OfflineCacheStore {
    blobs_dir: PathBuf,
    tmp_dir: PathBuf,
    budget_bytes: u64,
    stream_chunk_bytes: usize,
}

impl OfflineCacheStore {
    pub fn open(config: OfflineCacheConfig) -> MobileResult<Self> {
        let blobs_dir = config.root_dir.join("blobs");
        let tmp_dir = config.root_dir.join("tmp");
        fs::create_dir_all(&blobs_dir)?;
        fs::create_dir_all(&tmp_dir)?;
        Ok(Self {
            blobs_dir,
            tmp_dir,
            budget_bytes: config.budget_bytes,
            stream_chunk_bytes: config.stream_chunk_bytes,
        })
    }

    pub fn budget_bytes(&self) -> u64 {
        self.budget_bytes
    }

    #[allow(clippy::too_many_arguments)]
    pub fn store_from_reader<R: Read>(
        &self,
        catalog: &MobileCatalog,
        owner_scope: &str,
        cache_key: &str,
        kind: OfflineAssetKind,
        expected_sha256_hex: &str,
        expected_size_bytes: u64,
        pinned: bool,
        reader: &mut R,
    ) -> MobileResult<OfflineCacheEntry> {
        validate_key(owner_scope, "owner_scope")?;
        validate_key(cache_key, "cache_key")?;
        let expected_sha = normalize_sha256_hex(expected_sha256_hex)?;
        if expected_size_bytes > self.budget_bytes {
            return Err(MobileCoreError::BudgetExceeded {
                required_bytes: expected_size_bytes,
                available_bytes: self.budget_bytes,
            });
        }

        let part_path = self.tmp_dir.join(random_part_name()?);
        let mut part_file = File::create(&part_path)?;
        let mut hasher = Sha256::new();
        let mut buf = vec![0u8; self.stream_chunk_bytes];
        let mut written = 0u64;

        let stream_res = (|| -> MobileResult<()> {
            loop {
                match reader.read(&mut buf) {
                    Ok(0) => break,
                    Ok(n) => {
                        written = written
                            .checked_add(n as u64)
                            .ok_or_else(|| MobileCoreError::Storage("offline cache stream overflow".to_owned()))?;
                        if written > expected_size_bytes {
                            return Err(MobileCoreError::IntegrityMismatch {
                                expected: format!("size={expected_size_bytes}"),
                                actual: format!("size>={written}"),
                            });
                        }
                        if written > self.budget_bytes {
                            return Err(MobileCoreError::BudgetExceeded {
                                required_bytes: written,
                                available_bytes: self.budget_bytes,
                            });
                        }
                        part_file.write_all(&buf[..n])?;
                        hasher.update(&buf[..n]);
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(err) => return Err(err.into()),
                }
            }
            part_file.sync_all()?;
            Ok(())
        })();

        drop(part_file);
        if let Err(err) = stream_res {
            let _ = fs::remove_file(&part_path);
            return Err(err);
        }

        let actual_sha = hex_digest(&hasher.finalize());
        if written != expected_size_bytes {
            let _ = fs::remove_file(&part_path);
            return Err(MobileCoreError::IntegrityMismatch {
                expected: format!("size={expected_size_bytes}"),
                actual: format!("size={written}"),
            });
        }
        if actual_sha != expected_sha {
            let _ = fs::remove_file(&part_path);
            return Err(MobileCoreError::IntegrityMismatch {
                expected: expected_sha,
                actual: actual_sha,
            });
        }

        let existing = catalog.get_cache_entry(owner_scope, cache_key)?;
        let (used_bytes, _, _) = catalog.total_cache_bytes()?;
        let replacing_bytes = existing.as_ref().map_or(0, |e| e.size_bytes);
        let mut projected = used_bytes.saturating_sub(replacing_bytes).saturating_add(written);

        let mut to_evict = Vec::new();
        if projected > self.budget_bytes {
            let candidates = catalog.list_unpinned_eviction_candidates(owner_scope, cache_key)?;
            for candidate in candidates {
                if projected <= self.budget_bytes {
                    break;
                }
                projected = projected.saturating_sub(candidate.size_bytes);
                to_evict.push(candidate);
            }
        }
        if projected > self.budget_bytes {
            let _ = fs::remove_file(&part_path);
            let available = self
                .budget_bytes
                .saturating_sub(used_bytes.saturating_sub(replacing_bytes));
            return Err(MobileCoreError::BudgetExceeded {
                required_bytes: written,
                available_bytes: available,
            });
        }

        let blob_name = blob_name_for(owner_scope, cache_key);
        let dest_path = self.blobs_dir.join(&blob_name);
        if let Err(err) = fs::rename(&part_path, &dest_path) {
            let _ = fs::remove_file(&part_path);
            return Err(err.into());
        }

        let ts = now_unix();
        let entry = OfflineCacheEntry {
            cache_key: cache_key.to_owned(),
            owner_scope: owner_scope.to_owned(),
            kind,
            blob_name,
            size_bytes: written,
            sha256_hex: actual_sha,
            pinned,
            created_at_unix: existing.map_or(ts, |e| e.created_at_unix),
            last_accessed_at_unix: ts,
        };
        catalog.upsert_cache_entry(&entry)?;

        for evicted in to_evict {
            let _ = catalog.delete_cache_entry(&evicted.owner_scope, &evicted.cache_key);
            let _ = fs::remove_file(self.blobs_dir.join(&evicted.blob_name));
        }

        Ok(entry)
    }

    pub fn verify_and_get_path(
        &self,
        catalog: &MobileCatalog,
        owner_scope: &str,
        cache_key: &str,
    ) -> MobileResult<PathBuf> {
        let Some(entry) = catalog.get_cache_entry(owner_scope, cache_key)? else {
            return Err(MobileCoreError::NotFound(format!(
                "offline cache entry {owner_scope}/{cache_key}"
            )));
        };
        let path = self.blobs_dir.join(&entry.blob_name);
        if !path.is_file() {
            let _ = catalog.delete_cache_entry(owner_scope, cache_key);
            return Err(MobileCoreError::NotFound(format!(
                "offline cache blob missing for {owner_scope}/{cache_key}"
            )));
        }
        let (actual_size, actual_sha) = compute_file_digest(&path, self.stream_chunk_bytes)?;
        if actual_size != entry.size_bytes || actual_sha != entry.sha256_hex {
            let _ = fs::remove_file(&path);
            let _ = catalog.delete_cache_entry(owner_scope, cache_key);
            return Err(MobileCoreError::IntegrityMismatch {
                expected: format!("{}:{}", entry.size_bytes, entry.sha256_hex),
                actual: format!("{actual_size}:{actual_sha}"),
            });
        }
        catalog.touch_cache_entry(owner_scope, cache_key, now_unix())?;
        Ok(path)
    }

    pub fn set_pinned(
        &self,
        catalog: &MobileCatalog,
        owner_scope: &str,
        cache_key: &str,
        pinned: bool,
    ) -> MobileResult<bool> {
        catalog.set_cache_entry_pinned(owner_scope, cache_key, pinned)
    }

    pub fn remove(&self, catalog: &MobileCatalog, owner_scope: &str, cache_key: &str) -> MobileResult<bool> {
        let Some(removed) = catalog.delete_cache_entry(owner_scope, cache_key)? else {
            return Ok(false);
        };
        let _ = fs::remove_file(self.blobs_dir.join(&removed.blob_name));
        Ok(true)
    }

    pub fn usage(&self, catalog: &MobileCatalog) -> MobileResult<CacheUsage> {
        let (used_bytes, pinned_bytes, entry_count) = catalog.total_cache_bytes()?;
        Ok(CacheUsage {
            used_bytes,
            pinned_bytes,
            budget_bytes: self.budget_bytes,
            entry_count,
        })
    }

    pub fn reconcile(&self, catalog: &MobileCatalog) -> MobileResult<ReconcileReport> {
        let mut report = ReconcileReport::default();
        if self.tmp_dir.is_dir() {
            for item in fs::read_dir(&self.tmp_dir)? {
                let entry = item?;
                if entry.path().is_file() {
                    fs::remove_file(entry.path())?;
                    report.removed_temp_files += 1;
                }
            }
        }

        let entries = catalog.list_cache_entries()?;
        let mut known_blobs = HashSet::with_capacity(entries.len());
        for entry in entries {
            let blob_path = self.blobs_dir.join(&entry.blob_name);
            if blob_path.is_file() {
                known_blobs.insert(entry.blob_name);
            } else {
                let _ = catalog.delete_cache_entry(&entry.owner_scope, &entry.cache_key);
                report.removed_stale_rows += 1;
            }
        }

        if self.blobs_dir.is_dir() {
            for item in fs::read_dir(&self.blobs_dir)? {
                let entry = item?;
                let path = entry.path();
                if path.is_file() {
                    let name = entry.file_name().to_string_lossy().into_owned();
                    if !known_blobs.contains(&name) {
                        fs::remove_file(path)?;
                        report.removed_orphan_blobs += 1;
                    }
                }
            }
        }

        Ok(report)
    }
}
