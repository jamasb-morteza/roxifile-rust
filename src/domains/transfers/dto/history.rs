use serde::Serialize;

#[laravel::query]
pub struct HistoryCursor {
    pub(in crate::domains::transfers) before: Option<String>,
}

#[derive(Serialize)]
pub(in crate::domains::transfers) struct HistoryEntry {
    pub(in crate::domains::transfers) transfer_id: String,
    pub(in crate::domains::transfers) name: String,
    pub(in crate::domains::transfers) size_bytes: String,
    pub(in crate::domains::transfers) completed_at_unix: String,
}

#[derive(Serialize)]
pub(in crate::domains::transfers) struct HistoryPage {
    pub(in crate::domains::transfers) data: Vec<HistoryEntry>,
    pub(in crate::domains::transfers) next_cursor: Option<String>,
}

fn positive(value: &str) -> laravel::Result<i64> {
    value
        .parse::<i64>()
        .ok()
        .filter(|id| *id > 0 && id.to_string() == value)
        .ok_or_else(|| laravel::abort_with(400, "Invalid transfer history cursor."))
}

pub(in crate::domains::transfers) fn cursor_values(value: Option<&str>) -> laravel::Result<(i64, i64)> {
    let Some(value) = value else {
        return Ok((i64::MAX, i64::MAX));
    };
    let (completed_at, id) = value
        .split_once(':')
        .ok_or_else(|| laravel::abort_with(400, "Invalid transfer history cursor."))?;
    Ok((positive(completed_at)?, positive(id)?))
}
