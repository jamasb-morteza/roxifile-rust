use crate::domains::discovery::actions::tags as actions;
use crate::domains::discovery::dto::tags::{BulkTagInput, CreateTagInput, TagTarget, UpdateTagInput};
use crate::models::User;
use laravel::prelude::*;
use laravel::validation::Sometimes;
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

fn opt_sometimes<T>(value: Sometimes<T>) -> Option<T> {
    match value {
        Sometimes::Present(v) => Some(v),
        Sometimes::Missing => None,
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateTagPayload {
    #[validate(required, max_length(64))]
    name: String,
    parent_id: Option<i64>,
    #[validate(max_length(48))]
    category: Option<String>,
    #[validate(max_length(16))]
    color: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateTagPayload {
    #[validate(max_length(64))]
    name: Sometimes<String>,
    parent_id: Sometimes<Option<i64>>,
    #[validate(max_length(48))]
    category: Sometimes<Option<String>>,
    #[validate(max_length(16))]
    color: Sometimes<Option<String>>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct AliasPayload {
    #[validate(required, max_length(64))]
    alias: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct MergePayload {
    #[validate(required, min_value(1))]
    target_id: i64,
}

#[laravel::input]
pub struct BulkTagTargetPayload {
    #[validate(required, max_length(16))]
    kind: String,
    #[validate(required, min_value(1))]
    id: i64,
}

#[laravel::input]
#[validate(authenticated)]
pub struct BulkTagPayload {
    #[validate(required, min_items(1), max_items(20))]
    tag_ids: Vec<i64>,
    #[validate(required, min_items(1), max_items(100))]
    items: Vec<BulkTagTargetPayload>,
}

impl From<BulkTagPayload> for BulkTagInput {
    fn from(payload: BulkTagPayload) -> Self {
        Self {
            tag_ids: payload.tag_ids,
            items: payload
                .items
                .into_iter()
                .map(|item| TagTarget {
                    kind: item.kind,
                    id: item.id,
                })
                .collect(),
        }
    }
}

pub async fn page(_user: Authenticated<User>) -> laravel::inertia::Page {
    laravel::inertia::render("Tags/Index", laravel::inertia::props! {})
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_tags(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn store(user: Authenticated<User>, Valid(input): Valid<CreateTagPayload>) -> laravel::Result<Response> {
    let created = actions::create_tag(
        &user,
        CreateTagInput {
            name: input.name,
            parent_id: input.parent_id,
            category: input.category,
            color: input.color,
        },
    )
    .await?;
    json(created, StatusCode::CREATED)
}

pub async fn update(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<UpdateTagPayload>,
) -> laravel::Result<Response> {
    let updated = actions::update_tag(
        &user,
        parse_id(&id)?,
        UpdateTagInput {
            name: opt_sometimes(input.name),
            parent_id: opt_sometimes(input.parent_id),
            category: opt_sometimes(input.category),
            color: opt_sometimes(input.color),
        },
    )
    .await?;
    json(updated, StatusCode::OK)
}

pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    actions::delete_tag(&user, parse_id(&id)?).await?;
    json(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

pub async fn store_alias(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<AliasPayload>,
) -> laravel::Result<Response> {
    let updated = actions::add_alias(&user, parse_id(&id)?, &input.alias).await?;
    json(updated, StatusCode::OK)
}

pub async fn destroy_alias(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<AliasPayload>,
) -> laravel::Result<Response> {
    let updated = actions::remove_alias(&user, parse_id(&id)?, &input.alias).await?;
    json(updated, StatusCode::OK)
}

pub async fn merge(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<MergePayload>,
) -> laravel::Result<Response> {
    let merged = actions::merge_tag(&user, parse_id(&id)?, input.target_id).await?;
    json(merged, StatusCode::OK)
}

pub async fn bulk_assign(user: Authenticated<User>, Valid(input): Valid<BulkTagPayload>) -> laravel::Result<Response> {
    let assigned = actions::assign_tags(&user, input.into()).await?;
    json(serde_json::json!({ "assigned": assigned }), StatusCode::OK)
}

pub async fn bulk_unassign(
    user: Authenticated<User>,
    Valid(input): Valid<BulkTagPayload>,
) -> laravel::Result<Response> {
    let unassigned = actions::unassign_tags(&user, input.into()).await?;
    json(serde_json::json!({ "unassigned": unassigned }), StatusCode::OK)
}

pub async fn cleanup_duplicates(user: Authenticated<User>) -> laravel::Result<Response> {
    let result = actions::cleanup_duplicate_tags(&user).await?;
    json(result, StatusCode::OK)
}
