use crate::domains::telegram::{
    actions::drives,
    dto::drives::{CreateTelegramDriveDto, UpdateTelegramDriveDto},
};
use crate::models::User;
use laravel::prelude::*;
use laravel::validation::Sometimes;

fn parse_id(raw: &str) -> laravel::Result<i64> {
    raw.parse::<i64>()
        .ok()
        .filter(|id| *id > 0)
        .ok_or_else(|| laravel::abort_with(422, "Invalid identifier."))
}

fn json_response(value: impl serde::Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

fn parse_opt_i64(val: Option<serde_json::Value>) -> laravel::Result<Option<i64>> {
    let Some(val) = val else {
        return Ok(None);
    };
    match val {
        serde_json::Value::Null => Ok(None),
        serde_json::Value::Number(num) => num
            .as_i64()
            .map(Some)
            .ok_or_else(|| laravel::abort_with(422, "Expected 64-bit signed integer.")),
        serde_json::Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                Ok(None)
            } else {
                trimmed
                    .parse::<i64>()
                    .map(Some)
                    .map_err(|_| laravel::abort_with(422, "Expected 64-bit signed integer."))
            }
        }
        _ => Err(laravel::abort_with(422, "Expected integer or decimal string.")),
    }
}

fn parse_patch_i64(val: Sometimes<Option<serde_json::Value>>) -> laravel::Result<Option<Option<i64>>> {
    match val {
        Sometimes::Missing => Ok(None),
        Sometimes::Present(inner) => parse_opt_i64(inner).map(Some),
    }
}

fn default_dest_kind() -> String {
    "saved_messages".to_owned()
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateDriveInput {
    #[validate(max_length(4096))]
    recipient_token: Option<String>,
    #[serde(default)]
    recipient_confirmed: bool,
    #[serde(default)]
    #[validate(max_length(120))]
    label: String,
    #[serde(default = "default_dest_kind")]
    #[validate(one_of(["saved_messages", "channel", "group", "private_chat", "bot_chat"]))]
    destination_kind: String,
    #[serde(default)]
    destination_chat_id: Option<serde_json::Value>,
    #[validate(max_length(200))]
    destination_title: Option<String>,
    #[serde(default)]
    quota_bytes: Option<serde_json::Value>,
    #[serde(default)]
    max_upload_bytes: Option<serde_json::Value>,
    #[serde(default)]
    is_default: bool,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateDriveInput {
    #[validate(max_length(120))]
    label: Option<String>,
    quota_bytes: Sometimes<Option<serde_json::Value>>,
    max_upload_bytes: Sometimes<Option<serde_json::Value>>,
    is_default: Option<bool>,
}

pub async fn index(actor: Authenticated<User>) -> laravel::Result<Response> {
    let items = drives::list_drives(&actor).await?;
    json_response(items, StatusCode::OK)
}

pub async fn store(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<CreateDriveInput>,
) -> laravel::Result<Response> {
    let created = drives::create_drive(
        &actor,
        parse_id(&id)?,
        CreateTelegramDriveDto {
            recipient_token: form.recipient_token,
            recipient_confirmed: form.recipient_confirmed,
            label: form.label,
            destination_kind: form.destination_kind,
            destination_chat_id: parse_opt_i64(form.destination_chat_id)?,
            destination_title: form.destination_title,
            quota_bytes: parse_opt_i64(form.quota_bytes)?,
            max_upload_bytes: parse_opt_i64(form.max_upload_bytes)?,
            is_default: form.is_default,
        },
    )
    .await?;
    json_response(created, StatusCode::CREATED)
}

pub async fn update(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<UpdateDriveInput>,
) -> laravel::Result<Response> {
    let updated = drives::update_drive(
        &actor,
        parse_id(&id)?,
        UpdateTelegramDriveDto {
            label: form.label,
            quota_bytes: parse_patch_i64(form.quota_bytes)?,
            max_upload_bytes: parse_patch_i64(form.max_upload_bytes)?,
            is_default: form.is_default,
        },
    )
    .await?;
    json_response(updated, StatusCode::OK)
}

pub async fn destroy(actor: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    drives::delete_drive(&actor, parse_id(&id)?).await?;
    json_response(serde_json::json!({ "deleted": true }), StatusCode::OK)
}
