use crate::config::GoogleOneTapConfig;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use ring::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::RwLock;

const JWKS_CACHE_TTL: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone)]
pub(crate) struct VerifiedGoogleIdentity {
    pub subject: String,
    pub email: String,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct JwkKey {
    pub kid: String,
    pub kty: String,
    pub n: String,
    pub e: String,
    #[serde(default)]
    pub alg: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(crate) struct JwksDocument {
    pub keys: Vec<JwkKey>,
}

#[derive(Deserialize)]
struct JwtHeader {
    alg: String,
    #[serde(default)]
    kid: Option<String>,
}

#[derive(Deserialize)]
struct GoogleClaims {
    iss: String,
    aud: String,
    sub: String,
    #[serde(default)]
    email: Option<String>,
    #[serde(default)]
    email_verified: Option<bool>,
    #[serde(default)]
    name: Option<String>,
    exp: i64,
    iat: i64,
}

static JWKS_CACHE: OnceLock<RwLock<HashMap<String, (Instant, JwksDocument)>>> = OnceLock::new();

fn cache() -> &'static RwLock<HashMap<String, (Instant, JwksDocument)>> {
    JWKS_CACHE.get_or_init(|| RwLock::new(HashMap::new()))
}

enum VerifyError {
    MissingKeyId,
    Invalid(laravel::Error),
}

pub(crate) async fn verify_google_id_token(
    credential: &str,
    expected_client_id: &str,
) -> laravel::Result<VerifiedGoogleIdentity> {
    let jwks_url = laravel::config()
        .get::<GoogleOneTapConfig>()
        .map(|cfg| cfg.jwks_url.clone())
        .unwrap_or_else(|| "https://www.googleapis.com/oauth2/v3/certs".to_owned());
    let now_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| laravel::abort_with(500, "System clock error."))?
        .as_secs() as i64;

    if let Some(doc) = cached_jwks(&jwks_url).await {
        match verify_inner(credential, expected_client_id, &doc, now_unix) {
            Ok(identity) => return Ok(identity),
            Err(VerifyError::Invalid(err)) => return Err(err),
            Err(VerifyError::MissingKeyId) => {}
        }
    }

    let fresh = fetch_jwks(&jwks_url).await?;
    {
        let mut guard = cache().write().await;
        guard.insert(jwks_url, (Instant::now(), fresh.clone()));
    }

    match verify_inner(credential, expected_client_id, &fresh, now_unix) {
        Ok(identity) => Ok(identity),
        Err(VerifyError::Invalid(err)) => Err(err),
        Err(VerifyError::MissingKeyId) => Err(laravel::abort_with(403, "Google authentication could not be verified.")),
    }
}

