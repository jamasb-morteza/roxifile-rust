use laravel::http::{Response, StatusCode};
use laravel::inertia::{self, Page, props};

pub async fn show() -> Page {
    inertia::render(
        "Privacy/Index",
        props! {
            "security_txt_url" => "/.well-known/security.txt",
        },
    )
}

pub async fn security_txt() -> Response {
    let raw_origin = laravel::config().app.url.trim().trim_end_matches('/').to_owned();
    let origin = if raw_origin.is_empty() {
        "https://roxifile.app"
    } else {
        raw_origin.as_str()
    };
    let body = format!(
        "Contact: mailto:security@roxifile.app\n\
Expires: 2027-12-31T23:59:59Z\n\
Preferred-Languages: en, fa\n\
Canonical: {origin}/.well-known/security.txt\n\
Policy: {origin}/privacy\n"
    );
    Response::new(body)
        .with_status(StatusCode::OK)
        .with_header("Content-Type", "text/plain; charset=utf-8")
        .with_header("Cache-Control", "public, max-age=3600")
        .with_header("X-Content-Type-Options", "nosniff")
}
