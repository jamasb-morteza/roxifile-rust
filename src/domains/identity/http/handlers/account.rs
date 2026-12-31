use super::super::super::actions::security::{ChangePassword, ConfirmPassword};
use super::super::super::actions::{account as account_actions, auth as auth_actions, security as security_actions};
use super::super::super::dto::{
    account::{GetAccountDetailsDto, UpdateProfileDto},
    auth::{LoginDto, RegisterUserDto, ResetPasswordDto, SendPasswordResetLinkDto},
};
use crate::http::middleware::{admin, authenticated, recent_password};
use crate::models::User;
use laravel::auth::{Auth, EmailVerification, Passwords, RedirectIfAuthenticated};
use laravel::hash::Password;
use laravel::http::middleware::{LimitBody, Throttle};
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::validation::ValidRequest;

pub fn routes(route: &mut Router) {
    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", login_page);
        route
            .get("/auth/google/redirect", super::google::redirect)
            .middleware(Throttle::per_minute(5).bucket("google-start"));
        route
            .get("/auth/google/callback", super::google::callback)
            .middleware(Throttle::per_minute(5).bucket("google-callback"));
        route
            .post("/auth/google/one-tap", super::google::one_tap)
            .middleware(Throttle::per_minute(5).bucket("google-one-tap"))
            .middleware(LimitBody::bytes(8192));
        route
            .post("/auth/telegram/callback", super::telegram::callback)
            .middleware(Throttle::per_minute(5).bucket("telegram-callback"))
            .middleware(LimitBody::bytes(4096));
        route
            .post("/auth/telegram/code/request", super::telegram::request_code)
            .middleware(Throttle::per_minute(5).bucket("telegram-code-request"))
            .middleware(LimitBody::bytes(1024));
        route
            .post("/auth/telegram/code/verify", super::telegram::verify_code)
            .middleware(Throttle::per_minute(5).bucket("telegram-code-verify"))
            .middleware(LimitBody::bytes(1024));
        route
            .post(
                "/auth/telegram/recovery/request",
                super::telegram::request_recovery_code,
            )
            .middleware(Throttle::per_minute(5).bucket("telegram-recovery-request"))
            .middleware(LimitBody::bytes(1024));
        route
            .post(
                "/auth/telegram/recovery/reset",
                super::telegram::reset_recovery_password,
            )
            .middleware(Throttle::per_minute(5).bucket("telegram-recovery-reset"))
            .middleware(LimitBody::bytes(2048));
        route
            .post("/auth/passkey/options", super::passkeys::auth_options)
            .middleware(Throttle::per_minute(10).bucket("passkey-auth-options"))
            .middleware(LimitBody::bytes(1024));
        route
            .post("/auth/passkey/verify", super::passkeys::verify)
            .middleware(Throttle::per_minute(10).bucket("passkey-auth-verify"))
            .middleware(LimitBody::bytes(16384));
        route
            .post("/login", login)
            .middleware(Throttle::per_minute(5).bucket("account-login"))
            .middleware(LimitBody::bytes(8192));
        route.get("/register", register_page);
        route
            .post("/register", register)
            .middleware(Throttle::per_minute(5).bucket("account-register"))
            .middleware(LimitBody::bytes(8192));
        route.get("/forgot-password", forgot_page);
        route
            .post("/forgot-password", forgot)
            .middleware(Throttle::per_minute(5).bucket("account-forgot"))
            .middleware(LimitBody::bytes(8192));
        route.get("/reset-password/{token}", reset_page);
        route
            .post("/reset-password", reset)
            .middleware(Throttle::per_minute(5).bucket("account-reset"))
            .middleware(LimitBody::bytes(8192));
    });
    route.middleware(authenticated()).group(|route| {
        route.post("/logout", logout);
        route.get("/verify-account", verification_page);
        route
            .post("/verify-account", resend)
            .middleware(Throttle::per_minute(6).bucket("account-resend"));
        route
            .post(
                "/verify-account/telegram/link",
                super::telegram::refresh_verification_link,
            )
            .middleware(Throttle::per_minute(6).bucket("telegram-verify-link"))
            .middleware(LimitBody::bytes(256));
        route
            .post("/verify-account/telegram/verify", super::telegram::verify_bot_code)
            .middleware(Throttle::per_minute(10).bucket("telegram-verify-code"))
            .middleware(LimitBody::bytes(512));
        route
            .get("/verify-account/{id}/{hash}", verify)
            .middleware(Throttle::per_minute(6).bucket("account-verify"));
        route.get("/verify-email", async || Redirect::to("/verify-account"));
        route.get("/account", account_page);
        route.get("/account/limits", super::plans::my_limits);
        route.get("/account/billing/entitlements", super::billing::web_entitlements);
        route.get("/account/billing/catalog", super::billing::web_catalog);
        route
            .post("/account/billing/checkout", super::billing::web_checkout)
            .middleware(Throttle::per_minute(15).bucket("billing-checkout"))
            .middleware(LimitBody::bytes(4096));
        route
            .post("/account/billing/subscription/cancel", super::billing::web_cancel)
            .middleware(Throttle::per_minute(10).bucket("billing-cancel"))
            .middleware(LimitBody::bytes(256));
        route.get("/account/api-tokens", super::api_tokens::index);
        route
            .post("/account/api-tokens", super::api_tokens::store)
            .middleware(LimitBody::bytes(2048));
        route
            .delete("/account/api-tokens/{id}", super::api_tokens::destroy)
            .middleware(LimitBody::bytes(0));
        route.get("/account/two-factor", super::totp::status);
        route
            .post("/account/two-factor/setup", super::totp::setup)
            .middleware(Throttle::per_minute(5).bucket("totp-setup"))
            .middleware(LimitBody::bytes(2048));
        route
            .post("/account/two-factor/confirm", super::totp::confirm)
            .middleware(Throttle::per_minute(5).bucket("totp-confirm"))
            .middleware(LimitBody::bytes(1024));
        route
            .post("/account/two-factor/verify", super::totp::verify)
            .middleware(Throttle::per_minute(10).bucket("totp-verify"))
            .middleware(LimitBody::bytes(1024));
        route
            .delete("/account/two-factor", super::totp::disable)
            .middleware(Throttle::per_minute(5).bucket("totp-disable"))
            .middleware(LimitBody::bytes(2048));
        route.get("/account/passkeys", super::passkeys::list);
        route
            .post("/account/passkeys/register/options", super::passkeys::register_options)
            .middleware(Throttle::per_minute(5).bucket("passkey-register-options"))
            .middleware(LimitBody::bytes(2048));
        route
            .post("/account/passkeys/register", super::passkeys::register)
            .middleware(Throttle::per_minute(5).bucket("passkey-register"))
            .middleware(LimitBody::bytes(16384));
        route
            .delete("/account/passkeys/{id}", super::passkeys::destroy)
            .middleware(Throttle::per_minute(5).bucket("passkey-delete"))
            .middleware(LimitBody::bytes(2048));
        route
            .post("/account/connections", super::connections::store)
            .middleware(Throttle::per_minute(3).bucket("connection-create"))
            .middleware(LimitBody::bytes(1024));
        route
            .post("/account/telegram/link", super::telegram::link)
            .middleware(Throttle::per_minute(5).bucket("telegram-link"))
            .middleware(LimitBody::bytes(4096));
        route
            .post(
                "/account/telegram/link-code/request",
                super::telegram::request_link_code,
            )
            .middleware(Throttle::per_minute(5).bucket("telegram-link-code-request"))
            .middleware(LimitBody::bytes(1024));
        route
            .post("/account/telegram/link-code/verify", super::telegram::verify_link_code)
            .middleware(Throttle::per_minute(5).bucket("telegram-link-code-verify"))
            .middleware(LimitBody::bytes(1024));
        route
            .post("/account/confirm-password", confirm_password)
            .middleware(Throttle::per_minute(5).bucket("account-confirm"))
            .middleware(LimitBody::bytes(8192));
        route
            .get("/account/confirmation", confirmation_status)
            .middleware(recent_password::require_recent_password);
        route
            .patch("/account/profile", profile)
            .middleware(LimitBody::bytes(8192));
        route
            .put("/account/password", password)
            .middleware(Throttle::per_minute(5).bucket("account-password"))
            .middleware(LimitBody::bytes(8192));
        route
            .post("/account/revoke-other-sessions", revoke)
            .middleware(Throttle::per_minute(5).bucket("account-revoke"))
            .middleware(LimitBody::bytes(8192));
        route
            .get("/account/security-overview", super::trust::overview)
            .middleware(Throttle::per_minute(30).bucket("account-security-overview"));
        route
            .get("/account/consent-center", super::consent::index)
            .middleware(Throttle::per_minute(60).bucket("consent-center-read"));
        route
            .put(
                "/account/consent-center/purposes/{purpose}",
                super::consent::update_purpose,
            )
            .middleware(Throttle::per_minute(30).bucket("consent-center-write"))
            .middleware(LimitBody::bytes(4096));
        route
            .post("/account/consent-center/revoke-all", super::consent::revoke_all)
            .middleware(Throttle::per_minute(10).bucket("consent-center-revoke"))
            .middleware(LimitBody::bytes(256));
        route
            .post(
                "/account/consent-center/music-taste/sync",
                super::consent::sync_music_taste,
            )
            .middleware(Throttle::per_minute(10).bucket("consent-music-sync"))
            .middleware(LimitBody::bytes(256));
        route
            .delete(
                "/account/consent-center/music-taste",
                super::consent::withdraw_music_taste,
            )
            .middleware(Throttle::per_minute(10).bucket("consent-music-withdraw"))
            .middleware(LimitBody::bytes(256));
        route
            .post(
                "/account/consent-center/contributions",
                super::consent::store_contribution,
            )
            .middleware(Throttle::per_minute(30).bucket("consent-contributions"))
            .middleware(LimitBody::bytes(1024));
        route
            .delete(
                "/account/consent-center/contributions/{file_id}",
                super::consent::destroy_contribution,
            )
            .middleware(Throttle::per_minute(30).bucket("consent-contributions-del"))
            .middleware(LimitBody::bytes(256));
        route
            .get("/account/consent-center/ai-mcp/preview", super::consent::preview_ai_mcp)
            .middleware(Throttle::per_minute(30).bucket("consent-ai-mcp-preview"));
        route
            .post(
                "/account/consent-center/ai-mcp/tokens",
                super::consent::store_ai_mcp_token,
            )
            .middleware(Throttle::per_minute(10).bucket("consent-ai-mcp-token"))
            .middleware(LimitBody::bytes(2048));
        route
            .delete(
                "/account/consent-center/ai-mcp/tokens/{id}",
                super::consent::destroy_ai_mcp_token,
            )
            .middleware(Throttle::per_minute(30).bucket("consent-ai-mcp-token-del"))
            .middleware(LimitBody::bytes(256));
        route
            .get("/account/data-export", super::trust::export)
            .middleware(Throttle::per_minute(6).bucket("account-data-export"));
        route
            .delete("/account", super::trust::destroy_account)
            .middleware(Throttle::per_minute(3).bucket("account-delete"))
            .middleware(LimitBody::bytes(2048));
    });
    route.middleware(admin()).group(|route| {
        route.get("/admin", super::administrators::dashboard);
        route.get("/admin/users", super::administrators::index);
        route.get("/admin/overview", super::administrators::overview);
        route.get("/admin/metrics", super::administrators::metrics);
        route
            .get(
                "/admin/mesh-qos",
                crate::domains::storage::http::handlers::mesh_qos::show,
            )
            .middleware(Throttle::per_minute(30).bucket("mesh-qos-monitor"));
        route
            .patch(
                "/admin/mesh-qos",
                crate::domains::storage::http::handlers::mesh_qos::update,
            )
            .middleware(Throttle::per_minute(10).bucket("mesh-qos-update"))
            .middleware(LimitBody::bytes(2048));
        route.get("/admin/audit-logs", super::administrators::audit_logs);
        route.get("/admin/plans", super::plans::index);
        route
            .middleware(crate::http::middleware::admin_plans_throttle())
            .group(|route| {
                route
                    .post("/admin/plans", super::plans::store)
                    .middleware(LimitBody::bytes(4096));
                route
                    .patch("/admin/plans/{id}", super::plans::update)
                    .middleware(LimitBody::bytes(4096));
                route
                    .post("/admin/plans/{id}/default", super::plans::set_default)
                    .middleware(LimitBody::bytes(1024));
            });
        route
            .patch("/admin/users/{id}/limits", super::plans::update_user_limits)
            .middleware(Throttle::per_minute(10).bucket("admin-user-limits"))
            .middleware(LimitBody::bytes(4096));
        route
            .post("/admin/users/{id}/entitlements", super::billing::admin_grant)
            .middleware(Throttle::per_minute(10).bucket("admin-user-entitlements"))
            .middleware(LimitBody::bytes(4096));
        route
            .patch("/admin/users/{id}", super::administrators::update)
            .middleware(Throttle::per_minute(5).bucket("administrator-update"))
            .middleware(LimitBody::bytes(8192));
        route
            .patch("/admin/users/{id}/suspension", super::administrators::update_suspension)
            .middleware(Throttle::per_minute(5).bucket("administrator-suspend"))
            .middleware(LimitBody::bytes(2048));
        route
            .patch(
                "/admin/telegram-messaging",
                super::administrators::update_telegram_messaging,
            )
            .middleware(Throttle::per_minute(10).bucket("admin-telegram-messaging"))
            .middleware(LimitBody::bytes(2048));
        route
            .post(
                "/admin/telegram-messaging/test",
                super::administrators::send_test_telegram_message,
            )
            .middleware(Throttle::per_minute(5).bucket("admin-telegram-messaging-test"))
            .middleware(LimitBody::bytes(2048));
    });
}

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required)]
    password: Password,
    #[serde(default)]
    remember: bool,
    #[validate(max_length(32))]
    totp_code: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct Registration {
    #[validate(required, max_length(255))]
    name: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255), unique(User::email))]
    email: String,
    #[validate(required, password, confirmed)]
    password: Password,
}

