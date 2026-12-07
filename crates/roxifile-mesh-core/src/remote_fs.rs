use serde::{Deserialize, Serialize};
use tokio::fs;

use crate::confined_fs::{ConfinedFileEntry, RootRegistry};
use crate::{MeshError, MeshResult};

/// Authoritative per-root access grants synchronized from the Control Plane manifest.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct RootGrants {
    pub allow_read: bool,
    pub allow_write: bool,
    pub allow_delete: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum RemoteFsRequest {
    ListDir {
        root_id: i64,
        rel_path: Option<String>,
    },
    Stat {
        root_id: i64,
        rel_path: String,
    },
    ReadRange {
        root_id: i64,
        rel_path: String,
        offset: u64,
        len: usize,
    },
    DeleteFile {
        root_id: i64,
        rel_path: String,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RemoteFsResponse {
    Entries { entries: Vec<ConfinedFileEntry> },
    Stat { entry: ConfinedFileEntry },
    Chunk { offset: u64, bytes: Vec<u8> },
    Deleted { rel_path: String },
}

/// Executes a remote storage provider RPC inside a confined shared root after checking
/// authoritative `RootGrants`. Refuses reads, writes, or deletes outside permitted grants.
pub async fn execute_remote_fs_request(
    registry: &RootRegistry,
    grants: RootGrants,
    req: RemoteFsRequest,
) -> MeshResult<RemoteFsResponse> {
    match req {
        RemoteFsRequest::ListDir { root_id, rel_path } => {
            if !grants.allow_read {
                return Err(MeshError::Protocol("read access denied for shared root".to_owned()));
            }
            let root = registry.get(root_id).await?;
            let entries = root.list_dir(rel_path.as_deref()).await?;
            Ok(RemoteFsResponse::Entries { entries })
        }
        RemoteFsRequest::Stat { root_id, rel_path } => {
            if !grants.allow_read {
                return Err(MeshError::Protocol("read access denied for shared root".to_owned()));
            }
            let root = registry.get(root_id).await?;
            let entry = root.stat(&rel_path).await?;
            Ok(RemoteFsResponse::Stat { entry })
        }
        RemoteFsRequest::ReadRange {
            root_id,
            rel_path,
            offset,
            len,
        } => {
            if !grants.allow_read {
                return Err(MeshError::Protocol("read access denied for shared root".to_owned()));
            }
            let root = registry.get(root_id).await?;
            let bytes = root.read_range(&rel_path, offset, len).await?;
            Ok(RemoteFsResponse::Chunk { offset, bytes })
        }
        RemoteFsRequest::DeleteFile { root_id, rel_path } => {
            if !grants.allow_delete {
                return Err(MeshError::Protocol("delete access denied for shared root".to_owned()));
            }
            let root = registry.get(root_id).await?;
            let target = root.resolve_existing(&rel_path).await?;
            let meta = fs::metadata(&target).await?;
            if meta.is_dir() {
                return Err(MeshError::PathViolation(
                    "remote delete only removes individual files inside shared roots".to_owned(),
                ));
            }
            fs::remove_file(&target).await?;
            Ok(RemoteFsResponse::Deleted { rel_path })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::confined_fs::ConfinedRoot;

    #[tokio::test]
    async fn remote_fs_rpc_enforces_grants_and_confined_operations() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("docs")).unwrap();
        std::fs::write(dir.path().join("docs/note.txt"), b"0123456789abcdef").unwrap();

        let registry = RootRegistry::new();
        registry.register(ConfinedRoot::open(3, dir.path()).unwrap()).await;

        let ro_grants = RootGrants {
            allow_read: true,
            allow_write: false,
            allow_delete: false,
        };

        // List & Stat & Ranged Read succeed under read grant.
        let listed = execute_remote_fs_request(
            &registry,
            ro_grants,
            RemoteFsRequest::ListDir {
                root_id: 3,
                rel_path: Some("docs".to_owned()),
            },
        )
        .await
        .unwrap();
        match listed {
            RemoteFsResponse::Entries { entries } => {
                assert_eq!(entries.len(), 1);
                assert_eq!(entries[0].name, "note.txt");
            }
            _ => panic!("expected Entries response"),
        }

        let ranged = execute_remote_fs_request(
            &registry,
            ro_grants,
            RemoteFsRequest::ReadRange {
                root_id: 3,
                rel_path: "docs/note.txt".to_owned(),
                offset: 4,
                len: 6,
            },
        )
        .await
        .unwrap();
        match ranged {
            RemoteFsResponse::Chunk { offset, bytes } => {
                assert_eq!(offset, 4);
                assert_eq!(bytes, b"456789");
            }
            _ => panic!("expected Chunk response"),
        }

        // Delete fails closed without `allow_delete`.
        assert!(
            execute_remote_fs_request(
                &registry,
                ro_grants,
                RemoteFsRequest::DeleteFile {
                    root_id: 3,
                    rel_path: "docs/note.txt".to_owned(),
                },
            )
            .await
            .is_err()
        );

        // Delete succeeds when `allow_delete = true`.
        let rw_grants = RootGrants {
            allow_read: true,
            allow_write: true,
            allow_delete: true,
        };
        execute_remote_fs_request(
            &registry,
            rw_grants,
            RemoteFsRequest::DeleteFile {
                root_id: 3,
                rel_path: "docs/note.txt".to_owned(),
            },
        )
        .await
        .unwrap();
        assert!(!dir.path().join("docs/note.txt").exists());
    }
}
