#[laravel::query]
pub struct VersionPin {
    pub(in crate::domains::transfers) version: Option<i32>,
    pub(in crate::domains::transfers) object: Option<String>,
}

use crate::domains::transfers::durable::spool::VerifiedSource;

pub(in crate::domains::transfers) struct OpenDownload {
    pub(in crate::domains::transfers) name: String,
    pub(in crate::domains::transfers) source: VerifiedSource,
    pub(in crate::domains::transfers) mime: &'static str,
}

pub(in crate::domains::transfers) struct ReadRequest<'a> {
    pub(in crate::domains::transfers) range: Option<&'a str>,
    pub(in crate::domains::transfers) if_range: bool,
}

pub(in crate::domains::transfers) fn file_id(id: &str) -> laravel::Result<i64> {
    id.parse::<i64>()
        .ok()
        .filter(|n| *n > 0 && n.to_string() == id)
        .ok_or_else(|| laravel::abort(404))
}
