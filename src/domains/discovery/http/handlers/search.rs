use crate::domains::discovery::{actions as search, dto::Definition};
use crate::models::User;
use laravel::prelude::*;
use serde::Serialize;

#[laravel::query]
pub struct Filters {
    spec: Option<String>,
    cursor: Option<String>,
}
#[laravel::input]
#[validate(authenticated)]
pub struct SavedInput {
    #[validate(required, max_length(120))]
    name: String,
    #[validate(required, max_length(32))]
    kind: String,
    #[validate(required, max_length(4096))]
    definition: String,
}
fn json(value: impl Serialize) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}
pub async fn page(_user: Authenticated<User>) -> laravel::inertia::Page {
    laravel::inertia::render("Search/Index", laravel::inertia::props! {})
}
pub async fn index(user: Authenticated<User>, Query(filters): Query<Filters>) -> laravel::Result<Response> {
    let d = Definition::parse(filters.spec.as_deref().unwrap_or("{}"))?;
    json(search::search(&user, d, filters.cursor.as_deref()).await?)
}
pub async fn saved(user: Authenticated<User>) -> laravel::Result<Response> {
    json(search::saved(&user).await?)
}
pub async fn store(user: Authenticated<User>, Valid(input): Valid<SavedInput>) -> laravel::Result<Response> {
    search::save(
        &user,
        None,
        &input.name,
        &input.kind,
        Definition::parse(&input.definition)?,
    )
    .await?;
    json(serde_json::json!({"saved":true}))
}
pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    search::delete(
        &user,
        id.parse()
            .map_err(|_| laravel::abort_with(422, "Invalid identifier."))?,
    )
    .await?;
    json(serde_json::json!({"deleted":true}))
}

pub async fn update(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<SavedInput>,
) -> laravel::Result<Response> {
    let id = id
        .parse()
        .map_err(|_| laravel::abort_with(422, "Invalid identifier."))?;
    search::save(
        &user,
        Some(id),
        &input.name,
        &input.kind,
        Definition::parse(&input.definition)?,
    )
    .await?;
    json(serde_json::json!({"saved":true}))
}
pub async fn run_saved(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Query(filters): Query<Filters>,
) -> laravel::Result<Response> {
    let id = id
        .parse()
        .map_err(|_| laravel::abort_with(422, "Invalid identifier."))?;
    if filters.spec.is_some() {
        return Err(laravel::abort_with(422, "Saved views cannot be overridden."));
    }
    json(search::run_saved(&user, id, filters.cursor.as_deref()).await?)
}
