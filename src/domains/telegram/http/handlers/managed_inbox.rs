use crate::{
    domains::telegram::{actions::managed_inbox, dto::managed_inbox::InboxDriveRulesPatch},
    models::User,
};
use laravel::prelude::*;

fn response(value: impl serde::Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateDriveInboxInput {
    inbox_enabled: bool,
    #[validate(max_length(24))]
    inbox_directory_id: Option<String>,
    inbox_import_documents: Option<bool>,
    inbox_import_audio: Option<bool>,
    inbox_import_video: Option<bool>,
    inbox_import_photos: Option<bool>,
    inbox_project_music: Option<bool>,
    inbox_project_gallery: Option<bool>,
    #[validate(one_of(["skip", "keep_both"]))]
    inbox_duplicate_policy: Option<String>,
}

pub async fn index(actor: Authenticated<User>) -> laravel::Result<Response> {
    response(managed_inbox::overview(&actor).await?, StatusCode::OK)
}

pub async fn update_drive(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<UpdateDriveInboxInput>,
) -> laravel::Result<Response> {
    let drive_id = parse_positive_id(&id, "Invalid Telegram drive identifier.")?;
    let directory_id = match form.inbox_directory_id.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => Some(parse_positive_id(raw, "Invalid target folder identifier.")?),
    };
    let patch = InboxDriveRulesPatch {
        inbox_enabled: form.inbox_enabled,
        inbox_directory_id: directory_id,
        inbox_import_documents: form.inbox_import_documents,
        inbox_import_audio: form.inbox_import_audio,
        inbox_import_video: form.inbox_import_video,
        inbox_import_photos: form.inbox_import_photos,
        inbox_project_music: form.inbox_project_music,
        inbox_project_gallery: form.inbox_project_gallery,
        inbox_duplicate_policy: form.inbox_duplicate_policy,
    };
    response(
        managed_inbox::update_drive_inbox(&actor, drive_id, patch).await?,
        StatusCode::OK,
    )
}

pub async fn retry_receipt(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let receipt_id = parse_positive_id(&id, "Invalid inbox receipt identifier.")?;
    response(managed_inbox::retry_receipt(&actor, receipt_id).await?, StatusCode::OK)
}

fn parse_positive_id(raw: &str, message: &'static str) -> laravel::Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, message))
}
