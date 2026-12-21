use crate::models::User;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

pub async fn show(_user: Authenticated<User>) -> Page {
    inertia::render("Help/Index", props! {})
}
