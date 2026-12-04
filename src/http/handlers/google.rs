//! Native OAuth state verification; provider subjects, never email alone, identify users.
use crate::models::User;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use laravel::auth::{
    Auth,
    social::{self, Provider},
};
use laravel::db;
use laravel::model::create;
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
    let profile = social::user(Provider::GOOGLE)
        .await
        .map_err(|_| laravel::abort_with(403, "Google authentication could not be verified."))?;
    let Some(email) = profile.verified_email().map(|email| email.to_ascii_lowercase()) else {
        return Err(laravel::abort_with(403, "Google email is not verified."));
    };
    let subject = &profile.id;
    if subject.is_empty() || subject.len() > 255 || email.is_empty() || email.len() > 255 {
        return Err(laravel::abort_with(403, "Google identity is invalid."));
    }
    let user = db::transaction(async |_| {
        if let Some(id) = db::query!("SELECT user_id FROM account_google_identities WHERE subject={subject}")
            .scalar::<i64>()
            .await?
        {
            return User::find_or_fail(u64::try_from(id)?).await;
        }
        // Never attach Google to an existing local account by email alone.
        if db::query!("SELECT EXISTS(SELECT 1 FROM users WHERE lower(email)={email})")
            .scalar::<bool>()
            .await?
            == Some(true)
        {
            return Err(laravel::abort_with(
                409,
                "Existing account requires explicit Google linking.",
            ));
        }
        let name: String = profile
            .name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
            .unwrap_or(&email)
            .chars()
            .take(255)
            .collect();
        // Keep the existing non-null password schema. A fresh, undisclosed random
        // password is hashed natively and can only be replaced through recovery.
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|_| std::io::Error::other("randomness unavailable"))?;
        let password = URL_SAFE_NO_PAD.encode(bytes);
        let user = create!(User {
            name: &name,
            email: &email,
            password: &password,
            email_verified_at: laravel::now()
        })
        .await?;
        let id = i64::try_from(user.id)?;
        db::query!("INSERT INTO account_google_identities(subject,user_id) VALUES ({subject},{id})")
            .insert()
            .await?;
        Ok(user)
    })
    .await?;
    auth.login(&user).await?;
    tracing::info!(user_id = user.id, event = "google_login", "Account security event");
    Ok(Redirect::to("/files"))
}
