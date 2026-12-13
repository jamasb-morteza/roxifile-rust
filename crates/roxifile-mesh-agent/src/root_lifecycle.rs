//! Persist the enrolled Linux root identity beside the private agent config.
use roxifile_mesh_core::{
    MeshError, MeshResult,
    confined_fs::{ConfinedRoot, RootPin, hex_lower},
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
};

fn pin_path(config: &Path, server: &str, device_id: &str, id: i64) -> MeshResult<PathBuf> {
    let digest = hex_lower(&Sha256::digest(serde_json::to_vec(&(server, device_id, id))?));
    let mut name = config
        .file_name()
        .ok_or_else(|| MeshError::Protocol("invalid config path".into()))?
        .to_os_string();
    name.push(format!(".root-{id}-{}.pin", &digest[..24]));
    Ok(config.with_file_name(name))
}

pub fn pinned_root(config: &Path, server: &str, device_id: &str, id: i64, path: &Path) -> MeshResult<ConfinedRoot> {
    let pin_file = pin_path(config, server, device_id, id)?;
    let pin = match fs::symlink_metadata(&pin_file) {
        Ok(meta) => {
            if !meta.is_file() || meta.mode() & 0o077 != 0 || meta.len() > 8192 {
                return Err(MeshError::Protocol("root pin is not a private regular file".into()));
            }
            let mut file = File::open(&pin_file)?;
            let opened = file.metadata()?;
            if opened.dev() != meta.dev() || opened.ino() != meta.ino() {
                return Err(MeshError::Protocol("root pin replaced".into()));
            }
            let mut contents = Vec::new();
            (&mut file).take(8193).read_to_end(&mut contents)?;
            if contents.len() > 8192 {
                return Err(MeshError::Protocol("oversized root pin".into()));
            }
            serde_json::from_slice::<RootPin>(&contents)?
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let pin = RootPin::capture(path)?;
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&pin_file)?;
            file.write_all(&serde_json::to_vec(&pin)?)?;
            file.sync_all()?;
            File::open(
                pin_file
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .unwrap_or(Path::new(".")),
            )?
            .sync_all()?;
            pin
        }
        Err(err) => return Err(err.into()),
    };
    if !pin.matches_path(path) {
        return Err(MeshError::Protocol(
            "configured root differs from enrolled pin; explicitly re-enroll the root".into(),
        ));
    }
    Ok(ConfinedRoot::from_pin(id, pin))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pin_survives_agent_restart_and_rejects_replaced_root() {
        let temp = tempfile::tempdir().unwrap();
        let config = temp.path().join("agent.json");
        let root = temp.path().join("shared");
        let moved = temp.path().join("original");
        fs::create_dir(&root).unwrap();
        let enrolled = pinned_root(&config, "fixture", "1", 10, &root).unwrap();
        enrolled.ensure_available().unwrap();
        fs::rename(&root, &moved).unwrap();
        fs::create_dir(&root).unwrap();
        let restarted = pinned_root(&config, "fixture", "1", 10, &root).unwrap();
        assert!(restarted.ensure_available().is_err());
        fs::remove_dir(&root).unwrap();
        fs::rename(&moved, &root).unwrap();
        restarted.ensure_available().unwrap();
        assert_eq!(enrolled.pin(), restarted.pin());
    }
}

#[derive(Default)]
pub struct MaintenanceState {
    next: usize,
    janitors: std::collections::HashMap<i64, roxifile_mesh_core::storage_lifecycle::JournalJanitor>,
}

impl MaintenanceState {
    pub fn step(
        &mut self,
        roots: Vec<ConfinedRoot>,
        now: u64,
    ) -> Option<(ConfinedRoot, roxifile_mesh_core::client::PublicationReceipt, PathBuf)> {
        self.janitors
            .retain(|id, _| roots.iter().any(|root| root.root_id == *id));
        if roots.is_empty() {
            return None;
        }
        let root = &roots[self.next % roots.len()];
        self.next = self.next.wrapping_add(1);
        match self.janitors.entry(root.root_id).or_default().step(root, now) {
            Ok(report) => {
                if report.removed > 0 {
                    println!(
                        "Mesh journal cleanup: root={} removed={} released_payload_bytes={}",
                        root.root_id, report.removed, report.released_payload_bytes
                    );
                }
                report.receipt.map(|(receipt, path)| (root.clone(), receipt, path))
            }
            Err(err) => {
                eprintln!("Mesh journal cleanup deferred for root {}: {err}", root.root_id);
                None
            }
        }
    }
}
