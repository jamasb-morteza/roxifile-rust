use laravel::config::Section;

/// Local operator credentials for the independent Roxi account authorization.
#[derive(Clone, Section)]
pub struct TelegramLogin {
    #[env("TELEGRAM_APP_ID", default = 0)]
    pub api_id: i32,
    #[env("TELEGRAM_API_HASH", default = "")]
    pub api_hash: String,
    #[env("TELEGRAM_ROXI_PHONE", default = "")]
    pub phone: String,
    #[env("TELEGRAM_PROXY_URL", default = "socks5://127.0.0.1:2080")]
    pub proxy_url: String,
}
