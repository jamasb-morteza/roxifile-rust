use laravel::http::client::Client;
use laravel::time::ToSpan;

pub(crate) fn json_client(target_url: &str) -> Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = Client::new().timeout(10.seconds());
    if let Ok(parsed) = url::Url::parse(target_url)
        && matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "::1" | "[::1]"))
    {
        return client.configure_transport(|transport| transport.no_proxy());
    }
    client
}
