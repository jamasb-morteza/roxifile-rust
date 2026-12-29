use crate::domains::identity::dto::api_tokens::{
    ApiTokenSummary, CreatedApiToken, ResolvedApiToken, validate_scopes, validate_token_name,
};
use crate::models::{ApiPersonalToken, ApiPersonalTokenPolicy, User};
use laravel::auth::Authorizable;
use laravel::model::{create, update};
use laravel::time::{Dates, Timestamp, ToSpan};
use sha2::{Digest, Sha256};

pub(super) fn hash_token(plain: &str) -> String {
    let digest = Sha256::digest(plain.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

pub(super) fn generate_plain_token() -> laravel::Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|_| laravel::abort_with(500, "Random generator failed."))?;
    let mut hex = String::with_capacity(48);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    Ok(format!("rxk_{hex}"))
}

fn map_token(token: ApiPersonalToken) -> laravel::Result<ApiTokenSummary> {
    let scopes: Vec<String> = serde_json::from_value(token.scopes)?;
    Ok(ApiTokenSummary {
        id: token.id.to_string(),
        name: token.name,
        token_prefix: token.token_prefix,
        scopes,
        last_used_at_unix: token.last_used_at.map(|ts| ts.as_second().to_string()),
        expires_at_unix: token.expires_at.map(|ts| ts.as_second().to_string()),
        revoked_at_unix: token.revoked_at.map(|ts| ts.as_second().to_string()),
    })
}

pub(crate) async fn list_api_tokens(user: &User) -> laravel::Result<Vec<ApiTokenSummary>> {
    let tokens = user
        .api_tokens()
        .filter(ApiPersonalToken::access_mode.eq("standard_api"))
        .order_by(ApiPersonalToken::id.desc())
        .get()
        .await?;
    tokens.into_iter().map(map_token).collect()
}

pub(crate) async fn create_api_token(
    user: &User,
    name: &str,
    scopes: Vec<String>,
    expires_in_days: Option<i64>,
) -> laravel::Result<CreatedApiToken> {
    let valid_name = validate_token_name(name)?;
    let valid_scopes = validate_scopes(&scopes)?;
    let expires_at: Option<Timestamp> = match expires_in_days {
        None => None,
        Some(days) if (1..=365).contains(&days) => Some(laravel::now().plus(days.days()).timestamp()),
        Some(_) => return Err(laravel::abort_with(422, "expires_in_days must be between 1 and 365.")),
    };

    let plain_text_token = generate_plain_token()?;
    let token_prefix: String = plain_text_token.chars().take(12).collect();
    let token_hash = hash_token(&plain_text_token);
    let scopes_json = serde_json::to_value(&valid_scopes)?;

    let token = create!(ApiPersonalToken {
        user,
        name: valid_name,
        token_prefix,
        token_hash,
        scopes: scopes_json,
        expires_at,
    })
    .await?;

    Ok(CreatedApiToken {
        token: map_token(token)?,
        plain_text_token,
    })
}

pub(crate) async fn revoke_api_token(user: &User, token_id: i64) -> laravel::Result<()> {
    if token_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid API token identifier."));
    }
    let Some(mut token) = ApiPersonalToken::find(token_id).await? else {
        return Err(laravel::abort_with(404, "API token unavailable."));
    };
    if !user.can(ApiPersonalTokenPolicy::delete, &token).await? {
        return Err(laravel::abort_with(404, "API token unavailable."));
    }
    if token.revoked_at.is_none() {
        update!(token {
            revoked_at: laravel::now(),
        })
        .await?;
    }
    Ok(())
}

pub(crate) async fn resolve_bearer_token(auth_header: Option<&str>) -> laravel::Result<(User, ResolvedApiToken)> {
    let header = auth_header.unwrap_or("").trim();
    let raw_token = header
        .strip_prefix("Bearer ")
        .or_else(|| header.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|t| t.starts_with("rxk_") && t.len() >= 16)
        .ok_or_else(|| laravel::abort_with(401, "Missing or invalid Bearer token."))?;

    let token_hash = hash_token(raw_token);
    let Some(mut token) = ApiPersonalToken::query()
        .filter(ApiPersonalToken::token_hash.eq(token_hash))
        .with(ApiPersonalToken::user)
        .first()
        .await?
    else {
        return Err(laravel::abort_with(401, "Invalid API token."));
    };

    let now = laravel::now().timestamp();
    if token.revoked_at.is_some() || token.expires_at.is_some_and(|exp| exp <= now) || token.user.suspended_at.is_some()
    {
        return Err(laravel::abort_with(401, "API token inactive or account suspended."));
    }

    let scopes: Vec<String> = serde_json::from_value(token.scopes.clone())?;
    let scoped_directory_ids: Vec<i64> = serde_json::from_value(token.scoped_directory_ids.clone()).unwrap_or_default();
    let owner_user = (*token.user).clone();
    let resolved = ResolvedApiToken {
        id: token.id,
        scopes,
        access_mode: token.access_mode.clone(),
        scoped_directory_ids,
        allow_model_training: token.allow_model_training,
        max_uses: token.max_uses,
        use_count: token.use_count,
    };
    update!(token {
        last_used_at: laravel::now(),
    })
    .await?;

    Ok((owner_user, resolved))
}
