#[derive(Debug)]
pub(crate) struct RepairStatus {
    pub generation: i32,
    pub target: String,
    pub state: String,
    pub damaged_bytes: i64,
    pub reserved_bytes: i64,
    pub started: String,
    pub completed: Option<String>,
}
