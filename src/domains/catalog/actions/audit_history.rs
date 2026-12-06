//! Optional durable audit receipts and deduplicated review cases. These records
//! are never used as authority for deletion, publication or quota release.
use super::reconciliation::{self, AuditEntry};
use crate::support::{
    telegram::remote_audit::Outcome,
    transfers::durable::spool::{Finding, LocalAudit, Spool},
};
use laravel::db;
use serde::Serialize;
use std::future::Future;

#[derive(Clone, Copy)]
enum Source {
    Catalog,
    Local,
    Remote,
}
impl Source {
    fn key(self) -> &'static str {
        match self {
            Self::Catalog => "catalog",
            Self::Local => "local",
            Self::Remote => "remote",
        }
    }
}
#[derive(Serialize)]
struct Check {
    kind: &'static str,
    verdict: &'static str,
    codes: Vec<&'static str>,
}
impl Check {
    fn pass(kind: &'static str) -> Self {
        Self {
            kind,
            verdict: "pass",
            codes: vec![],
        }
    }
    fn fail(kind: &'static str, code: &'static str) -> Self {
        Self {
            kind,
            verdict: "fail",
            codes: vec![code],
        }
    }
    fn unknown(kind: &'static str, code: &'static str) -> Self {
        Self {
            kind,
            verdict: "unknown",
            codes: vec![code],
        }
    }
}
fn catalog_checks(entry: &AuditEntry) -> Vec<Check> {
    vec![Check {
        kind: "catalog",
        verdict: if entry.findings.is_empty() { "pass" } else { "fail" },
        codes: entry.findings.clone(),
    }]
}
fn local_checks(report: &LocalAudit) -> Vec<Check> {
    let LocalAudit::Inspected { spool, cache } = report else {
        let code = match report {
            LocalAudit::Busy => "busy",
            LocalAudit::MissingLock => "missing_lock",
            LocalAudit::UnsafeLock => "unsafe_lock",
            LocalAudit::EvidenceChanged => "evidence_changed",
            _ => unreachable!(),
        };
        return vec![
            Check::unknown("spool_structure", code),
            Check::unknown("cache_structure", code),
        ];
    };
    let mut result = Vec::new();
    for (finding, structure, hash) in [
        (&spool.finding, "spool_structure", "spool_hash"),
        (&cache.finding, "cache_structure", "cache_hash"),
    ] {
        match finding {
            Finding::Missing => result.push(Check::fail(structure, "missing")),
            Finding::Short => result.push(Check::fail(structure, "short")),
            Finding::UncommittedTail => result.push(Check::fail(structure, "uncommitted_tail")),
            Finding::UnreservedFile => result.push(Check::fail(structure, "unreserved_file")),
            Finding::ExceedsReservation => result.push(Check::fail(structure, "exceeds_reservation")),
            Finding::UnsafeFile => result.push(Check::fail(structure, "unsafe_file")),
            Finding::ContentMismatch => {
                result.push(Check::pass(structure));
                result.push(Check::fail(hash, "content_mismatch"));
            }
            Finding::ContentMatches => {
                result.push(Check::pass(structure));
                result.push(Check::pass(hash));
            }
            Finding::LengthMatches => result.push(Check::pass(structure)),
            Finding::HashLimit => {
                result.push(Check::pass(structure));
                result.push(Check::unknown(hash, "hash_limit"));
            }
            Finding::NoVerifiedDigest => {
                result.push(Check::pass(structure));
                result.push(Check::unknown(hash, "no_verified_digest"));
            }
            Finding::NotExpected => result.push(Check::unknown(structure, "not_expected")),
            Finding::NotStarted => result.push(Check::unknown(structure, "not_started")),
            Finding::CleanupPending => result.push(Check::unknown(structure, "cleanup_pending")),
            Finding::IoUnavailable => result.push(Check::unknown(structure, "io_unavailable")),
        }
    }
    result
}
fn remote_checks(outcome: &Outcome) -> Vec<Check> {
    match outcome {
        Outcome::MetadataMatches => vec![Check::pass("remote_metadata")],
        Outcome::ContentMatches => vec![Check::pass("remote_metadata"), Check::pass("remote_hash")],
        Outcome::ExplicitlyAbsent => vec![Check::fail("remote_metadata", "explicitly_absent")],
        Outcome::MetadataMismatch => vec![Check::fail("remote_metadata", "metadata_mismatch")],
        Outcome::ContentMismatch => vec![Check::fail("remote_hash", "content_mismatch")],
        other => vec![Check::unknown(
            "remote_metadata",
            match other {
                Outcome::RateLimited(_) => "rate_limited",
                Outcome::TimedOut => "timed_out",
                Outcome::Unavailable => "unavailable",
                Outcome::AuthenticationRequired => "authentication_required",
                Outcome::InvalidSession => "invalid_session",
                Outcome::InvalidFileReference => "invalid_file_reference",
                Outcome::DcMigrationRequired => "dc_migration_required",
                Outcome::SizeLimit => "size_limit",
                Outcome::LocalEvidenceChanged => "evidence_changed",
                _ => unreachable!(),
            },
        )],
    }
}

