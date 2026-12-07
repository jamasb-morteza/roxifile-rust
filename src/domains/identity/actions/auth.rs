use super::super::dto::auth::{
    LoginDto, RegisterUserDto, ResetPasswordDto, SendPasswordResetLinkDto, TelegramCodeRequestDto,
    TelegramCodeVerifyDto, TelegramLinkCodeRequestDto, TelegramLinkCodeVerifyDto, TelegramRecoveryRequestDto,
    TelegramRecoveryResetDto, TelegramWidgetAuthDto,
};
use super::super::services::{google_one_tap, telegram_auth};
use crate::config::TelegramAuth;
use crate::models::User;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use laravel::auth::{
    Auth, EmailVerification, Passwords, RememberToken,
    social::{self, Provider},
};
use laravel::config::mail::MailerConfig;
use laravel::config::social::Social;
use laravel::db;
use laravel::model::{create, update};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) async fn login(auth: Auth<User>, dto: LoginDto) -> laravel::Result<()> {
    auth.attempt(&dto.email, &dto.password).remember(dto.remember).await?;
    if let Some(user) = auth.user().await? {
        let uid = i64::try_from(user.id)?;
        if is_suspended(uid).await? {
            auth.logout().await?;
            return Err(laravel::abort_with(403, "Account is suspended."));
        }
        if super::totp::is_enabled_for_user(uid).await? {
            let code = dto.totp_code.as_deref().map(str::trim).unwrap_or("");
            if code.is_empty() {
                auth.logout().await?;
                return Err(laravel::abort_with(422, "Two-factor authentication code is required."));
            }
            if let Err(err) = super::totp::verify_for_user_id(uid, code).await {
                auth.logout().await?;
                return Err(err);
            }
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
    complete_google_identity_login(auth, subject, &email, profile.name.as_deref()).await
}

pub(crate) async fn authenticate_with_google_one_tap(auth: Auth<User>, credential: String) -> laravel::Result<()> {
    let client_id = laravel::config()
        .get::<Social>()
        .and_then(|config| config.client("google").map(|client| client.client_id.clone()))
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| laravel::abort_with(404, "Google login is not configured."))?;
    let verified = google_one_tap::verify_google_id_token(&credential, &client_id).await?;
    complete_google_identity_login(auth, &verified.subject, &verified.email, verified.name.as_deref()).await
}

async fn complete_google_identity_login(
    auth: Auth<User>,
    subject: &str,
    email: &str,
    name: Option<&str>,
) -> laravel::Result<()> {
    let user = db::transaction(async |_| {
        if let Some(id) = db::query!("SELECT user_id FROM account_google_identities WHERE subject={subject}")
            .scalar::<i64>()
            .await?
        {
            ensure_not_suspended(id).await?;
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
        let display_name: String = name
            .filter(|value| !value.trim().is_empty())
            .unwrap_or(email)
            .chars()
            .take(255)
            .collect();
        let password = random_secret_password()?;
        let user = create!(User {
            name: &display_name,
            email: email,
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

pub(crate) async fn authenticate_with_telegram_widget(
    auth: Auth<User>,
    dto: TelegramWidgetAuthDto,
) -> laravel::Result<()> {
    let config = telegram_auth_config()
        .filter(|cfg| cfg.configured())
        .ok_or_else(|| laravel::abort_with(404, "Telegram login is not configured."))?;
    verify_widget_dto(&dto, &config.bot_token)?;

    let profile = NormalizedTelegramProfile::from_dto(&dto);
    let tg_id = dto.id;
    let user = db::transaction(async |_| {
        if let Some(user_id) =
            db::query!("SELECT user_id FROM account_telegram_identities WHERE telegram_user_id = {tg_id}")
                .scalar::<i64>()
                .await?
        {
            ensure_not_suspended(user_id).await?;
            db::query!(
                "UPDATE account_telegram_identities
                 SET username = {profile.username},
                     first_name = {profile.first_name},
                     last_name = {profile.last_name},
                     photo_url = {profile.photo_url},
                     updated_at = clock_timestamp()
                 WHERE telegram_user_id = {tg_id}"
            )
            .update()
            .await?;
            return User::find_or_fail(u64::try_from(user_id)?).await;
        }

        let synthetic_email = format!("tg-{tg_id}@telegram.roxifile.invalid");
        let password = random_secret_password()?;
        let user = create!(User {
            name: &profile.full_name,
            email: &synthetic_email,
            password: &password,
            email_verified_at: laravel::now()
        })
        .await?;
        let user_id = i64::try_from(user.id)?;
        db::query!(
            "INSERT INTO account_telegram_identities (telegram_user_id, user_id, username, first_name, last_name, photo_url)
             VALUES ({tg_id}, {user_id}, {profile.username}, {profile.first_name}, {profile.last_name}, {profile.photo_url})"
        )
        .insert()
        .await?;
        Ok(user)
    })
    .await?;

    auth.login(&user).await?;
    tracing::info!(user_id = user.id, event = "telegram_login", "Account security event");
    Ok(())
}

pub(crate) async fn link_telegram_identity(actor: &User, dto: TelegramWidgetAuthDto) -> laravel::Result<()> {
    let config = telegram_auth_config()
        .filter(|cfg| cfg.configured())
        .ok_or_else(|| laravel::abort_with(404, "Telegram login is not configured."))?;
    verify_widget_dto(&dto, &config.bot_token)?;

    let actor_id = i64::try_from(actor.id)?;
    let tg_id = dto.id;
    let profile = NormalizedTelegramProfile::from_dto(&dto);

    db::transaction(async |_| {
        if let Some(existing_user_id) =
            db::query!("SELECT user_id FROM account_telegram_identities WHERE telegram_user_id = {tg_id}")
                .scalar::<i64>()
                .await?
        {
            if existing_user_id != actor_id {
                return Err(laravel::abort_with(
                    409,
                    "Telegram account is already linked to another user.",
                ));
            }
            db::query!(
                "UPDATE account_telegram_identities
                 SET username = {profile.username},
                     first_name = {profile.first_name},
                     last_name = {profile.last_name},
                     photo_url = {profile.photo_url},
                     updated_at = clock_timestamp()
                 WHERE telegram_user_id = {tg_id}"
            )
            .update()
            .await?;
            return Ok(());
        }

        if let Some(Some(existing_tg_id)) =
            db::query!("SELECT telegram_user_id FROM account_telegram_identities WHERE user_id = {actor_id}")
                .scalar::<Option<i64>>()
                .await?
            && existing_tg_id != tg_id
        {
            return Err(laravel::abort_with(
                409,
                "Another Telegram account is already linked to this user.",
            ));
        }

        db::query!(
            "INSERT INTO account_telegram_identities (telegram_user_id, user_id, username, first_name, last_name, photo_url)
             VALUES ({tg_id}, {actor_id}, {profile.username}, {profile.first_name}, {profile.last_name}, {profile.photo_url})
             ON CONFLICT (user_id) DO UPDATE
             SET telegram_user_id = EXCLUDED.telegram_user_id,
                 username = COALESCE(EXCLUDED.username, account_telegram_identities.username),
                 first_name = EXCLUDED.first_name,
                 last_name = EXCLUDED.last_name,
                 photo_url = EXCLUDED.photo_url,
                 updated_at = clock_timestamp()"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await?;

    tracing::info!(user_id = actor.id, event = "telegram_linked", "Account security event");
    Ok(())
}

pub(crate) async fn request_telegram_link_code(actor: &User, dto: TelegramLinkCodeRequestDto) -> laravel::Result<()> {
    if !super::system_messaging::is_telegram_code_delivery_ready().await? {
        return Err(laravel::abort_with(503, "Telegram code delivery is not configured."));
    }
    let actor_id = i64::try_from(actor.id)?;
    let (tg_id, username) = parse_telegram_recipient(&dto.recipient)?;

    if let Some(id) = tg_id
        && let Some(owner) =
            db::query!("SELECT user_id FROM account_telegram_identities WHERE telegram_user_id = {id} LIMIT 1")
                .scalar::<i64>()
                .await?
        && owner != actor_id
    {
        return Err(laravel::abort_with(
            409,
            "Telegram account is already linked to another user.",
        ));
    }
    if let Some(ref handle) = username {
        let lower = handle.to_ascii_lowercase();
        if let Some(owner) =
            db::query!("SELECT user_id FROM account_telegram_identities WHERE lower(username) = {lower} LIMIT 1")
                .scalar::<i64>()
                .await?
            && owner != actor_id
        {
            return Err(laravel::abort_with(
                409,
                "Telegram username is already linked to another user.",
            ));
        }
    }

    issue_telegram_code(
        actor_id,
        tg_id,
        username.as_deref(),
        "link",
        "link_otp",
        "RoxiFile Telegram link verification code",
    )
    .await
}

pub(crate) async fn verify_telegram_link_code(actor: &User, dto: TelegramLinkCodeVerifyDto) -> laravel::Result<()> {
    let actor_id = i64::try_from(actor.id)?;
    let (tg_id, username) = parse_telegram_recipient(&dto.recipient)?;

    let verified = consume_telegram_code(actor_id, "link", &dto.code, Some((tg_id, username.as_deref()))).await?;
    if !verified {
        return Err(laravel::abort_with(403, "Invalid or expired Telegram code."));
    }

    let first_name: String = {
        let trimmed = actor.name.trim();
        if !trimmed.is_empty() {
            trimmed.chars().take(255).collect()
        } else if let Some(ref handle) = username {
            handle.chars().take(255).collect()
        } else {
            tg_id.map(|id| id.to_string()).unwrap_or_else(|| "Telegram".to_owned())
        }
    };

    db::transaction(async |_| {
        if let Some(id) = tg_id
            && let Some(owner) =
                db::query!("SELECT user_id FROM account_telegram_identities WHERE telegram_user_id = {id} LIMIT 1")
                    .scalar::<i64>()
                    .await?
            && owner != actor_id
        {
            return Err(laravel::abort_with(
                409,
                "Telegram account is already linked to another user.",
            ));
        }
        if let Some(ref handle) = username {
            let lower = handle.to_ascii_lowercase();
            if let Some(owner) =
                db::query!("SELECT user_id FROM account_telegram_identities WHERE lower(username) = {lower} LIMIT 1")
                    .scalar::<i64>()
                    .await?
                && owner != actor_id
            {
                return Err(laravel::abort_with(
                    409,
                    "Telegram username is already linked to another user.",
                ));
            }
        }

        db::query!(
            "INSERT INTO account_telegram_identities (user_id, telegram_user_id, username, first_name)
             VALUES ({actor_id}, {tg_id}, {username}, {first_name})
             ON CONFLICT (user_id) DO UPDATE
             SET telegram_user_id = COALESCE(EXCLUDED.telegram_user_id, account_telegram_identities.telegram_user_id),
                 username = COALESCE(EXCLUDED.username, account_telegram_identities.username),
                 first_name = EXCLUDED.first_name,
                 updated_at = clock_timestamp()"
        )
        .insert()
        .await?;
        Ok(())
    })
    .await?;

    tracing::info!(
        user_id = actor.id,
        event = "telegram_linked_otp",
        "Account security event"
    );
    Ok(())
}

pub(crate) async fn request_telegram_login_code(dto: TelegramCodeRequestDto) -> laravel::Result<()> {
    if !super::system_messaging::is_telegram_code_delivery_ready().await? {
        return Err(laravel::abort_with(503, "Telegram authentication is not configured."));
    }
    let Some((user_id, telegram_user_id, username)) = resolve_telegram_identity(&dto.identifier).await? else {
        return Ok(());
    };
    if is_suspended(user_id).await? {
        return Ok(());
    }

    issue_telegram_code(
        user_id,
        telegram_user_id,
        username.as_deref(),
        "login",
        "login_otp",
        "RoxiFile verification code",
    )
    .await
}

pub(crate) async fn verify_telegram_login_code(auth: Auth<User>, dto: TelegramCodeVerifyDto) -> laravel::Result<()> {
    let Some((user_id, _, _)) = resolve_telegram_identity(&dto.identifier).await? else {
        return Err(laravel::abort_with(403, "Invalid or expired Telegram code."));
    };
    if !consume_telegram_code(user_id, "login", &dto.code, None).await? {
        return Err(laravel::abort_with(403, "Invalid or expired Telegram code."));
    }

    ensure_not_suspended(user_id).await?;
    let user = User::find_or_fail(u64::try_from(user_id)?).await?;
    auth.login(&user).await?;
    tracing::info!(
        user_id = user.id,
        event = "telegram_code_login",
        "Account security event"
    );
    Ok(())
}

pub(crate) async fn request_telegram_recovery_code(dto: TelegramRecoveryRequestDto) -> laravel::Result<()> {
    if !super::system_messaging::is_telegram_code_delivery_ready().await? {
        return Err(laravel::abort_with(503, "Telegram code delivery is not configured."));
    }
    let Some((user_id, telegram_user_id, username)) = resolve_telegram_identity(&dto.identifier).await? else {
        return Ok(());
    };
    if is_suspended(user_id).await? {
        return Ok(());
    }

    issue_telegram_code(
        user_id,
        telegram_user_id,
        username.as_deref(),
        "recovery",
        "recovery_otp",
        "RoxiFile password recovery code",
    )
    .await
}

pub(crate) async fn reset_password_with_telegram_code(dto: TelegramRecoveryResetDto) -> laravel::Result<()> {
    let Some((user_id, _, _)) = resolve_telegram_identity(&dto.identifier).await? else {
        return Err(laravel::abort_with(403, "Invalid or expired Telegram code."));
    };
    if !consume_telegram_code(user_id, "recovery", &dto.code, None).await? {
        return Err(laravel::abort_with(403, "Invalid or expired Telegram code."));
    }

    ensure_not_suspended(user_id).await?;
    let mut user = User::find_or_fail(u64::try_from(user_id)?).await?;
    update!(user {
        password: &dto.password,
        remember_token: None::<RememberToken>
    })
    .await?;
    db::query!("DELETE FROM sessions WHERE user_id = {user_id}")
        .delete()
        .await?;
    tracing::info!(
        user_id = user.id,
        event = "telegram_password_reset",
        "Account security event"
    );
    Ok(())
}

async fn issue_telegram_code(
    user_id: i64,
    telegram_user_id: Option<i64>,
    target_username: Option<&str>,
    purpose: &str,
    system_purpose: &str,
    message_prefix: &str,
) -> laravel::Result<()> {
    let code = random_six_digit_code()?;
    let code_hash = telegram_auth::sha256_hex(&code);
    let clean_username = target_username
        .map(|u| u.trim().trim_start_matches('@'))
        .filter(|u| !u.is_empty())
        .map(|u| u.chars().take(64).collect::<String>());

    db::transaction(async |_| {
        db::query!(
            "UPDATE account_telegram_login_codes
             SET consumed_at = clock_timestamp()
             WHERE user_id = {user_id}
               AND purpose = {purpose}
               AND consumed_at IS NULL"
        )
        .statement()
        .await?;

        db::query!(
            "INSERT INTO account_telegram_login_codes (user_id, telegram_user_id, target_username, purpose, code_hash, expires_at)
             VALUES ({user_id}, {telegram_user_id}, {clean_username}, {purpose}, {code_hash}, clock_timestamp() + interval '300 seconds')"
        )
        .insert()
        .await?;
        Ok::<_, laravel::Error>(())
    })
    .await?;

    let message = format!("{message_prefix}: {code}\nValid for 5 minutes.");
    super::system_messaging::dispatch_system_message(
        Some(user_id),
        telegram_user_id,
        clean_username.as_deref(),
        system_purpose,
        &message,
    )
    .await?;
    Ok(())
}

async fn consume_telegram_code(
    user_id: i64,
    purpose: &str,
    raw_code: &str,
    expected_target: Option<(Option<i64>, Option<&str>)>,
) -> laravel::Result<bool> {
    let submitted_code = raw_code.trim();
    if submitted_code.is_empty() || submitted_code.len() > 16 {
        return Ok(false);
    }
    let submitted_hash = telegram_auth::sha256_hex(submitted_code);

    db::transaction(async |_| {
        let Some(row) = db::query!(
            "SELECT id, code_hash, telegram_user_id, target_username
             FROM account_telegram_login_codes
             WHERE user_id = {user_id}
               AND purpose = {purpose}
               AND consumed_at IS NULL
               AND expires_at > clock_timestamp()
               AND attempts < 5
             ORDER BY id DESC
             LIMIT 1
             FOR UPDATE"
        )
        .select()
        .await?
        .into_iter()
        .next() else {
            return Ok(false);
        };

        if let Some((expected_id, expected_username)) = expected_target {
            let row_id: Option<i64> = row.try_get("telegram_user_id")?;
            let row_username: Option<String> = row.try_get("target_username")?;
            let id_matches = expected_id.is_none_or(|id| row_id == Some(id));
            let username_matches = expected_username.is_none_or(|handle| {
                row_username
                    .as_deref()
                    .is_some_and(|stored| stored.eq_ignore_ascii_case(handle))
            });
            if !id_matches || !username_matches {
                return Ok(false);
            }
        }

        let code_id: i64 = row.try_get("id")?;
        let stored_hash: String = row.try_get("code_hash")?;
        if !telegram_auth::constant_time_eq_hex(&submitted_hash, &stored_hash) {
            db::query!("UPDATE account_telegram_login_codes SET attempts = attempts + 1 WHERE id = {code_id}")
                .statement()
                .await?;
            return Ok(false);
        }

        db::query!(
            "UPDATE account_telegram_login_codes
             SET consumed_at = clock_timestamp()
             WHERE id = {code_id}"
        )
        .statement()
        .await?;
        Ok(true)
    })
    .await
}

fn parse_telegram_recipient(raw: &str) -> laravel::Result<(Option<i64>, Option<String>)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(laravel::abort_with(
            422,
            "Enter a valid Telegram @username or numeric Telegram ID.",
        ));
    }
    if let Ok(tg_id) = trimmed.parse::<i64>() {
        if tg_id <= 0 {
            return Err(laravel::abort_with(422, "Telegram ID must be positive."));
        }
        return Ok((Some(tg_id), None));
    }
    let handle = trimmed.trim_start_matches('@');
    if handle.len() < 3 || handle.len() > 32 || !handle.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(laravel::abort_with(
            422,
            "Enter a valid Telegram @username (letters, numbers, underscore) or numeric ID.",
        ));
    }
    Ok((None, Some(handle.to_owned())))
}

struct NormalizedTelegramProfile {
    username: Option<String>,
    first_name: String,
    last_name: Option<String>,
    photo_url: Option<String>,
    full_name: String,
}

impl NormalizedTelegramProfile {
    fn from_dto(dto: &TelegramWidgetAuthDto) -> Self {
        let username = dto
            .username
            .as_deref()
            .map(|v| v.trim().trim_start_matches('@'))
            .filter(|v| !v.is_empty())
            .map(|v| v.chars().take(64).collect());
        let first_name: String = dto.first_name.trim().chars().take(255).collect();
        let last_name: Option<String> = dto
            .last_name
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| v.chars().take(255).collect());
        let photo_url: Option<String> = dto
            .photo_url
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(|v| v.chars().take(1024).collect());
        let full_name = match &last_name {
            Some(last) => format!("{first_name} {last}").chars().take(255).collect(),
            None => first_name.clone(),
        };
        Self {
            username,
            first_name,
            last_name,
            photo_url,
            full_name,
        }
    }
}

fn verify_widget_dto(dto: &TelegramWidgetAuthDto, bot_token: &str) -> laravel::Result<()> {
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| laravel::abort_with(500, "System clock error."))?
        .as_secs() as i64;
    telegram_auth::verify_telegram_widget_payload(
        dto.id,
        &dto.first_name,
        dto.last_name.as_deref(),
        dto.username.as_deref(),
        dto.photo_url.as_deref(),
        dto.auth_date,
        &dto.hash,
        bot_token,
        now_unix,
    )
}

async fn resolve_telegram_identity(identifier: &str) -> laravel::Result<Option<(i64, Option<i64>, Option<String>)>> {
    let trimmed = identifier.trim();
    if trimmed.is_empty() || trimmed.len() > 255 {
        return Ok(None);
    }
    let row = if let Ok(tg_id) = trimmed.parse::<i64>()
        && tg_id > 0
    {
        db::query!(
            "SELECT user_id, telegram_user_id, username
             FROM account_telegram_identities
             WHERE telegram_user_id = {tg_id}
             LIMIT 1"
        )
        .select()
        .await?
        .into_iter()
        .next()
    } else if !trimmed.contains('@') || trimmed.starts_with('@') {
        let username = trimmed.trim_start_matches('@').to_ascii_lowercase();
        if username.is_empty() {
            return Ok(None);
        }
        db::query!(
            "SELECT user_id, telegram_user_id, username
             FROM account_telegram_identities
             WHERE lower(username) = {username}
             LIMIT 1"
        )
        .select()
        .await?
        .into_iter()
        .next()
    } else {
        let email = trimmed.to_ascii_lowercase();
        db::query!(
            "SELECT t.user_id, t.telegram_user_id, t.username
             FROM account_telegram_identities t
             JOIN users u ON u.id = t.user_id
             WHERE lower(u.email) = {email}
             LIMIT 1"
        )
        .select()
        .await?
        .into_iter()
        .next()
    };

    match row {
        Some(row) => Ok(Some((
            row.try_get::<i64>("user_id")?,
            row.try_get::<Option<i64>>("telegram_user_id")?,
            row.try_get::<Option<String>>("username")?,
        ))),
        None => Ok(None),
    }
}

fn telegram_auth_config() -> Option<TelegramAuth> {
    laravel::config().get::<TelegramAuth>().cloned()
}

async fn is_suspended(user_id: i64) -> laravel::Result<bool> {
    let suspended = db::query!("SELECT suspended_at IS NOT NULL FROM users WHERE id = {user_id}")
        .scalar::<bool>()
        .await?;
    Ok(suspended == Some(true))
}

async fn ensure_not_suspended(user_id: i64) -> laravel::Result<()> {
    if is_suspended(user_id).await? {
        return Err(laravel::abort_with(403, "Account is suspended."));
    }
    Ok(())
}

fn random_secret_password() -> laravel::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| std::io::Error::other("randomness unavailable"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn random_six_digit_code() -> laravel::Result<String> {
    const LIMIT: u32 = 1_000_000;
    let upper = (u32::MAX / LIMIT) * LIMIT;
    loop {
        let mut bytes = [0u8; 4];
        getrandom::fill(&mut bytes).map_err(|_| std::io::Error::other("randomness unavailable"))?;
        let value = u32::from_le_bytes(bytes);
        if value < upper {
            return Ok(format!("{:06}", value % LIMIT));
        }
    }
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
