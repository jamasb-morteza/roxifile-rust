use serde::Serialize;

pub const ALLOWED_SCOPES: [&str; 9] = [
    "files:read",
    "files:write",
    "search:read",
    "transfers:read",
    "sharing:read",
    "workspaces:read",
    "webhooks:write",
    "sync:read",
    "tts:synthesize",
];

#[derive(Clone, Debug, Serialize)]
pub struct ApiTokenSummary {
    pub id: String,
    pub name: String,
    pub token_prefix: String,
    pub scopes: Vec<String>,
    pub last_used_at_unix: Option<String>,
    pub expires_at_unix: Option<String>,
    pub revoked_at_unix: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct CreatedApiToken {
    pub token: ApiTokenSummary,
    pub plain_text_token: String,
}

pub fn validate_token_name(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid API token name."));
    }
    Ok(trimmed.to_owned())
}

pub fn validate_scopes(raw: &[String]) -> laravel::Result<Vec<String>> {
    if raw.is_empty() || raw.len() > ALLOWED_SCOPES.len() {
        return Err(laravel::abort_with(422, "Provide valid API token scopes."));
    }
    let mut out = Vec::with_capacity(raw.len());
    for scope in raw {
        let s = scope.trim();
        if !ALLOWED_SCOPES.contains(&s) {
            return Err(laravel::abort_with(422, format!("Unsupported API scope: {s}")));
        }
        if !out.iter().any(|existing: &String| existing == s) {
            out.push(s.to_owned());
        }
    }
    Ok(out)
}
