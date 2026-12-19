use crate::{domains::identity::is_administrator, models::User};
use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let user: Option<User> = request.user().await?;
        let profile_name = user.as_ref().map(|actor| actor.name.clone());
        Ok(props! {
            profileName => profile_name,
            playbackOwner => user.as_ref().map(|actor| actor.id.to_string()),
            administrator => inertia::lazy(async move || {
                match user {
                    Some(actor) => is_administrator(&actor).await,
                    None => Ok(false),
                }
            }),
            name => laravel::config().app.name.clone(),
            status => request.session().ok().and_then(|session| session.get::<String>("status")),
        })
    }

    fn configure(&self, config: inertia::Config) -> inertia::Config {
        config.encrypt_history(true)
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
