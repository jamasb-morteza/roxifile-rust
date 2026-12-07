//! Native OAuth state verification and Google One Tap ID token login; provider subjects,
//! never email alone, identify users.
use crate::models::User;
use laravel::auth::{
    Auth,
    social::{self, Provider},
};
use laravel::prelude::*;

#[laravel::input]
#[validate(anyone)]
pub struct GoogleOneTapInput {
    #[validate(required, max_length(8192))]
    credential: String,
}

pub fn client_id() -> Option<String> {
    laravel::config()
        .get::<laravel::config::social::Social>()
        .and_then(|config| {
            config
                .client("google")
                .map(|client| client.client_id.trim().to_owned())
                .filter(|id| !id.is_empty())
        })
}

pub fn configured() -> bool {
    client_id().is_some()
}

pub async fn redirect() -> laravel::Result<Redirect> {
    social::redirect(Provider::GOOGLE)
}

pub async fn callback(auth: Auth<User>) -> laravel::Result<Redirect> {
    super::super::super::actions::auth::authenticate_with_google(auth).await?;
    Ok(Redirect::to("/files"))
}

pub async fn one_tap(auth: Auth<User>, Valid(form): Valid<GoogleOneTapInput>) -> laravel::Result<Redirect> {
    super::super::super::actions::auth::authenticate_with_google_one_tap(auth, form.credential).await?;
    Ok(Redirect::to("/files"))
}