fn verify_inner(
    credential: &str,
    expected_client_id: &str,
    jwks: &JwksDocument,
    now_unix: i64,
) -> Result<VerifiedGoogleIdentity, VerifyError> {
    let parts: Vec<&str> = credential.trim().split('.').collect();
    if parts.len() != 3 || parts.iter().any(|p| p.is_empty()) {
        return Err(VerifyError::Invalid(laravel::abort_with(
            403,
            "Google ID token format is invalid.",
        )));
    }
    let header_bytes = URL_SAFE_NO_PAD
        .decode(parts[0])
        .map_err(|_| VerifyError::Invalid(laravel::abort_with(403, "Google ID token header is invalid.")))?;
    let header: JwtHeader = serde_json::from_slice(&header_bytes)
        .map_err(|_| VerifyError::Invalid(laravel::abort_with(403, "Google ID token header is malformed.")))?;

    if header.alg != "RS256" {
        return Err(VerifyError::Invalid(laravel::abort_with(
            403,
            "Google ID token algorithm is unsupported.",
        )));
    }
    let kid = header
        .kid
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| VerifyError::Invalid(laravel::abort_with(403, "Google ID token key identifier is missing.")))?;

    let jwk = jwks
        .keys
        .iter()
        .find(|key| key.kid == kid && key.kty == "RSA" && key.alg.as_deref().is_none_or(|alg| alg == "RS256"))
        .ok_or(VerifyError::MissingKeyId)?;

    let n_bytes = URL_SAFE_NO_PAD
        .decode(&jwk.n)
        .map_err(|_| VerifyError::Invalid(laravel::abort_with(403, "Google signing key modulus is invalid.")))?;
    let e_bytes = URL_SAFE_NO_PAD
        .decode(&jwk.e)
        .map_err(|_| VerifyError::Invalid(laravel::abort_with(403, "Google signing key exponent is invalid.")))?;
    let signature_bytes = URL_SAFE_NO_PAD
        .decode(parts[2])
        .map_err(|_| VerifyError::Invalid(laravel::abort_with(403, "Google ID token signature is invalid.")))?;

    let signing_input = format!("{}.{}", parts[0], parts[1]);
    let public_key = RsaPublicKeyComponents {
        n: &n_bytes,
        e: &e_bytes,
    };
    public_key
        .verify(&RSA_PKCS1_2048_8192_SHA256, signing_input.as_bytes(), &signature_bytes)
        .map_err(|_| {
            VerifyError::Invalid(laravel::abort_with(
                403,
                "Google ID token signature verification failed.",
            ))
        })?;

    let payload_bytes = URL_SAFE_NO_PAD
        .decode(parts[1])
        .map_err(|_| VerifyError::Invalid(laravel::abort_with(403, "Google ID token payload is invalid.")))?;
    let claims: GoogleClaims = serde_json::from_slice(&payload_bytes)
        .map_err(|_| VerifyError::Invalid(laravel::abort_with(403, "Google ID token claims are malformed.")))?;

    if claims.iss != "https://accounts.google.com" && claims.iss != "accounts.google.com" {
        return Err(VerifyError::Invalid(laravel::abort_with(
            403,
            "Google ID token issuer is invalid.",
        )));
    }
    if expected_client_id.trim().is_empty() || claims.aud != expected_client_id.trim() {
        return Err(VerifyError::Invalid(laravel::abort_with(
            403,
            "Google ID token audience does not match.",
        )));
    }
    if claims.exp <= now_unix || claims.iat > now_unix + 300 {
        return Err(VerifyError::Invalid(laravel::abort_with(
            403,
            "Google ID token has expired.",
        )));
    }
    if claims.email_verified != Some(true) {
        return Err(VerifyError::Invalid(laravel::abort_with(
            403,
            "Google email is not verified.",
        )));
    }

    let subject = claims.sub.trim().to_owned();
    let email = claims
        .email
        .as_deref()
        .map(|value| value.trim().to_ascii_lowercase())
        .unwrap_or_default();
    if subject.is_empty() || subject.len() > 255 || email.is_empty() || email.len() > 255 || !email.contains('@') {
        return Err(VerifyError::Invalid(laravel::abort_with(
            403,
            "Google identity is invalid.",
        )));
    }

    let name = claims
        .name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| value.chars().take(255).collect());

    Ok(VerifiedGoogleIdentity { subject, email, name })
}

async fn cached_jwks(jwks_url: &str) -> Option<JwksDocument> {
    let guard = cache().read().await;
    let (fetched_at, doc) = guard.get(jwks_url)?;
    (fetched_at.elapsed() < JWKS_CACHE_TTL).then(|| doc.clone())
}

async fn fetch_jwks(jwks_url: &str) -> laravel::Result<JwksDocument> {
    let client = super::http_client::json_client(jwks_url)
        .map_err(|_| laravel::abort_with(502, "Failed to initialize HTTP client for Google verification."))?;
    let response = client
        .get(jwks_url)
        .send()
        .await
        .map_err(|_| laravel::abort_with(502, "Failed to reach Google verification keys endpoint."))?;
    if !response.status().is_success() {
        return Err(laravel::abort_with(
            502,
            "Google verification keys endpoint returned an error.",
        ));
    }
    let body = response
        .bytes()
        .await
        .map_err(|_| laravel::abort_with(502, "Failed to read Google verification keys response."))?;
    serde_json::from_slice(&body)
        .map_err(|_| laravel::abort_with(502, "Google verification keys response is malformed."))
}
