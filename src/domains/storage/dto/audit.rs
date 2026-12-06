#[derive(Debug, PartialEq, Eq)]
pub struct AuditEntry {
    pub transfer_id: i64,
    pub transfer_state: String,
    pub object_present: bool,
    pub referenced: bool,
    pub deletion_state: Option<String>,
    pub connection_available: bool,
    pub spool_reserved_bytes: i64,
    pub cache_reserved_bytes: i64,
    pub findings: Vec<&'static str>,
}

#[derive(Debug)]
pub struct AuditPage {
    pub entries: Vec<AuditEntry>,
    pub next_after: Option<i64>,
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
