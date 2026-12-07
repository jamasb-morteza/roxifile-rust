use super::super::services::totp as svc;
use super::administrators::record_audit_event;
use crate::models::User;
use laravel::db;
use laravel::hash::Password;
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct TotpStatusSummary {
    pub enabled: bool,
    pub pending: bool,
    pub recovery_codes_remaining: usize,
}

#[derive(Clone, Debug, Serialize)]
pub struct TotpSetupSummary {
    pub secret_base32: String,
    pub otpauth_uri: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct TotpConfirmSummary {
    pub enabled: bool,
    pub recovery_codes: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct TotpVerifySummary {
    pub verified: bool,
    pub method: String,
    pub recovery_codes_remaining: usize,
}

fn current_unix_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn parse_hashes(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

pub(crate) async fn status(user: &User) -> laravel::Result<TotpStatusSummary> {
    let owner = i64::try_from(user.id)?;
    let Some(row) = db::query!(
        "SELECT confirmed_at IS NOT NULL AS confirmed, recovery_hashes::text AS hashes
         FROM account_totp_factors
         WHERE user_id = {owner}
         LIMIT 1"
    )
    .select_one()
    .await?
    else {
        return Ok(TotpStatusSummary {
            enabled: false,
            pending: false,
            recovery_codes_remaining: 0,
        });
    };

    let confirmed: bool = row.try_get("confirmed")?;
    let hashes_raw: String = row.try_get("hashes")?;
    let hashes = parse_hashes(&hashes_raw);
    Ok(TotpStatusSummary {
        enabled: confirmed,
        pending: !confirmed,
        recovery_codes_remaining: if confirmed { hashes.len() } else { 0 },
    })
}

pub(crate) async fn setup(user: &User, current_password: &Password) -> laravel::Result<TotpSetupSummary> {
    if !laravel::hash::check(current_password, &user.password).await {
        return Err(laravel::abort_with(403, "Current password does not match."));
    }
    let owner = i64::try_from(user.id)?;
    let existing_confirmed = db::query!(
        "SELECT EXISTS(SELECT 1 FROM account_totp_factors WHERE user_id = {owner} AND confirmed_at IS NOT NULL)"
    )
    .scalar::<bool>()
    .await?;
    if existing_confirmed == Some(true) {
        return Err(laravel::abort_with(
            409,
            "Disable existing two-factor authentication before enrolling a new secret.",
        ));
    }

    let secret_base32 = svc::generate_secret_base32()?;
    let otpauth_uri = svc::build_otpauth_uri("RoxiFile", &user.email, &secret_base32);

    db::query!(
        "INSERT INTO account_totp_factors (user_id, secret_base32, confirmed_at, last_used_step, recovery_hashes)
         VALUES ({owner}, {secret_base32}, NULL, NULL, '[]'::jsonb)
         ON CONFLICT (user_id) DO UPDATE
         SET secret_base32 = EXCLUDED.secret_base32,
             confirmed_at = NULL,
             last_used_step = NULL,
             recovery_hashes = '[]'::jsonb,
             updated_at = clock_timestamp()"
    )
    .insert()
    .await?;

    Ok(TotpSetupSummary {
        secret_base32,
        otpauth_uri,
    })
}

pub(crate) async fn confirm(user: &User, code: &str) -> laravel::Result<TotpConfirmSummary> {
    let owner = i64::try_from(user.id)?;
    let recovery_codes = svc::generate_recovery_codes()?;
    let hashed: Vec<String> = recovery_codes.iter().map(|c| svc::hash_recovery_code(c)).collect();
    let hashed_json = serde_json::to_string(&hashed)?;
    let now = current_unix_secs();

    db::transaction(async |_| {
        let Some(row) = db::query!(
            "SELECT secret_base32, confirmed_at IS NOT NULL AS confirmed, last_used_step
             FROM account_totp_factors
             WHERE user_id = {owner}
             LIMIT 1
             FOR UPDATE"
        )
        .select_one()
        .await?
        else {
            return Err(laravel::abort_with(404, "Start two-factor setup before confirming."));
        };

        if row.try_get::<bool>("confirmed")? {
            return Err(laravel::abort_with(409, "Two-factor authentication is already active."));
        }
        let secret: String = row.try_get("secret_base32")?;
        let last_step: Option<i64> = row.try_get("last_used_step")?;
        let Some(step) = svc::verify_totp_code(&secret, code, now, last_step) else {
            return Err(laravel::abort_with(422, "Invalid two-factor verification code."));
        };

        db::query!(
            "UPDATE account_totp_factors
             SET confirmed_at = clock_timestamp(),
                 last_used_step = {step},
                 recovery_hashes = {hashed_json}::jsonb,
                 updated_at = clock_timestamp()
             WHERE user_id = {owner}"
        )
        .update()
        .await?;

        record_audit_event(
            Some(owner),
            Some(owner),
            "totp_enabled",
            "Enabled TOTP two-factor authentication",
            serde_json::json!({ "recovery_codes_count": recovery_codes.len() }),
        )
        .await?;

        Ok(())
    })
    .await?;

    Ok(TotpConfirmSummary {
        enabled: true,
        recovery_codes,
    })
}

async fn consume_factor_code(owner: i64, code: &str) -> laravel::Result<(&'static str, usize)> {
    let now = current_unix_secs();
    db::transaction(async |_| {
        let Some(row) = db::query!(
            "SELECT secret_base32, confirmed_at IS NOT NULL AS confirmed, last_used_step, recovery_hashes::text AS hashes
             FROM account_totp_factors
             WHERE user_id = {owner}
             LIMIT 1
             FOR UPDATE"
        )
        .select_one()
        .await?
        else {
            return Err(laravel::abort_with(404, "Two-factor authentication is not enabled."));
        };

        if !row.try_get::<bool>("confirmed")? {
            return Err(laravel::abort_with(404, "Two-factor authentication is not confirmed."));
        }
        let secret: String = row.try_get("secret_base32")?;
        let last_step: Option<i64> = row.try_get("last_used_step")?;
        let mut hashes = parse_hashes(&row.try_get::<String>("hashes")?);

        if let Some(step) = svc::verify_totp_code(&secret, code, now, last_step) {
            db::query!(
                "UPDATE account_totp_factors
                 SET last_used_step = {step}, updated_at = clock_timestamp()
                 WHERE user_id = {owner}"
            )
            .update()
            .await?;
            return Ok(("totp", hashes.len()));
        }

        let target_hash = svc::hash_recovery_code(code);
        if let Some(pos) = hashes.iter().position(|h| h == &target_hash) {
            hashes.remove(pos);
            let remaining = hashes.len();
            let updated_json = serde_json::to_string(&hashes)?;
            db::query!(
                "UPDATE account_totp_factors
                 SET recovery_hashes = {updated_json}::jsonb, updated_at = clock_timestamp()
                 WHERE user_id = {owner}"
            )
            .update()
            .await?;
            return Ok(("recovery", remaining));
        }

        Err(laravel::abort_with(422, "Invalid two-factor or recovery code."))
    })
    .await
}

pub(crate) async fn verify(user: &User, code: &str) -> laravel::Result<TotpVerifySummary> {
    let owner = i64::try_from(user.id)?;
    let (method, remaining) = consume_factor_code(owner, code).await?;
    Ok(TotpVerifySummary {
        verified: true,
        method: method.to_owned(),
        recovery_codes_remaining: remaining,
    })
}

pub(crate) async fn is_enabled_for_user(user_id: i64) -> laravel::Result<bool> {
    Ok(db::query!(
        "SELECT EXISTS(SELECT 1 FROM account_totp_factors WHERE user_id = {user_id} AND confirmed_at IS NOT NULL)"
    )
    .scalar::<bool>()
    .await?
        == Some(true))
}

pub(crate) async fn verify_for_user_id(user_id: i64, code: &str) -> laravel::Result<()> {
    let _ = consume_factor_code(user_id, code).await?;
    Ok(())
}

pub(crate) async fn disable(user: &User, current_password: &Password, code: &str) -> laravel::Result<()> {
    if !laravel::hash::check(current_password, &user.password).await {
        return Err(laravel::abort_with(403, "Current password does not match."));
    }
    let owner = i64::try_from(user.id)?;
    let _ = consume_factor_code(owner, code).await?;
    db::query!("DELETE FROM account_totp_factors WHERE user_id = {owner}")
        .delete()
        .await?;
    record_audit_event(
        Some(owner),
        Some(owner),
        "totp_disabled",
        "Disabled TOTP two-factor authentication",
        serde_json::json!({}),
    )
    .await?;
    Ok(())
}