#[laravel::input]
#[validate(anyone)]
pub struct Recovery {
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    email: String,
}

#[laravel::input]
#[validate(anyone)]
pub struct Reset {
    #[validate(required, max_length(255))]
    token: String,
    #[transform(lowercase)]
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required, password, confirmed)]
    password: Password,
}

#[laravel::query]
pub struct ResetLink {
    #[default]
    email: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct Profile {
    #[validate(required, max_length(255))]
    name: String,
}

#[laravel::auth::page(login)]
pub async fn login_page() -> Page {
    let telegram_code_enabled = super::super::super::actions::system_messaging::is_telegram_code_delivery_ready()
        .await
        .unwrap_or(false);
    inertia::render(
        "Auth/AccountForm",
        props! {
            "mode" => "login",
            "google" => super::google::configured(),
            "google_client_id" => super::google::client_id(),
            "telegram_bot_username" => super::telegram::bot_username(),
            "telegram_code_enabled" => telegram_code_enabled,
        },
    )
}

pub async fn login(auth: Auth<User>, Valid(form): Valid<Login>) -> laravel::Result<Redirect> {
    auth_actions::login(
        auth,
        LoginDto {
            email: form.email,
            password: form.password,
            remember: form.remember,
            totp_code: form.totp_code,
        },
    )
    .await?;
    Ok(Redirect::to("/files"))
}

pub async fn register_page() -> Page {
    let telegram_code_enabled = super::super::super::actions::system_messaging::is_telegram_code_delivery_ready()
        .await
        .unwrap_or(false);
    inertia::render(
        "Auth/AccountForm",
        props! {
            "mode" => "register",
            "google" => super::google::configured(),
            "google_client_id" => super::google::client_id(),
            "telegram_bot_username" => super::telegram::bot_username(),
            "telegram_code_enabled" => telegram_code_enabled,
        },
    )
}

pub async fn register(
    auth: Auth<User>,
    verification: EmailVerification<User>,
    Valid(form): Valid<Registration>,
) -> laravel::Result<Redirect> {
    auth_actions::register_user(
        auth,
        verification,
        RegisterUserDto {
            name: form.name,
            email: form.email,
            password: form.password,
        },
    )
    .await?;
    Ok(Redirect::to("/verify-account"))
}

pub async fn logout(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth_actions::logout(auth).await?;
    inertia.clear_history();
    Ok(Redirect::to("/login"))
}

pub async fn forgot_page() -> Page {
    let telegram_code_enabled = super::super::super::actions::system_messaging::is_telegram_code_delivery_ready()
        .await
        .unwrap_or(false);
    inertia::render(
        "Auth/AccountForm",
        props! { "mode" => "forgot", "telegram_code_enabled" => telegram_code_enabled },
    )
}

pub async fn forgot(passwords: Passwords<User>, Valid(form): Valid<Recovery>) -> laravel::Result<Redirect> {
    auth_actions::send_password_reset_link(passwords, SendPasswordResetLinkDto { email: form.email }).await?;
    Ok(Redirect::back().with("status", "If that email has an account, a reset link has been sent."))
}

#[laravel::auth::page(reset_password)]
pub async fn reset_page(
    passwords: Passwords<User>,
    Params(token): Params<String>,
    Query(link): Query<ResetLink>,
) -> laravel::Result<Response> {
    if passwords.validate(&link.email, &token).await?.is_none() {
        return Ok(inertia::render("Auth/AccountForm", props! { "mode" => "expired" })
            .into_response()
            .with_header("cache-control", "no-store")
            .with_header("referrer-policy", "no-referrer"));
    }
    Ok(inertia::render(
        "Auth/AccountForm",
        props! { "mode" => "reset", "token" => token, "email" => link.email },
    )
    .into_response()
    .with_header("cache-control", "no-store")
    .with_header("referrer-policy", "no-referrer"))
}

pub async fn reset(passwords: Passwords<User>, Valid(form): Valid<Reset>) -> laravel::Result<Redirect> {
    auth_actions::reset_password(
        passwords,
        ResetPasswordDto {
            email: form.email,
            token: form.token,
            password: form.password,
        },
    )
    .await?;
    Ok(Redirect::to("/login").with("status", "Your password has been reset."))
}

#[laravel::auth::page(verification_notice)]
pub async fn verification_page(user: Authenticated<User>, session: Session) -> laravel::Result<Response> {
    if user.email_verified_at.is_some() {
        return Ok(Redirect::to("/files").into_response());
    }
    let cached_nonce: Option<String> = session.get("tg_bot_verify_nonce");
    let telegram_verification =
        match auth_actions::ensure_telegram_bot_verification_challenge(&user, cached_nonce.as_deref()).await? {
            Some((state, nonce)) => {
                session.put("tg_bot_verify_nonce", &nonce);
                Some(state)
            }
            None => None,
        };
    Ok(inertia::render(
        "Auth/AccountForm",
        props! {
            "mode" => "verify",
            "email" => &user.email,
            "email_verification_enabled" => auth_actions::email_verification_available(),
            "telegram_verification" => telegram_verification,
        },
    )
    .into_response())
}

pub async fn resend(user: Authenticated<User>, verification: EmailVerification<User>) -> laravel::Result<Redirect> {
    auth_actions::send_email_verification(verification, &user).await?;
    Ok(Redirect::back().with("status", "Verification link requested."))
}

#[laravel::auth::page(verify_email)]
pub async fn verify(verification: EmailVerification<User>) -> laravel::Result<Redirect> {
    auth_actions::verify_email(verification).await?;
    Ok(Redirect::to("/files"))
}

pub async fn account_page(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let details = account_actions::get_account_details(GetAccountDetailsDto {
        actor: &user,
        current_session_id: session.id(),
    })
    .await?;
    let telegram_code_enabled = super::super::super::actions::system_messaging::is_telegram_code_delivery_ready()
        .await
        .unwrap_or(false);
    Ok(inertia::render(
        "Auth/AccountSettings",
        props! {
            "name" => &user.name,
            "email" => &user.email,
            "verified" => user.email_verified_at.is_some(),
            "session_inventory_supported" => details.session_inventory_supported,
            "sessions" => details.sessions,
            "telegram_connections" => details.telegram_connections,
            "telegram_identity" => details.telegram_identity,
            "telegram_bot_username" => super::telegram::bot_username(),
            "telegram_code_enabled" => telegram_code_enabled,
            "owner_id" => user.id.to_string(),
        },
    ))
}

pub async fn profile(
    Authenticated(mut user): Authenticated<User>,
    Valid(form): Valid<Profile>,
) -> laravel::Result<Redirect> {
    account_actions::update_profile(UpdateProfileDto {
        actor: &mut user,
        name: form.name,
    })
    .await?;
    Ok(Redirect::back().with("status", "Profile updated."))
}

pub async fn password(auth: Auth<User>, form: ValidRequest<ChangePassword>) -> laravel::Result<Redirect> {
    security_actions::change_password(auth, form).await?;
    Ok(Redirect::back().with("status", "Password updated."))
}

pub async fn revoke(auth: Auth<User>, form: ValidRequest<ConfirmPassword>) -> laravel::Result<Redirect> {
    security_actions::revoke_other_sessions(auth, form).await?;
    Ok(Redirect::back().with("status", "Other sessions revoked."))
}

pub async fn confirm_password(form: ValidRequest<ConfirmPassword>) -> laravel::Result<Redirect> {
    security_actions::confirm_password(form).await?;
    Ok(Redirect::back().with("status", "Password confirmed for five minutes."))
}

pub async fn confirmation_status() -> Response {
    (laravel::http::StatusCode::NO_CONTENT, "").into_response()
}

pub fn preserve_protocol_unauthorized(response: Response, error: &laravel::Error, request: &Request) -> Response {
    use laravel::http::StatusCode;
    if error.status() != StatusCode::UNAUTHORIZED || !response.status().is_redirection() {
        return response;
    }
    let tus = request.path() == "/tus" || request.path().starts_with("/tus/");
    let browser = request.header("x-inertia").is_some()
        || request
            .acceptable_types()
            .iter()
            .any(|kind| kind == "text/html" || kind == "application/xhtml+xml");
    if tus || !browser {
        if request.expects_json() {
            return (
                StatusCode::UNAUTHORIZED,
                Json(serde_json::json!({"message":"Unauthenticated."})),
            )
                .into_response()
                .with_header("cache-control", "no-store");
        }
        return (StatusCode::UNAUTHORIZED, "Unauthenticated.")
            .into_response()
            .with_header("cache-control", "no-store");
    }
    response
}
