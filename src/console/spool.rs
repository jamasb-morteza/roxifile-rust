use crate::{config::SpoolStorage, support::transfers::durable::UploadId};
use laravel::{
    config::Section,
    console::{Console, command},
};

/// Request retirement of a verified retained source. Scheduler performs cleanup.
#[command("spool:retire")]
async fn retire(
    user_id: i64,
    transfer_id: i64,
    config: Section<SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    config
        .open()?
        .request_verified_retirement(user_id, UploadId::from_db(transfer_id)?)
        .await?;
    console.success("Verified source retirement requested; cleanup is deferred until safe.");
    Ok(())
}

/// Read-only orphan inventory. Never deletes unknown files.
#[command("spool:audit-orphans")]
async fn audit(
    #[arg(long)] after: Option<String>,
    config: Section<SpoolStorage>,
    console: &mut Console,
) -> laravel::Result<()> {
    let report = config.open()?.audit_orphans(after).await?;
    for candidate in report.candidates {
        console.line(format!("Review candidate: {candidate}"));
    }
    console.line(format!("Unrecognized directory entries: {}", report.unrecognized));
    if let Some(after) = report.next_after {
        console.line(format!("Next page: spool:audit-orphans --after {after}"));
    }
    Ok(())
}
