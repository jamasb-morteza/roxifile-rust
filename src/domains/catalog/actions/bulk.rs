//! Atomic owner-scoped catalog mutations. No provider or spool side effects.
use super::*;
use crate::models::{Directory, File};
use laravel::model::create;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

const MAX_SELECTION: usize = 100;
const MAX_COPY_ENTRIES: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ItemKind {
    File,
    Directory,
}
impl ItemKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Directory => "directory",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct BulkItem {
    pub kind: ItemKind,
    pub id: i64,
}
#[derive(Clone, Copy)]
pub enum BulkAction {
    Move(Option<i64>),
    Copy(Option<i64>),
    Trash,
    Restore,
}
#[derive(Debug)]
pub struct BulkResult {
    pub source: BulkItem,
    pub id: i64,
}

fn conflict(message: &str) -> laravel::Error {
    laravel::abort_with(409, message)
}
fn invalid(message: &str) -> laravel::Error {
    laravel::abort_with(422, message)
}

// Reject overlapping roots before mutating anything. A selection of a folder
// and its descendant is ambiguous for copy/trash/restore, regardless of order.
async fn check_ancestors(owner: i64, parent: Option<i64>, selected: &BTreeSet<i64>) -> laravel::Result<()> {
    let Some(id) = parent else { return Ok(()) };
    if selected.is_empty() {
        return Ok(());
    }
    // The caller already checked visibility and bounded acyclic ancestry.
    let rows = db::query!(
        "WITH RECURSIVE a AS (
        SELECT id,parent_id,1 AS depth FROM directories WHERE id={id} AND user_id={owner}
        UNION ALL SELECT d.id,d.parent_id,a.depth+1 FROM directories d JOIN a ON d.id=a.parent_id
        WHERE d.user_id={owner} AND a.depth<64
    ) SELECT id FROM a"
    )
    .select()
    .await?;
    for row in rows {
        if selected.contains(&row.try_get::<i64>("id")?) {
            return Err(conflict("Overlapping directory selection."));
        }
    }
    Ok(())
}

pub async fn bulk_edit(user: &User, items: &[BulkItem], action: BulkAction) -> laravel::Result<Vec<BulkResult>> {
    if items.is_empty() || items.len() > MAX_SELECTION || items.iter().any(|i| i.id <= 0) {
        return Err(invalid("Select between 1 and 100 valid entries."));
    }
    let unique = items.iter().copied().collect::<BTreeSet<_>>();
    if unique.len() != items.len() {
        return Err(invalid("Duplicate catalog entry."));
    }
    let selected = items
        .iter()
        .filter(|i| i.kind == ItemKind::Directory)
        .map(|i| i.id)
        .collect::<BTreeSet<_>>();
    let owner = owner(user)?;
    let results = db::transaction(async |_| {
        lock_owner(owner).await?;
        // Authorize every root in the pre-mutation tree. The existing policy,
        // visibility and name/depth checks also apply during execution.
        for item in items {
            let parent = match item.kind {
                ItemKind::Directory => folder(user, item.id).await?.parent_id,
                ItemKind::File => file(user, item.id).await?.directory_id,
            };
            require_visible(owner, parent).await?;
            check_ancestors(owner, parent, &selected).await?;
        }
        if let BulkAction::Move(parent) | BulkAction::Copy(parent) = action {
            require_visible(owner, parent).await?;
            check_ancestors(owner, parent, &selected).await?;
        }
        let mut budget = MAX_COPY_ENTRIES;
        let mut results = Vec::with_capacity(items.len());
        for item in items {
            let id = match action {
                BulkAction::Copy(parent) => match item.kind {
                    ItemKind::File => {
                        spend(&mut budget)?;
                        copy_file_locked(user, item.id, parent, None).await?
                    }
                    ItemKind::Directory => copy_tree(user, item.id, parent, &mut budget).await?,
                },
                _ => {
                    let edit = match action {
                        BulkAction::Move(parent) => Edit::Move(parent),
                        BulkAction::Trash => Edit::Trash,
                        BulkAction::Restore => Edit::Restore,
                        _ => unreachable!(),
                    };
                    match item.kind {
                        ItemKind::Directory => edit_directory_locked(user, item.id, edit).await?,
                        ItemKind::File => edit_file_locked(user, item.id, edit).await?,
                    }
                    item.id
                }
            };
            results.push(BulkResult { source: *item, id });
        }
        Ok(results)
    })
    .await?;
    crate::observability::cache::bump_catalog_epoch(owner).await;
    Ok(results)
}

fn spend(budget: &mut usize) -> laravel::Result<()> {
    *budget = budget
        .checked_sub(1)
        .ok_or_else(|| conflict("Copy exceeds 256 catalog entries."))?;
    Ok(())
}

/// Breadth-first active subtree discovery with bounded rows per query and
/// a shared budget across all roots. Separately trashed branches are excluded.
async fn copy_tree(user: &User, root: i64, destination: Option<i64>, budget: &mut usize) -> laravel::Result<i64> {
    let owner = owner(user)?;
    require_visible(owner, Some(root)).await?;
    let source = folder(user, root).await?;
    // Check depth against the new parent as each new directory is inserted.
    // Copying into any selected subtree is already rejected by bulk_edit.
    spend(budget)?;
    let mut queue = VecDeque::from([(source, 1usize)]);
    let mut seen = BTreeSet::from([root]);
    let mut directories = Vec::new();
    let mut files = Vec::new();
    while let Some((dir, depth)) = queue.pop_front() {
        let id = dir.id;
        let limit = u64::try_from(*budget + 1).map_err(|_| conflict("Invalid directory subtree."))?;
        let children = Directory::query()
            .filter(Directory::user_id.eq(user.id))
            .filter(Directory::parent_id.eq(id))
            .filter(Directory::deleted_at.is_null())
            .order_by(Directory::id.asc())
            .limit(limit)
            .pluck(Directory::id)
            .await?;
        for child in children {
            spend(budget)?;
            if depth >= 64 || !seen.insert(child) {
                return Err(conflict("Invalid directory subtree."));
            }
            queue.push_back((folder(user, child).await?, depth + 1));
        }
        let limit = u64::try_from(*budget + 1).map_err(|_| conflict("Invalid directory subtree."))?;
        let entries = File::query()
            .filter(File::user_id.eq(user.id))
            .filter(File::directory_id.eq(id))
            .filter(File::deleted_at.is_null())
            .order_by(File::id.asc())
            .limit(limit)
            .pluck(File::id)
            .await?;
        for entry in entries {
            spend(budget)?;
            files.push((id, entry));
        }
        directories.push(dir);
    }
    let mut copies = BTreeMap::new();
    for dir in directories {
        let parent = if dir.id == root {
            destination
        } else {
            Some(
                *copies
                    .get(&dir.parent_id.ok_or_else(|| conflict("Invalid directory subtree."))?)
                    .ok_or_else(|| conflict("Invalid directory subtree."))?,
            )
        };
        placement(owner, parent, None).await?;
        validate_name(&dir.name)?;
        unique_name(owner, parent, &dir.name, 0).await?;
        let created = create!(Directory {
            user,
            parent_id: parent,
            name: dir.name.clone(),
        })
        .await?;
        copies.insert(dir.id, created.id);
    }
    for (parent, id) in files {
        let target = *copies
            .get(&parent)
            .ok_or_else(|| conflict("Invalid directory subtree."))?;
        copy_file_locked(user, id, Some(target), None).await?;
    }
    copies
        .get(&root)
        .copied()
        .ok_or_else(|| conflict("Invalid directory subtree."))
}
