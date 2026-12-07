use super::super::super::actions::connections;
use crate::models::User;
use laravel::prelude::*;

pub async fn store(actor: Authenticated<User>) -> laravel::Result<Redirect> {
    connections::create_pending(&actor).await?;
    Ok(Redirect::back().with(
        "status",
        "Pending Telegram connection created. Complete authorization from the local CLI.",
    ))
}
