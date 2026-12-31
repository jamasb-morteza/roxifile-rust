use crate::domains::sharing::actions::links as actions;
use crate::domains::sharing::dto::links::CreateShareLinkInput;
use crate::models::User;
use laravel::auth::Auth;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;

fn json(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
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

#[laravel::input]
#[validate(authenticated)]
pub struct CreateShareLinkPayload {
    #[validate(required, max_length(16))]
    target_kind: String,
    #[validate(required, min_value(1))]
    target_id: i64,
    #[validate(required, max_length(16))]
    audience: String,
    recipient_user_id: Option<i64>,
    #[validate(max_length(72))]
    password: Option<String>,
    expires_in_seconds: Option<i64>,
    max_downloads: Option<i32>,
    allow_download: Option<bool>,
}

#[laravel::input]
#[validate(anyone)]
pub struct AccessShareLinkPayload {
    #[validate(max_length(72))]
    password: Option<String>,
    consume_download: Option<bool>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct SaveSharedFilePayload {
    destination_directory_id: Option<i64>,
    #[validate(required, max_length(255))]
    copied_name: String,
}

pub async fn index_outgoing(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_outgoing_shares(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn index_incoming(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_incoming_shares(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn store(
    user: Authenticated<User>,
    Valid(input): Valid<CreateShareLinkPayload>,
) -> laravel::Result<Response> {
    let created = actions::create_share_link(
        &user,
        CreateShareLinkInput {
            target_kind: input.target_kind,
            target_id: input.target_id,
            audience: input.audience,
            recipient_user_id: input.recipient_user_id,
            password: input.password,
            expires_in_seconds: input.expires_in_seconds,
            max_downloads: input.max_downloads,
            allow_download: input.allow_download.unwrap_or(true),
        },
    )
    .await?;
    json(created, StatusCode::CREATED)
}

pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let revoked = actions::revoke_share_link(&user, parse_id(&id)?).await?;
    json(revoked, StatusCode::OK)
}

pub async fn access(
    auth: Auth<User>,
    Params(token): Params<String>,
    Valid(input): Valid<AccessShareLinkPayload>,
) -> laravel::Result<Response> {
    let actor = auth.user().await?;
    let res = actions::access_share_link(
        actor.as_ref(),
        &token,
        input.password.as_deref(),
        input.consume_download.unwrap_or(false),
    )
    .await?;
    json(res, StatusCode::OK)
}

pub async fn save(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<SaveSharedFilePayload>,
) -> laravel::Result<Response> {
    let saved = actions::save_shared_file_to_library(
        &user,
        parse_id(&id)?,
        input.destination_directory_id,
        &input.copied_name,
    )
    .await?;
    json(saved, StatusCode::CREATED)
}

pub async fn public_page(auth: Auth<User>, Params(token): Params<String>, request: Request) -> laravel::Result<Page> {
    let actor = auth.user().await?;
    let preview = actions::preview_public_share(actor.as_ref(), &token).await?;
    let origin = crate::domains::storage::actions::clients::resolve_public_origin(&request.origin())
        .unwrap_or_else(|_| request.origin());
    let catalog = crate::domains::storage::actions::clients::build_client_catalog(&origin);
    let android = catalog.platforms.iter().find(|p| p.platform == "android");
    let android_apk_available = android.is_some_and(|p| p.available);
    let android_download_url = android.and_then(|p| p.download_url.clone());
    Ok(inertia::render(
        "Public/ShareLink",
        props! {
            "preview" => preview,
            "app_download_url" => "/app",
            "android_apk_available" => android_apk_available,
            "android_download_url" => android_download_url,
        },
    ))
}
