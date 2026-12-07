use super::super::actions::legacy_import::import_legacy;
use super::super::dto::legacy_import::LegacyUser;
use crate::domains::catalog::dto::legacy_import::LegacyDirectory;
use laravel::console::{Console, command};
use serde::Deserialize;

#[derive(Deserialize)]
struct LegacyExport {
    users: Vec<LegacyUser>,
    #[serde(default)]
    directories: Vec<LegacyDirectory>,
}

/// Import accounts and folders from a read-only export of the legacy database.
/// Dry-run by default (rolled back); pass `--apply` to commit. See docs/LEGACY-IMPORT.md.
#[command("legacy:import")]
async fn legacy_import(path: String, #[arg(long)] apply: bool, console: &mut Console) -> laravel::Result<()> {
    let metadata = tokio::fs::metadata(&path).await?;
    if metadata.len() > 64 * 1024 * 1024 {
        return Err(laravel::abort_with(422, "Export file exceeds 64 MiB."));
    }
    let export: LegacyExport = serde_json::from_slice(&tokio::fs::read(&path).await?)
        .map_err(|_| laravel::abort_with(422, "Export file is not valid legacy JSON."))?;
    let (users, directories) = import_legacy(&export.users, &export.directories, apply).await?;
    let mode = if apply { "APPLIED" } else { "DRY RUN (rolled back)" };
    console.line(format!(
        "{mode}: users imported={} existing={} conflicts={} invalid={}",
        users.imported,
        users.skipped_existing,
        users.conflicts.len(),
        users.invalid.len()
    ));
    console.line(format!(
        "{mode}: directories imported={} existing={} conflicts={} invalid={}",
        directories.imported,
        directories.skipped_existing,
        directories.conflicts.len(),
        directories.invalid.len()
    ));
    for line in users
        .conflicts
        .iter()
        .chain(&users.invalid)
        .chain(&directories.conflicts)
        .chain(&directories.invalid)
    {
        console.line(line.clone());
    }
    console.line("Files, tags and sessions are not imported; see docs/LEGACY-IMPORT.md.");
    Ok(())
}
