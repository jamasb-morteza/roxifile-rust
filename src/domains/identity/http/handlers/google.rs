//! Native OAuth state verification; provider subjects, never email alone, identify users.
use crate::models::User;
use laravel::auth::{
    Auth,
    social::{self, Provider},
};
use laravel::prelude::*;

pub fn configured() -> bool {
    laravel::config()
        .get::<laravel::config::social::Social>()
        .is_some_and(|config| config.client("google").is_some())
}

pub async fn redirect() -> laravel::Result<Redirect> {
    social::redirect(Provider::GOOGLE)
}

pub async fn callback(auth: Auth<User>) -> laravel::Result<Redirect> {
    super::super::super::actions::auth::authenticate_with_google(auth).await?;
    Ok(Redirect::to("/files"))
}
