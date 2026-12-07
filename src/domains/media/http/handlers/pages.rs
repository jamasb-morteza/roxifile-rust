use crate::models::User;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

pub async fn music(_user: Authenticated<User>) -> Page {
    inertia::render("Music/Index", props! {})
}
