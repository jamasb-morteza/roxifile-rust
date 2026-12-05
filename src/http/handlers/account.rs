use crate::http::middleware::recent_password;
use crate::models::User;
use laravel::auth::{Auth, Authenticate, EmailVerification, Passwords, RedirectIfAuthenticated};
use laravel::config::mail::MailerConfig;
use laravel::config::session::Driver as SessionDriver;
use laravel::db;
use laravel::hash::Password;
use laravel::http::middleware::{LimitBody, Throttle};
use laravel::inertia::{self, Inertia, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;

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
    route.middleware(Authenticate).group(|route| {
        route.post("/logout", logout);
        route.get("/verify-email", verification_page);
        route
            .post("/verify-email", resend)
            .middleware(Throttle::per_minute(6).bucket("account-resend"));
        route
            .get("/verify-email/{id}/{hash}", verify)
            .middleware(Throttle::per_minute(6).bucket("account-verify"));
        route.get("/account", account_page);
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

#[laravel::auth::page(login)]
pub async fn login_page() -> Page {
    inertia::render(
        "Auth/AccountForm",
        props! { "mode" => "login", "google" => super::google::configured() },
    )
}

pub async fn login(auth: Auth<User>, Valid(form): Valid<Login>) -> laravel::Result<Redirect> {
    auth.attempt(&form.email, &form.password)
        .remember(form.remember)
        .await?;
    Ok(Redirect::to("/files"))
}

pub async fn register_page() -> Page {
    inertia::render(
        "Auth/AccountForm",
        props! { "mode" => "register", "google" => super::google::configured() },
    )
}

pub async fn register(
    auth: Auth<User>,
    verification: EmailVerification<User>,
    Valid(form): Valid<Registration>,
) -> laravel::Result<Redirect> {
    let user = create!(User {
        name: &form.name,
        email: &form.email,
        password: &form.password
    })
    .await?;
    auth.login(&user).await?;
    tracing::info!(user_id = user.id, event = "registration", "Account security event");
    if secure_mail_available() {
        verification.send_link(&user).await?;
    }
    Ok(Redirect::to("/verify-email"))
}

pub async fn logout(auth: Auth<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    auth.logout().await?;
    inertia.clear_history();
    Ok(Redirect::to("/login"))
}

pub async fn forgot_page() -> Page {
    inertia::render("Auth/AccountForm", props! { "mode" => "forgot" })
}

pub async fn forgot(passwords: Passwords<User>, Valid(form): Valid<Recovery>) -> laravel::Result<Redirect> {
    if secure_mail_available() {
        passwords.send_reset_link(&form.email).await?;
    } else {
        return Err(laravel::abort_with(503, "Email delivery is not configured."));
    }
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
    let user = passwords.reset(&form.email, &form.token, &form.password).await?;
    tracing::info!(user_id = user.id, event = "password_reset", "Account security event");
    Ok(Redirect::to("/login").with("status", "Your password has been reset."))
}

#[laravel::auth::page(verification_notice)]
pub async fn verification_page(user: Authenticated<User>) -> Page {
    inertia::render(
        "Auth/AccountForm",
        props! { "mode" => "verify", "email" => &user.email },
    )
}

pub async fn resend(user: Authenticated<User>, verification: EmailVerification<User>) -> laravel::Result<Redirect> {
    if !secure_mail_available() {
        return Err(laravel::abort_with(503, "Email delivery is not configured."));
    }
    verification.send_link(&user).await?;
    Ok(Redirect::back().with("status", "Verification link requested."))
}

#[laravel::auth::page(verify_email)]
pub async fn verify(verification: EmailVerification<User>) -> laravel::Result<Redirect> {
    let user = verification.verify().await?;
    tracing::info!(user_id = user.id, event = "email_verified", "Account security event");
    Ok(Redirect::to("/files"))
}

#[derive(Serialize)]
struct WebSession {
    current: bool,
    ip_address: Option<String>,
    user_agent: Option<String>,
    last_activity_unix: String,
}

#[derive(Serialize)]
struct TelegramConnectionSummary {
    id: String,
    kind: String,
    state: String,
    account_id: Option<String>,
    home_dc: Option<i32>,
    in_use: bool,
}

pub async fn account_page(user: Authenticated<User>, session: Session) -> laravel::Result<Page> {
    let config = laravel::config();
    let owner = i64::try_from(user.id)?;
    let inventory_supported = config.session.driver == SessionDriver::Database
        && config.session.table == "sessions"
        && config.session.connection.is_none();
    let sessions = if inventory_supported {
        let current_session = session.id();
        let lifetime_seconds = config.session.lifetime.as_secs() as f64;
        db::query!("SELECT id,ip_address,left(user_agent,256) AS user_agent,floor(extract(epoch FROM last_activity))::bigint AS last_activity_unix FROM sessions WHERE user_id={owner} AND last_activity > clock_timestamp() - make_interval(secs=>{lifetime_seconds}) ORDER BY last_activity DESC,id DESC LIMIT 25")
            .select()
            .await?
            .into_iter()
            .map(|row| {
                Ok::<_, laravel::Error>(WebSession {
                    current: row.try_get::<String>("id")? == current_session,
                    ip_address: row.try_get("ip_address")?,
                    user_agent: row.try_get("user_agent")?,
                    last_activity_unix: row.try_get::<i64>("last_activity_unix")?.to_string(),
                })
            })
            .collect::<laravel::Result<Vec<_>>>()?
    } else {
        Vec::new()
    };
    let telegram_connections = db::query!("SELECT id,kind,CASE WHEN invalid_session_at IS NOT NULL AND state<>'invalidated' THEN 'invalid_session' ELSE state END AS state,telegram_account_id,verified_home_dc,owner_token IS NOT NULL AS in_use FROM telegram_sessions WHERE user_id={owner} ORDER BY id DESC LIMIT 50")
        .select()
        .await?
        .into_iter()
        .map(|row| {
            Ok::<_, laravel::Error>(TelegramConnectionSummary {
                id: row.try_get::<i64>("id")?.to_string(),
                kind: row.try_get("kind")?,
                state: row.try_get("state")?,
                account_id: row.try_get::<Option<i64>>("telegram_account_id")?.map(|id| id.to_string()),
                home_dc: row.try_get("verified_home_dc")?,
                in_use: row.try_get("in_use")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;
    Ok(inertia::render(
        "Auth/AccountSettings",
        props! {
            "name" => &user.name,
            "email" => &user.email,
            "verified" => user.email_verified_at.is_some(),
            "session_inventory_supported" => inventory_supported,
            "sessions" => sessions,
            "telegram_connections" => telegram_connections,
        },
    ))
}

pub async fn profile(
    Authenticated(mut user): Authenticated<User>,
    Valid(form): Valid<Profile>,
) -> laravel::Result<Redirect> {
    update!(user { name: &form.name }).await?;
    Ok(Redirect::back().with("status", "Profile updated."))
}

pub async fn password(
    auth: Auth<User>,
    user: Authenticated<User>,
    Valid(form): Valid<ChangePassword>,
) -> laravel::Result<Redirect> {
    auth.update_password(&form.password).await?;
    tracing::info!(user_id = user.id, event = "password_changed", "Account security event");
    Ok(Redirect::back().with("status", "Password updated."))
}

pub async fn revoke(
    auth: Auth<User>,
    user: Authenticated<User>,
    Valid(form): Valid<ConfirmPassword>,
) -> laravel::Result<Redirect> {
    auth.update_password(&form.password).await?;
    tracing::info!(
        user_id = user.id,
        event = "other_sessions_revoked",
        "Account security event"
    );
    Ok(Redirect::back().with("status", "Other sessions revoked."))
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

pub async fn confirm_password(
    user: Authenticated<User>,
    form: laravel::validation::ValidRequest<ConfirmPassword>,
) -> laravel::Result<Redirect> {
    recent_password::confirm(form.request(), &user)?;
    tracing::info!(
        user_id = user.id,
        event = "password_confirmed",
        "Account security event"
    );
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
