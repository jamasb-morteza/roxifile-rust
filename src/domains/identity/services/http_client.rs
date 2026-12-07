use std::time::Duration;

pub(crate) fn json_client(target_url: &str) -> Result<reqwest::Client, reqwest::Error> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let mut builder = reqwest::Client::builder().timeout(Duration::from_secs(10));
    if let Ok(parsed) = url::Url::parse(target_url)
        && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "::1" | "[::1]"))
    {
        builder = builder.no_proxy();
    }
    builder.build()
}
