use crate::{domains::telegram::actions::connections, models::User};
use laravel::prelude::*;

pub async fn index(actor: Authenticated<User>) -> laravel::Result<Response> {
    let data = connections::connection_routes(&actor).await?;
    Ok(
        Response::new(serde_json::to_string(&serde_json::json!({ "data": data }))?)
            .with_header("Content-Type", "application/json")
            .with_header("Cache-Control", "private, no-store"),
    )
}
