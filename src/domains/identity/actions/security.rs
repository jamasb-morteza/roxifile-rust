use crate::http::middleware::recent_password;
use crate::models::User;
use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

// Keep the native validated request intact: Valid<T> is publicly constructible,
// whereas ValidRequest is extracted only after framework validation.
#[laravel::input]
#[validate(authenticated)]
pub struct ChangePassword {
    #[validate(required, current_password)]
    current_password: Password,
    #[validate(required, password, confirmed)]
    password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmPassword {
    #[validate(required, current_password)]
    password: Password,
}

pub(crate) async fn change_password(auth: Auth<User>, form: ValidRequest<ChangePassword>) -> laravel::Result<()> {
    let actor = request_actor(form.request()).await?;
    require_same_actor(&auth, &actor).await?;
    auth.update_password(&form.password).await?;
    let owner = i64::try_from(actor.id)?;
    let _ = super::administrators::record_audit_event(
        Some(owner),
        Some(owner),
        "account_password_changed",
        "Account password updated.",
        serde_json::json!({}),
    )
    .await;
    tracing::info!(user_id = actor.id, event = "password_changed", "Account security event");
    Ok(())
}

pub(crate) async fn revoke_other_sessions(
    auth: Auth<User>,
    form: ValidRequest<ConfirmPassword>,
) -> laravel::Result<()> {
    let actor = request_actor(form.request()).await?;
    require_same_actor(&auth, &actor).await?;
    auth.update_password(&form.password).await?;
    let owner = i64::try_from(actor.id)?;
    let _ = super::administrators::record_audit_event(
        Some(owner),
        Some(owner),
        "account_sessions_revoked",
        "Other browser sessions revoked.",
        serde_json::json!({}),
    )
    .await;
    tracing::info!(
        user_id = actor.id,
        event = "other_sessions_revoked",
        "Account security event"
    );
    Ok(())
}

pub(crate) async fn confirm_password(form: ValidRequest<ConfirmPassword>) -> laravel::Result<()> {
    let actor = request_actor(form.request()).await?;
    recent_password::confirm(form.request(), &actor)?;
    tracing::info!(
        user_id = actor.id,
        event = "password_confirmed",
        "Account security event"
    );
    Ok(())
}

async fn request_actor(request: &Request) -> laravel::Result<User> {
    request
        .user::<User>()
        .await?
        .ok_or_else(|| laravel::abort_with(401, "Unauthenticated."))
}

async fn require_same_actor(auth: &Auth<User>, actor: &User) -> laravel::Result<()> {
    if auth.user().await?.is_some_and(|user| user.id == actor.id) {
        Ok(())
    } else {
        Err(laravel::abort_with(403, "Authenticated actor mismatch."))
    }
}
