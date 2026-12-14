mod handle_inertia_requests;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use handle_inertia_requests::HandleInertiaRequests;

fn valid_correlation_id(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 64
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return None;
    }
    Some(trimmed)
}

fn generate_correlation_id() -> String {
    let mut bytes = [0u8; 16];
    let _ = getrandom::fill(&mut bytes);
    let mut hex = String::with_capacity(32);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

#[middleware]
pub async fn request_correlation_id(request: Request, next: Next) -> Response {
    let request_id = request
        .header("x-request-id")
        .and_then(valid_correlation_id)
        .map(str::to_owned)
        .unwrap_or_else(generate_correlation_id);
    laravel::context::add("request_id", request_id.clone());
    let response = next.run(request).await;
    let status = response.status().as_u16();
    let error_class = crate::observability::correlation::record_http_status(status).map(|c| c.as_str());
    tracing::info!(
        request_id = %request_id,
        status,
        error_class = error_class.unwrap_or("none"),
        "HTTP request correlated"
    );
    response.with_header("x-request-id", &request_id)
}

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}

pub mod recent_password;
