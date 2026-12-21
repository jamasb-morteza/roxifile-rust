use crate::models::User;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

pub async fn music(user: Authenticated<User>) -> laravel::Result<Page> {
    let owner = crate::domains::identity::owner(&user)?;
    Ok(inertia::render(
        "Music/Index",
        props! {
            offline_owner => owner.to_string(),
        },
    ))
}

pub async fn gallery(user: Authenticated<User>) -> laravel::Result<Page> {
    let owner = crate::domains::identity::owner(&user)?;
    Ok(inertia::render(
        "Gallery/Index",
        props! {
            offline_owner => owner.to_string(),
        },
    ))
}
