use super::super::dto::auth::{LoginDto, RegisterUserDto, ResetPasswordDto, SendPasswordResetLinkDto};
use crate::models::User;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use laravel::auth::{
    Auth, EmailVerification, Passwords,
    social::{self, Provider},
};
use laravel::config::mail::MailerConfig;
use laravel::db;
use laravel::model::create;

pub(crate) async fn login(auth: Auth<User>, dto: LoginDto) -> laravel::Result<()> {
    auth.attempt(&dto.email, &dto.password).remember(dto.remember).await?;
    if let Some(user) = auth.user().await? {
        let uid = i64::try_from(user.id)?;
        let suspended = db::query!("SELECT suspended_at IS NOT NULL FROM users WHERE id = {uid}")
            .scalar::<bool>()
            .await?;
        if suspended == Some(true) {
            auth.logout().await?;
            return Err(laravel::abort_with(403, "Account is suspended."));
        }
    }
    Ok(())
}

pub(crate) async fn register_user(
    auth: Auth<User>,
    verification: EmailVerification<User>,
    dto: RegisterUserDto,
) -> laravel::Result<()> {
    let user = create!(User {
        name: &dto.name,
        email: &dto.email,
        password: &dto.password
    })
    .await?;
    auth.login(&user).await?;
    tracing::info!(user_id = user.id, event = "registration", "Account security event");
    if secure_mail_available() {
        verification.send_link(&user).await?;
    }
    Ok(())
}

pub(crate) async fn logout(auth: Auth<User>) -> laravel::Result<()> {
    auth.logout().await?;
    Ok(())
}

pub(crate) async fn send_password_reset_link(
    passwords: Passwords<User>,
    dto: SendPasswordResetLinkDto,
) -> laravel::Result<()> {
    if !secure_mail_available() {
        return Err(laravel::abort_with(503, "Email delivery is not configured."));
    }
    passwords.send_reset_link(&dto.email).await?;
    Ok(())
}

pub(crate) async fn reset_password(passwords: Passwords<User>, dto: ResetPasswordDto) -> laravel::Result<()> {
    let user = passwords.reset(&dto.email, &dto.token, &dto.password).await?;
    tracing::info!(user_id = user.id, event = "password_reset", "Account security event");
    Ok(())
}

pub(crate) async fn send_email_verification(
    verification: EmailVerification<User>,
    actor: &User,
) -> laravel::Result<()> {
    if !secure_mail_available() {
        return Err(laravel::abort_with(503, "Email delivery is not configured."));
    }
    verification.send_link(actor).await?;
    Ok(())
}

pub(crate) async fn verify_email(verification: EmailVerification<User>) -> laravel::Result<()> {
    let user = verification.verify().await?;
    tracing::info!(user_id = user.id, event = "email_verified", "Account security event");
    Ok(())
}

pub(crate) async fn authenticate_with_google(auth: Auth<User>) -> laravel::Result<()> {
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
    Ok(())
}

fn secure_mail_available() -> bool {
    let config = laravel::config();
    if config.app.env.as_str() == "testing" {
        return true;
    }
    config.get::<laravel::config::mail::Mail>().is_some_and(|mail| {
        matches!(
            mail.mailers.get(&mail.default),
            Some(MailerConfig::Resend(_) | MailerConfig::Ses(_))
        )
    })
}
