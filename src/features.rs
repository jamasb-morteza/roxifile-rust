use laravel::feature::flag;

use crate::domains::identity::models::user::User;

#[flag(name = "music-aware-adaptive")]
pub fn music_aware_adaptive(_user: &User) -> bool {
    crate::config::TusProtocol::from_env(laravel::config().env()).music_aware_adaptive
}

#[flag(name = "managed-telegram-transfers")]
pub fn managed_telegram_transfers(_user: &User) -> bool {
    cfg!(feature = "grammers-client") && std::env::var("ROXIFILE_MANAGED_TRANSFERS").is_ok_and(|value| value == "true")
}
