use laravel::http::{Next, Request, Response, middleware};

fn permitted(environment: &str, secure: bool) -> bool {
    secure || matches!(environment, "local" | "testing")
}

#[middleware]
pub async fn require_mesh_https(request: Request, next: Next) -> laravel::Result<Response> {
    if !permitted(laravel::config().app.env.as_str(), request.is_secure()) {
        return Err(laravel::abort_with(403, "Mesh Control Plane requires HTTPS."));
    }
    Ok(next.run(request).await)
}

#[cfg(test)]
mod tests {
    use super::permitted;
    #[test]
    fn only_development_and_test_allow_plain_http() {
        for env in ["production", "staging", "preview", "unknown"] {
            assert!(!permitted(env, false));
            assert!(permitted(env, true));
        }
        assert!(permitted("local", false));
        assert!(permitted("testing", false));
    }
}
