use crate::support::catalog::reconciliation;
use laravel::console::{Console, command};

/// Inspect one owner's durable catalog evidence without changing any data.
#[command("catalog:audit-storage")]
async fn audit_storage(user_id: i64, #[arg(long)] after: Option<i64>, console: &mut Console) -> laravel::Result<()> {
    let page = reconciliation::audit(user_id, after.unwrap_or(0)).await?;
    for entry in &page.entries {
        console.line(format!("transfer={} state={} object={} referenced={} deletion={} connection_authorized={} spool_reserved_bytes={} cache_reserved_bytes={} findings={}",
            entry.transfer_id, entry.transfer_state, entry.object_present, entry.referenced,
            entry.deletion_state.as_deref().unwrap_or("none"), entry.connection_available,
            entry.spool_reserved_bytes, entry.cache_reserved_bytes,
            if entry.findings.is_empty() { "none".into() } else { entry.findings.join(",") }));
    }
    console.line(format!(
        "Inspected {} transfers; local database evidence only, not a remote existence check.",
        page.entries.len()
    ));
    if let Some(after) = page.next_after {
        console.line(format!("Next page: catalog:audit-storage {user_id} --after {after}"));
    }
    Ok(())
}

/// Persist one explicitly requested catalog evidence inspection.
#[command("catalog:record-audit")]
async fn record_audit(user_id: i64, transfer_id: i64, console: &mut Console) -> laravel::Result<()> {
    let entry = crate::support::catalog::audit_history::record_catalog(user_id, transfer_id).await?;
    console.line(format!("Recorded catalog observation: {:?}", entry.findings));
    Ok(())
}

/// Read a bounded page of recorded audit runs.
#[command("catalog:audit-history")]
async fn audit_history(
    user_id: i64,
    transfer_id: i64,
    #[arg(long)] before: Option<i64>,
    console: &mut Console,
) -> laravel::Result<()> {
    let rows = crate::support::catalog::audit_history::history(user_id, transfer_id, before).await?;
    for row in &rows {
        console.line(format!("{row:?}"));
    }
    if rows.len() == 50 {
        console.line(format!("Next page: --before {}", rows.last().unwrap().id));
    }
    Ok(())
}

/// Inspect deduplicated review incidents.
#[command("catalog:audit-incidents")]
async fn audit_incidents(
    user_id: i64,
    transfer_id: i64,
    #[arg(long)] after: Option<i64>,
    console: &mut Console,
) -> laravel::Result<()> {
    let rows = crate::support::catalog::audit_history::incidents(user_id, transfer_id, after.unwrap_or(0)).await?;
    for row in &rows {
        console.line(format!("{row:?}"));
    }
    if rows.len() == 50 {
        console.line(format!("Next page: --after {}", rows.last().unwrap().id));
    }
    Ok(())
}

/// Acknowledge a specific observation; does not resolve or repair the incident.
#[command("catalog:acknowledge-audit")]
async fn acknowledge_audit(
    user_id: i64,
    transfer_id: i64,
    incident_id: i64,
    last_run_id: i64,
    console: &mut Console,
) -> laravel::Result<()> {
    crate::support::catalog::audit_history::acknowledge(user_id, transfer_id, incident_id, last_run_id).await?;
    console.line("Acknowledged for manual review; no storage change performed.");
    Ok(())
}

/// Queue one same-owner logical file copy with a caller-supplied stable UUID.
#[command("catalog:copy-workflow")]
async fn copy_workflow(
    user_id: u64,
    source_file_id: i64,
    request_id: String,
    #[arg(long)] directory: Option<i64>,
    #[arg(long)] name: Option<String>,
    #[arg(long)] confirm: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    use crate::{support::catalog, workflows::CopyCatalogFile};
    if !confirm || user_id == 0 {
        return Err(laravel::abort_with(
            422,
            "Explicit copy confirmation and owner required.",
        ));
    }
    catalog::copy_workflow::validate_request(&request_id, source_file_id, directory, name.as_deref())?;
    crate::models::User::find_or_fail(user_id).await?;
    let run = CopyCatalogFile {
        user_id,
        request_id,
        source_file_id,
        target_directory_id: directory,
        target_name: name,
    }
    .start()
    .await?;
    console.success(format!("Catalog copy workflow submitted: {run}"));
    Ok(())
}

/// Switch one file to a separately verified same-owner Telegram destination.
/// Old storage remains referenced by immutable version history.
#[command("catalog:storage-cutover")]
async fn storage_cutover(
    user_id: u64,
    file_id: i64,
    source_version: i32,
    destination_file_id: i64,
    destination_version: i32,
    request_id: String,
    #[arg(long)] confirm: bool,
    console: &mut Console,
) -> laravel::Result<()> {
    if !confirm
        || user_id == 0
        || file_id == destination_file_id
        || !(1..=99).contains(&source_version)
        || !(1..=100).contains(&destination_version)
    {
        return Err(laravel::abort_with(
            422,
            "Explicit confirmation and valid cutover versions required.",
        ));
    }
    crate::support::catalog::copy_workflow::validate_request(&request_id, file_id, Some(destination_file_id), None)?;
    crate::models::User::find_or_fail(user_id).await?;
    let run = crate::workflows::VerifiedStorageCutover {
        user_id,
        request_id,
        file_id,
        source_version,
        destination_file_id,
        destination_version,
    }
    .start()
    .await?;
    console.success(format!("Verified storage cutover workflow submitted: {run}"));
    Ok(())
}
