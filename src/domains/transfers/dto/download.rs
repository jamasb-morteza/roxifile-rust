#[laravel::query]
pub struct VersionPin {
    pub(in crate::domains::transfers) version: Option<i32>,
    pub(in crate::domains::transfers) object: Option<String>,
}

use crate::domains::storage::services::s3::{self as s3_svc, S3ClientConfig};
use crate::domains::transfers::{durable::spool::VerifiedSource, qos};
use std::sync::Arc;

const S3_STREAM_CHUNK: u64 = 512 * 1024;

pub(in crate::domains::transfers) struct S3DownloadSource {
    pub(in crate::domains::transfers) cfg: S3ClientConfig,
    pub(in crate::domains::transfers) object_key: String,
    pub(in crate::domains::transfers) size: u64,
    pub(in crate::domains::transfers) _permit: Arc<qos::ReadPermit>,
}

pub(in crate::domains::transfers) enum DownloadStream {
    Spool(VerifiedSource),
    S3(S3DownloadSource),
}

impl DownloadStream {
    pub(in crate::domains::transfers) fn size(&self) -> u64 {
        match self {
            Self::Spool(source) => source.size,
            Self::S3(source) => source.size,
        }
    }

    pub(in crate::domains::transfers) async fn read_next(&self, cursor: u64, end: u64) -> laravel::Result<Vec<u8>> {
        match self {
            Self::Spool(source) => source.read_next(cursor, end).await,
            Self::S3(source) => {
                let stop = end.min(source.size);
                let len = stop
                    .checked_sub(cursor)
                    .filter(|n| *n > 0)
                    .ok_or_else(|| laravel::abort_with(416, "Invalid S3 download cursor."))?;
                let slice_len = len.min(S3_STREAM_CHUNK);
                s3_svc::get_object_range(&source.cfg, &source.object_key, cursor, cursor + slice_len - 1).await
            }
        }
    }
}

pub(in crate::domains::transfers) struct OpenDownload {
    pub(in crate::domains::transfers) name: String,
    pub(in crate::domains::transfers) source: DownloadStream,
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
