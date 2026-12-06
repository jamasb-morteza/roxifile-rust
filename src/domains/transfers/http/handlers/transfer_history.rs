use crate::{
    domains::transfers::{actions::history::get_transfer_history, dto::history::HistoryCursor},
    models::User,
};
use laravel::prelude::*;

pub async fn index(user: Authenticated<User>, Query(cursor): Query<HistoryCursor>) -> laravel::Result<Response> {
    Ok(
        Response::new(serde_json::to_string(&get_transfer_history(&user, cursor).await?)?)
            .with_header("Content-Type", "application/json")
            .with_header("Cache-Control", "private, no-store"),
    )
}
