use super::super::services::totp as svc;
use super::administrators::record_audit_event;
use crate::models::{AccountTotpFactor, User};
use laravel::db;
use laravel::hash::Password;
use laravel::model::{row, update};
use laravel::time::Timestamp;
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
    laravel::now().timestamp().as_second()
}

fn parse_hashes(value: &serde_json::Value) -> Vec<String> {
    serde_json::from_value::<Vec<String>>(value.clone()).unwrap_or_default()
}

pub(crate) async fn status(user: &User) -> laravel::Result<TotpStatusSummary> {
    let Some(factor) = AccountTotpFactor::find(user.id).await? else {
        return Ok(TotpStatusSummary {
            enabled: false,
            pending: false,
            recovery_codes_remaining: 0,
        });
    };

    let confirmed = factor.confirmed_at.is_some();
    let hashes = parse_hashes(&factor.recovery_hashes);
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
    let existing_confirmed = AccountTotpFactor::query()
        .filter(AccountTotpFactor::user_id.eq(user.id) & AccountTotpFactor::confirmed_at.is_not_null())
        .exists()
        .await?;
    if existing_confirmed {
        return Err(laravel::abort_with(
            409,
            "Disable existing two-factor authentication before enrolling a new secret.",
        ));
    }

    let secret_base32 = svc::generate_secret_base32()?;
    let otpauth_uri = svc::build_otpauth_uri("RoxiFile", &user.email, &secret_base32);

    AccountTotpFactor::upsert(
        row!([AccountTotpFactor {
            user_id: user.id,
            secret_base32: &secret_base32,
            confirmed_at: None::<Timestamp>,
            last_used_step: None::<i64>,
            recovery_hashes: serde_json::json!([]),
        }]),
        [AccountTotpFactor::user_id],
        (
            AccountTotpFactor::secret_base32,
            AccountTotpFactor::confirmed_at,
            AccountTotpFactor::last_used_step,
            AccountTotpFactor::recovery_hashes,
        ),
    )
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
    let hashed_json = serde_json::to_value(&hashed)?;
    let now = current_unix_secs();

    db::transaction(async |_| {
        let Some(mut factor) = AccountTotpFactor::query()
            .filter(AccountTotpFactor::user_id.eq(user.id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(laravel::abort_with(404, "Start two-factor setup before confirming."));
        };

        if factor.confirmed_at.is_some() {
            return Err(laravel::abort_with(409, "Two-factor authentication is already active."));
        }
        let Some(step) = svc::verify_totp_code(&factor.secret_base32, code, now, factor.last_used_step) else {
            return Err(laravel::abort_with(422, "Invalid two-factor verification code."));
        };

        update!(factor {
            confirmed_at: laravel::now(),
            last_used_step: step,
            recovery_hashes: hashed_json,
        })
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
    let uid = u64::try_from(owner)?;
    let now = current_unix_secs();
    db::transaction(async |_| {
        let Some(mut factor) = AccountTotpFactor::query()
            .filter(AccountTotpFactor::user_id.eq(uid))
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(laravel::abort_with(404, "Two-factor authentication is not enabled."));
        };

        if factor.confirmed_at.is_none() {
            return Err(laravel::abort_with(404, "Two-factor authentication is not confirmed."));
        }
        let mut hashes = parse_hashes(&factor.recovery_hashes);

        if let Some(step) = svc::verify_totp_code(&factor.secret_base32, code, now, factor.last_used_step) {
            update!(factor { last_used_step: step }).await?;
            return Ok(("totp", hashes.len()));
        }

        let target_hash = svc::hash_recovery_code(code);
        if let Some(pos) = hashes.iter().position(|h| h == &target_hash) {
            hashes.remove(pos);
            let remaining = hashes.len();
            let updated_json = serde_json::to_value(&hashes)?;
            update!(factor {
                recovery_hashes: updated_json,
            })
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
    let uid = u64::try_from(user_id)?;
    AccountTotpFactor::query()
        .filter(AccountTotpFactor::user_id.eq(uid) & AccountTotpFactor::confirmed_at.is_not_null())
        .exists()
        .await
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
    AccountTotpFactor::query()
        .filter(AccountTotpFactor::user_id.eq(user.id))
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
