use super::super::super::{actions::local_volume as actions, dto::local_volume::StoreLocalVolumeObjectInput};
use crate::config::{LocalVolumeStorage, SpoolStorage};
use crate::models::User;
use laravel::config::Section;
use laravel::prelude::*;
use serde::Serialize;

fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

fn parse_id(raw: &str) -> laravel::Result<i64> {
    let id = raw
        .parse::<i64>()
        .map_err(|_| laravel::abort_with(422, "Invalid identifier."))?;
    if id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    Ok(id)
}

fn parse_file_id_value(val: &serde_json::Value) -> laravel::Result<i64> {
    match val {
        serde_json::Value::Number(num) => num
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(|| laravel::abort_with(422, "Invalid file identifier.")),
        serde_json::Value::String(s) => parse_id(s.trim()),
        _ => Err(laravel::abort_with(422, "Invalid file identifier.")),
    }
}

fn safe_download_filename(object_key: &str) -> String {
    let name = object_key.rsplit('/').next().unwrap_or("download");
    let cleaned: String = name
        .chars()
        .filter(|c| !c.is_control() && *c != '"' && *c != '\\')
        .take(180)
        .collect();
    if cleaned.is_empty() {
        "download".to_owned()
    } else {
        cleaned
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreLocalVolumeObjectPayload {
    file_id: serde_json::Value,
    #[validate(max_length(512))]
    object_key: Option<String>,
}

pub async fn index(user: Authenticated<User>, config: Section<LocalVolumeStorage>) -> laravel::Result<Response> {
    let overview = actions::overview(&user, &config).await?;
    json_response(overview, StatusCode::OK)
}

pub async fn store(
    user: Authenticated<User>,
    config: Section<LocalVolumeStorage>,
    spool: Section<SpoolStorage>,
    Valid(input): Valid<StoreLocalVolumeObjectPayload>,
) -> laravel::Result<Response> {
    let file_id = parse_file_id_value(&input.file_id)?;
    let object = actions::store_from_catalog_file(
        &user,
        &config,
        &spool,
        StoreLocalVolumeObjectInput {
            file_id,
            object_key: input.object_key,
        },
    )
    .await?;
    json_response(object, StatusCode::CREATED)
}

pub async fn show(
    user: Authenticated<User>,
    Params(id): Params<String>,
    config: Section<LocalVolumeStorage>,
    req: Request,
) -> laravel::Result<Response> {
    let object_id = parse_id(&id)?;
    let range_header = req.header("range");
    let dl = actions::read_object_download(&user, &config, object_id, range_header).await?;
    let status = if dl.is_partial {
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    let filename = safe_download_filename(&dl.object_key);
    let mut res = Response::new(dl.bytes)
        .with_status(status)
        .with_header("Content-Type", dl.mime_type)
        .with_header("Accept-Ranges", "bytes")
        .with_header("ETag", format!("\"{}\"", dl.sha256_hex))
        .with_header("Content-Disposition", format!("attachment; filename=\"{filename}\""))
        .with_header("X-Content-Type-Options", "nosniff")
        .with_header("Cache-Control", "private, no-store");
    if dl.is_partial {
        let end_inclusive = dl.end.saturating_sub(1);
        res = res.with_header(
            "Content-Range",
            format!("bytes {}-{}/{}", dl.start, end_inclusive, dl.total_size),
        );
    }
    Ok(res)
}

pub async fn destroy(
    user: Authenticated<User>,
    Params(id): Params<String>,
    config: Section<LocalVolumeStorage>,
) -> laravel::Result<Response> {
    let object_id = parse_id(&id)?;
    actions::delete_object(&user, &config, object_id).await?;
    Ok(Response::new(String::new())
        .with_status(StatusCode::NO_CONTENT)
        .with_header("Cache-Control", "private, no-store"))
}
