use crate::domains::identity::ResolvedApiToken;
use crate::models::User;
use laravel::auth::{Authenticate, RequestGuard, RequireVerifiedEmail};
use laravel::container::singleton;
use laravel::http::{MiddlewareGroup, Next, middleware};
use laravel::prelude::*;

#[derive(Clone, Debug)]
pub struct ApiTokenScopes(Vec<String>);

impl ApiTokenScopes {
    pub fn has(&self, scope: &str) -> bool {
        self.0.iter().any(|s| s == scope)
    }
}

pub fn require_api_scope(request: &Request, required_scope: &str) -> laravel::Result<()> {
    let allowed = request
        .extension::<ApiTokenScopes>()
        .is_some_and(|scopes| scopes.has(required_scope));
    if !allowed {
        return Err(laravel::abort_with(403, "API token lacks required scope."));
    }
    Ok(())
}

pub fn require_ai_mcp_token(request: &Request) -> laravel::Result<ResolvedApiToken> {
    let token = request
        .extension::<ResolvedApiToken>()
        .cloned()
        .ok_or_else(|| laravel::abort_with(401, "Missing API token context."))?;
    if !token.is_ai_or_mcp() {
        return Err(laravel::abort_with(403, "Scoped AI/MCP token required."));
    }
    Ok(token)
}

#[singleton]
pub struct ApiTokens;

impl RequestGuard for ApiTokens {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        let (user, token) = crate::domains::identity::resolve_bearer_token(request.header("authorization")).await?;
        request.extensions_mut().insert(ApiTokenScopes(token.scopes.clone()));
        request.extensions_mut().insert(token);
        Ok(Some(user))
    }
}

#[middleware]
pub async fn require_verified_admin(request: Request, next: Next) -> laravel::Result<Response> {
    let Some(user) = request.user::<User>().await? else {
        return Err(laravel::abort_with(401, "Unauthenticated."));
    };
    if !crate::domains::identity::is_administrator(&user).await? {
        return Err(laravel::abort(403));
    }
    Ok(next.run(request).await)
}

pub fn authenticated() -> MiddlewareGroup {
    MiddlewareGroup::new().with(Authenticate)
}

pub fn verified() -> MiddlewareGroup {
    MiddlewareGroup::new().with(Authenticate).with(RequireVerifiedEmail)
}

pub fn admin() -> MiddlewareGroup {
    MiddlewareGroup::new().with(Authenticate).with(require_verified_admin)
}

pub fn api_bearer() -> MiddlewareGroup {
    MiddlewareGroup::new().with(Authenticate::via::<ApiTokens>())
}