async fn lock_transfer(user: i64, transfer: i64) -> laravel::Result<()> {
    if user <= 0 || transfer <= 0 {
        return Err(laravel::abort_with(422, "Invalid audit identity."));
    }
    db::query!("SELECT id FROM upload_transfers WHERE id={transfer} AND user_id={user} FOR UPDATE")
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    Ok(())
}
async fn begin(user: i64, transfer: i64, source: Source, full: bool) -> laravel::Result<i64> {
    let source = source.key();
    db::transaction(async |_|{
        lock_transfer(user,transfer).await?;
        // A newer explicit audit fences every older run of the same source.
        // Old running rows remain evidence of interruption, not success.
        db::query!("UPDATE storage_audit_runs SET state='interrupted',finished_at=clock_timestamp(),evidence='[]'::jsonb
            WHERE user_id={user} AND transfer_id={transfer} AND source={source} AND state='running'
            AND started_at<clock_timestamp()-interval '10 minutes'").update().await?;
        db::query!("INSERT INTO storage_audit_runs(user_id,transfer_id,source,full_hash) VALUES({user},{transfer},{source},{full}) RETURNING id")
            .insert_returning().await?.ok_or_else(||laravel::abort(409))?.try_get("id")
    }).await
}
async fn finish(user: i64, transfer: i64, source: Source, run: i64, checks: &[Check]) -> laravel::Result<()> {
    let source = source.key();
    let evidence = serde_json::to_string(checks)?;
    db::transaction(async |_|{
        lock_transfer(user,transfer).await?;
        let latest=db::query!("SELECT max(id) FROM storage_audit_runs WHERE user_id={user} AND transfer_id={transfer} AND source={source}").scalar::<Option<i64>>().await?.flatten();
        let current=latest==Some(run);
        let state=if current{"completed"}else{"superseded"};
        let changed=db::query!("UPDATE storage_audit_runs SET state={state},finished_at=clock_timestamp(),evidence=CAST({evidence} AS jsonb)
            WHERE id={run} AND user_id={user} AND transfer_id={transfer} AND source={source} AND state='running'").update().await?;
        if changed!=1 || !current{return Ok(());}
        for check in checks{
            let kind=check.kind;
            if check.verdict=="pass"{
                db::query!("UPDATE storage_audit_incidents SET state='resolved',resolved_run_id={run}
                    WHERE user_id={user} AND transfer_id={transfer} AND check_kind={kind} AND state<>'resolved'").update().await?;
            }else if check.verdict=="fail"{
                // Catalog evaluates the whole set of predicates. Other
                // checks are single observations and don't clear old issues.
                if kind=="catalog"{
                    let codes=serde_json::to_string(&check.codes)?;
                    db::query!("UPDATE storage_audit_incidents SET state='resolved',resolved_run_id={run}
                        WHERE user_id={user} AND transfer_id={transfer} AND check_kind='catalog' AND state<>'resolved'
                        AND NOT jsonb_exists(CAST({codes} AS jsonb),code)").update().await?;
                }
                for code in &check.codes{
                    let code=*code;
                    db::query!("INSERT INTO storage_audit_incidents(user_id,transfer_id,check_kind,code,state,occurrences,first_run_id,last_run_id)
                        VALUES({user},{transfer},{kind},{code},'open',1,{run},{run})
                        ON CONFLICT(user_id,transfer_id,check_kind,code) DO UPDATE SET
                        occurrences=storage_audit_incidents.occurrences+1,last_run_id=EXCLUDED.last_run_id,
                        state=CASE WHEN storage_audit_incidents.state='acknowledged' THEN 'acknowledged' ELSE 'open' END,
                        acknowledged_at=CASE WHEN storage_audit_incidents.state='acknowledged' THEN storage_audit_incidents.acknowledged_at END,
                        resolved_run_id=NULL").insert().await?;
                }
            }
        }
        Ok(())
    }).await
}
async fn capture<T>(
    user: i64,
    transfer: i64,
    source: Source,
    full: bool,
    observe: impl Future<Output = laravel::Result<T>>,
    project: impl FnOnce(&T) -> Vec<Check>,
) -> laravel::Result<T> {
    let run = begin(user, transfer, source, full).await?;
    let result = observe.await;
    let checks = match &result {
        Ok(value) => project(value),
        Err(_) => vec![Check::unknown(source.key(), "audit_failed")],
    };
    finish(user, transfer, source, run, &checks).await?;
    result
}
pub async fn record_catalog(user: i64, transfer: i64) -> laravel::Result<AuditEntry> {
    capture(
        user,
        transfer,
        Source::Catalog,
        false,
        reconciliation::audit_one(user, transfer),
        catalog_checks,
    )
    .await
}
pub async fn record_local(spool: &Spool, user: i64, transfer: i64, full: bool) -> laravel::Result<LocalAudit> {
    capture(
        user,
        transfer,
        Source::Local,
        full,
        spool.audit_local(user, transfer, full),
        local_checks,
    )
    .await
}
pub async fn record_remote(
    user: i64,
    transfer: i64,
    full: bool,
    observe: impl Future<Output = laravel::Result<Outcome>>,
) -> laravel::Result<Outcome> {
    capture(user, transfer, Source::Remote, full, observe, remote_checks).await
}

#[derive(Debug)]
pub struct HistoryRow {
    pub id: i64,
    pub source: String,
    pub state: String,
    pub full_hash: bool,
    pub started: String,
    pub finished: Option<String>,
    pub evidence: Option<String>,
}
#[derive(Debug)]
pub struct Incident {
    pub id: i64,
    pub check_kind: String,
    pub code: String,
    pub state: String,
    pub occurrences: i64,
    pub last_run_id: i64,
    pub resolved_run_id: Option<i64>,
}
pub async fn history(user: i64, transfer: i64, before: Option<i64>) -> laravel::Result<Vec<HistoryRow>> {
    if user <= 0 || transfer <= 0 || before.is_some_and(|v| v <= 0) {
        return Err(laravel::abort_with(422, "Invalid history cursor."));
    }
    let rows=db::query!("SELECT id,source,state,full_hash,started_at::text AS started,finished_at::text AS finished,evidence::text AS evidence
        FROM storage_audit_runs WHERE user_id={user} AND transfer_id={transfer}
        AND (CAST({before} AS bigint) IS NULL OR id<{before}) ORDER BY id DESC LIMIT 50").select().await?;
    rows.into_iter()
        .map(|row| {
            Ok(HistoryRow {
                id: row.try_get("id")?,
                source: row.try_get("source")?,
                state: row.try_get("state")?,
                full_hash: row.try_get("full_hash")?,
                started: row.try_get("started")?,
                finished: row.try_get("finished")?,
                evidence: row.try_get("evidence")?,
            })
        })
        .collect()
}
pub async fn incidents(user: i64, transfer: i64, after: i64) -> laravel::Result<Vec<Incident>> {
    if user <= 0 || transfer <= 0 || after < 0 {
        return Err(laravel::abort_with(422, "Invalid incident cursor."));
    }
    let rows = db::query!(
        "SELECT id,check_kind,code,state,occurrences,last_run_id,resolved_run_id FROM storage_audit_incidents
        WHERE user_id={user} AND transfer_id={transfer} AND id>{after} ORDER BY id LIMIT 50"
    )
    .select()
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(Incident {
                id: row.try_get("id")?,
                check_kind: row.try_get("check_kind")?,
                code: row.try_get("code")?,
                state: row.try_get("state")?,
                occurrences: row.try_get("occurrences")?,
                last_run_id: row.try_get("last_run_id")?,
                resolved_run_id: row.try_get("resolved_run_id")?,
            })
        })
        .collect()
}
pub async fn acknowledge(user: i64, transfer: i64, incident: i64, last_run: i64) -> laravel::Result<()> {
    db::transaction(async |_|{
        lock_transfer(user,transfer).await?;
        let changed=db::query!("UPDATE storage_audit_incidents SET state='acknowledged',acknowledged_at=clock_timestamp()
            WHERE id={incident} AND user_id={user} AND transfer_id={transfer} AND last_run_id={last_run} AND state='open'").update().await?;
        if changed!=1{return Err(laravel::abort_with(409,"Incident changed or unavailable."));}
        Ok(())
    }).await
}
