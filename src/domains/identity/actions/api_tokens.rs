use crate::domains::identity;
use crate::domains::identity::dto::api_tokens::{
    ApiTokenSummary, CreatedApiToken, validate_scopes, validate_token_name,
};
use crate::models::User;
use laravel::db;
use sha2::{Digest, Sha256};

fn hash_token(plain: &str) -> String {
    let digest = Sha256::digest(plain.as_bytes());
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn generate_plain_token() -> laravel::Result<String> {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).map_err(|_| laravel::abort_with(500, "Random generator failed."))?;
    let mut hex = String::with_capacity(48);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    Ok(format!("rxk_{hex}"))
}

fn map_token(row: &laravel::db::AnyRow) -> laravel::Result<ApiTokenSummary> {
    let scopes_json: String = row.try_get("scopes")?;
    let scopes: Vec<String> = serde_json::from_str(&scopes_json)?;
    Ok(ApiTokenSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        name: row.try_get("name")?,
        token_prefix: row.try_get("token_prefix")?,
        scopes,
        last_used_at_unix: row.try_get("last_used_at_unix")?,
        expires_at_unix: row.try_get("expires_at_unix")?,
        revoked_at_unix: row.try_get("revoked_at_unix")?,
    })
}

pub(crate) async fn list_api_tokens(user: &User) -> laravel::Result<Vec<ApiTokenSummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT id, name, token_prefix, scopes::text AS scopes,
            extract(epoch from last_used_at)::bigint::text AS last_used_at_unix,
            extract(epoch from expires_at)::bigint::text AS expires_at_unix,
            extract(epoch from revoked_at)::bigint::text AS revoked_at_unix
         FROM api_personal_tokens
         WHERE user_id = {owner}
         ORDER BY id DESC"
    )
    .select()
    .await?;
    rows.iter().map(map_token).collect()
}

pub(crate) async fn create_api_token(
    user: &User,
    name: &str,
    scopes: Vec<String>,
    expires_in_days: Option<i64>,
) -> laravel::Result<CreatedApiToken> {
    let owner = identity::owner(user)?;
    let valid_name = validate_token_name(name)?;
    let valid_scopes = validate_scopes(&scopes)?;
    let expires_seconds = match expires_in_days {
        None => None,
        Some(days) if (1..=365).contains(&days) => Some(days * 86_400),
        Some(_) => return Err(laravel::abort_with(422, "expires_in_days must be between 1 and 365.")),
    };

    let plain_text_token = generate_plain_token()?;
    let token_prefix: String = plain_text_token.chars().take(12).collect();
    let token_hash = hash_token(&plain_text_token);
    let scopes_json = serde_json::to_string(&valid_scopes)?;

    let row = db::query!(
        "INSERT INTO api_personal_tokens (user_id, name, token_prefix, token_hash, scopes, expires_at)
         VALUES (
            {owner}, {valid_name}, {token_prefix}, {token_hash}, CAST({scopes_json} AS jsonb),
            CASE WHEN {expires_seconds}::bigint IS NULL THEN NULL ELSE clock_timestamp() + ({expires_seconds}::bigint * interval '1 second') END
         )
         RETURNING id, name, token_prefix, scopes::text AS scopes,
            extract(epoch from last_used_at)::bigint::text AS last_used_at_unix,
            extract(epoch from expires_at)::bigint::text AS expires_at_unix,
            extract(epoch from revoked_at)::bigint::text AS revoked_at_unix"
    )
    .insert_returning()
    .await?
    .ok_or_else(|| laravel::abort_with(500, "API token creation failed."))?;

    Ok(CreatedApiToken {
        token: map_token(&row)?,
        plain_text_token,
    })
}

pub(crate) async fn revoke_api_token(user: &User, token_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if token_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid API token identifier."));
    }
    let updated = db::query!(
        "UPDATE api_personal_tokens
         SET revoked_at = COALESCE(revoked_at, clock_timestamp())
         WHERE id = {token_id} AND user_id = {owner}"
    )
    .update()
    .await?;
    if updated == 0 {
        return Err(laravel::abort_with(404, "API token unavailable."));
    }
    Ok(())
}

pub(crate) async fn authenticate_bearer_token(
    auth_header: Option<&str>,
    required_scope: &str,
) -> laravel::Result<User> {
    let header = auth_header.unwrap_or("").trim();
    let raw_token = header
        .strip_prefix("Bearer ")
        .or_else(|| header.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|t| t.starts_with("rxk_") && t.len() >= 16)
        .ok_or_else(|| laravel::abort_with(401, "Missing or invalid Bearer token."))?;

    let token_hash = hash_token(raw_token);
    let row = db::query!(
        "SELECT t.id AS token_id, t.user_id, t.scopes::text AS scopes, t.revoked_at IS NOT NULL AS revoked,
            (t.expires_at IS NOT NULL AND t.expires_at <= clock_timestamp()) AS expired,
            u.suspended_at IS NOT NULL AS suspended
         FROM api_personal_tokens t
         JOIN users u ON u.id = t.user_id
         WHERE t.token_hash = {token_hash}
         LIMIT 1"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(401, "Invalid API token."))?;

    if row.try_get::<bool>("revoked")? || row.try_get::<bool>("expired")? || row.try_get::<bool>("suspended")? {
        return Err(laravel::abort_with(401, "API token inactive or account suspended."));
    }

    let scopes: Vec<String> = serde_json::from_str(&row.try_get::<String>("scopes")?)?;
    if !scopes.iter().any(|s| s == required_scope) {
        return Err(laravel::abort_with(403, "API token lacks required scope."));
    }

    let token_id: i64 = row.try_get("token_id")?;
    let user_id: i64 = row.try_get("user_id")?;
    db::query!("UPDATE api_personal_tokens SET last_used_at = clock_timestamp() WHERE id = {token_id}")
        .update()
        .await?;

    let uid = u64::try_from(user_id)?;
    User::find(uid)
        .await?
        .ok_or_else(|| laravel::abort_with(401, "Account unavailable."))
}
