use laravel::config::Section;

#[derive(Debug, Clone, Section)]
pub struct Sentry {
    #[env("SENTRY_DSN")]
    pub dsn: Option<String>,
}

#[derive(Debug, Clone, Section)]
pub struct GoogleOneTapConfig {
    #[env("GOOGLE_JWKS_URL", default = "https://www.googleapis.com/oauth2/v3/certs")]
    pub jwks_url: String,
}
