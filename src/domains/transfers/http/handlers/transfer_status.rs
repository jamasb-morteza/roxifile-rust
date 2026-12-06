use crate::{domains::transfers::actions::status::get_transfer_status, models::User};
use laravel::prelude::*;

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    Ok(
        Response::new(serde_json::to_string(&get_transfer_status(&user).await?)?)
            .with_header("Content-Type", "application/json")
            .with_header("Cache-Control", "private, no-store"),
    )
}
