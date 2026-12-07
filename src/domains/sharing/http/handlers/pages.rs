use crate::models::User;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

pub async fn index(_user: Authenticated<User>) -> Page {
    inertia::render("Sharing/Index", props! {})
}

pub async fn workspaces(_user: Authenticated<User>) -> Page {
    inertia::render("Workspaces/Index", props! {})
}
