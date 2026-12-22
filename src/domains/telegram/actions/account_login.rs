use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use laravel::db;
use ring::hmac;

use crate::domains::telegram::{dto::connections::PhoneLoginIntent, services::browser_auth::valid_phone_format};

// Only the phone returned by Telegram's authenticated get_me can establish this tag.
pub(super) fn phone_tag(phone: &str) -> laravel::Result<String> {
    let digits = phone.strip_prefix('+').unwrap_or(phone);
    if digits.starts_with('0') || !valid_phone_format(&format!("+{digits}")) {
        return Err(laravel::abort_with(422, "Invalid Telegram phone number."));
    }
    let config = laravel::config();
    let secret = config
        .app
        .key
        .as_deref()
        .filter(|k| !k.is_empty())
        .ok_or_else(|| laravel::abort(503))?;
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let mut mac = hmac::Context::with_key(&key);
    mac.update(b"roxifile:telegram:verified-phone:v1:");
    mac.update(digits.as_bytes());
    Ok(URL_SAFE_NO_PAD.encode(mac.sign().as_ref()))
}

pub(crate) async fn check_phone(owner: i64, id: i64, phone: &str, intent: PhoneLoginIntent) -> laravel::Result<()> {
    let tag = phone_tag(phone)?;
    if let PhoneLoginIntent::ChangeAccount(previous) = intent {
        require_replaceable(owner, id, previous).await?;
    }
    check_target(owner, id, Some(tag), intent).await
}

pub(crate) async fn check_qr(owner: i64, id: i64) -> laravel::Result<()> {
    check_target(owner, id, None, PhoneLoginIntent::SignIn).await
}

async fn check_target(owner: i64, id: i64, tag: Option<String>, intent: PhoneLoginIntent) -> laravel::Result<()> {
    let (expected, changing) = match intent {
        PhoneLoginIntent::SignIn => (None, false),
        PhoneLoginIntent::ConfirmOriginal(account) => (Some(account), false),
        PhoneLoginIntent::ChangeAccount(account) => (Some(account), true),
    };
    // A legacy confirmation is tied to the displayed ID. Only Telegram can verify the resulting identity.
    let allowed = db::query!(
        "SELECT (CAST({expected} AS bigint) IS NULL OR s.telegram_account_id IS NOT DISTINCT FROM {expected})
            AND (CAST({tag} AS text) IS NULL OR s.telegram_account_id IS NULL OR {changing}
                 OR s.verified_phone_tag IS NOT DISTINCT FROM {tag}
                 OR (s.verified_phone_tag IS NULL AND s.telegram_account_id IS NOT DISTINCT FROM {expected}))
            AND NOT EXISTS (
                SELECT 1 FROM telegram_sessions other
                WHERE other.user_id = s.user_id AND other.id <> s.id AND (
                    (other.state = 'authorized'
                     AND (other.verified_phone_tag = {tag}
                          OR (NOT {changing} AND other.telegram_account_id = s.telegram_account_id)))
                    OR (NOT {changing} AND s.telegram_account_id IS NOT NULL
                        AND other.verified_phone_tag = {tag}
                        AND other.telegram_account_id <> s.telegram_account_id)
                )
            )
         FROM telegram_sessions s
         WHERE s.id={id} AND s.user_id={owner} AND s.kind='personal'
           AND s.state='pending' AND s.invalid_session_at IS NULL"
    )
    .scalar::<bool>()
    .await?;
    if allowed != Some(true) {
        let message = if tag.is_some() {
            "No code was requested. Use Telegram QR sign-in or change the account on this connection."
        } else {
            "This connection belongs to a different Telegram account. Choose Change account."
        };
        return Err(laravel::abort_with(409, message));
    }
    Ok(())
}

// Called before starting a fresh QR challenge and again under the session lock at approval.
// An empty Saved Messages placeholder has no recipient or history of its own.
pub(crate) async fn require_replaceable(owner: i64, id: i64, previous: i64) -> laravel::Result<()> {
    let eligible = db::query!(
        "SELECT kind='personal' AND state='pending' AND telegram_account_id IS NOT DISTINCT FROM {previous}
            AND invalid_session_at IS NULL AND protected_upload_mode IS NULL AND NOT shared_enabled AND destination_kind='saved_messages'
         FROM telegram_sessions WHERE id={id} AND user_id={owner} FOR UPDATE"
    ).scalar::<bool>().await?.ok_or_else(|| laravel::abort(404))?;
    let service_id = laravel::config()
        .section::<crate::config::TelegramSystemMessaging>()
        .admin_session_id;
    if !eligible || service_id == id {
        return Err(change_blocked());
    }
    let attached = db::query!(
        "SELECT EXISTS (
            SELECT 1 FROM telegram_drives WHERE session_id={id} AND destination_kind<>'saved_messages'
            UNION ALL SELECT 1 FROM telegram_upload_bindings WHERE session_id={id}
            UNION ALL SELECT 1 FROM telegram_chat_documents WHERE session_id={id}
            UNION ALL SELECT 1 FROM media_chats WHERE session_id={id}
            UNION ALL SELECT 1 FROM telegram_connection_grants WHERE session_id={id} AND revoked_at IS NULL
            UNION ALL SELECT 1 FROM telegram_connection_invites WHERE session_id={id} AND revoked_at IS NULL
            UNION ALL SELECT 1 FROM managed_telegram_accounts WHERE session_id={id}
            UNION ALL SELECT 1 FROM managed_telegram_drives WHERE service_session_id={id}
            UNION ALL SELECT 1 FROM managed_telegram_pairings WHERE service_session_id={id}
            UNION ALL SELECT 1 FROM protection_vault_envelopes WHERE connection_id={id}
            UNION ALL SELECT 1 FROM storage_provider_preferences WHERE default_telegram_session_id={id}
            UNION ALL SELECT 1 FROM mesh_mobile_backup_policies WHERE destination_telegram_session_id={id}
            UNION ALL SELECT 1 FROM storage_pool_members WHERE telegram_session_id={id}
            UNION ALL SELECT 1 FROM app_telegram_messaging_settings WHERE admin_telegram_session_id={id}
            UNION ALL SELECT 1 FROM telegram_system_messages WHERE admin_telegram_session_id={id}
        )"
    )
    .scalar::<bool>()
    .await?;
    if attached != Some(false) {
        return Err(change_blocked());
    }
    Ok(())
}

fn change_blocked() -> laravel::Error {
    laravel::abort_with(
        409,
        "This connection has account-specific data or settings. Use a separate connection to keep them intact.",
    )
    .with_header("X-Roxi-Telegram-Login", "separate-connection")
    .with_header("Cache-Control", "private, no-store")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domains::telegram::actions::registry::{self, ConnectionKind};
    use crate::models::User;

    #[laravel::test(app = crate::testing::create)]
    async fn phone_preflight_matches_only_telegram_verified_numbers_and_checks_other_owners(
        _app: laravel::Application,
    ) -> laravel::Result<()> {
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let other = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let fresh = registry::create(other, ConnectionKind::Personal).await?;
        let lease = registry::acquire(owner, id).await?;
        registry::save(&lease, &"test").await?;
        registry::authorize_verified(&lease, 910001, false, 2, Some("12025550101"), None).await?;
        registry::release(&lease).await?;
        let tag = db::query!("SELECT verified_phone_tag FROM telegram_sessions WHERE id={id}")
            .scalar::<String>()
            .await?
            .unwrap();
        assert!(!tag.contains("12025550101"));
        assert_eq!(tag, phone_tag("+12025550101")?);
        // Another Roxi user can independently connect the same Telegram phone number.
        check_phone(other, fresh, "+12025550101", PhoneLoginIntent::SignIn).await?;
        check_phone(other, fresh, "+12025550102", PhoneLoginIntent::SignIn).await?;
        let own_second = registry::create(owner, ConnectionKind::Personal).await?;
        assert_eq!(
            check_phone(owner, own_second, "+12025550101", PhoneLoginIntent::SignIn)
                .await
                .unwrap_err()
                .status()
                .as_u16(),
            409
        );
        db::query!(
            "UPDATE telegram_sessions SET state='pending', encrypted_snapshot=NULL, verified_home_dc=NULL WHERE id={id}"
        )
        .update()
        .await?;
        check_phone(owner, id, "+12025550101", PhoneLoginIntent::SignIn).await?;
        check_qr(owner, id).await?;
        assert_eq!(
            check_phone(owner, id, "+12025550102", PhoneLoginIntent::SignIn)
                .await
                .unwrap_err()
                .status()
                .as_u16(),
            409
        );
        check_phone(other, fresh, "+12025550101", PhoneLoginIntent::SignIn).await?;
        db::query!("INSERT INTO account_telegram_identities(user_id, telegram_user_id, first_name) VALUES ({other}, 910001, 'Test')").insert().await?;
        check_phone(owner, id, "+12025550101", PhoneLoginIntent::SignIn).await?;
        check_qr(owner, id).await?;
        Ok(())
    }

    #[laravel::test(app = crate::testing::create)]
    async fn legacy_code_confirmation_requires_the_current_id_and_does_not_override_conflicts(
        _app: laravel::Application,
    ) -> laravel::Result<()> {
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let other = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let duplicate = registry::create(owner, ConnectionKind::Personal).await?;
        db::query!("UPDATE telegram_sessions SET telegram_account_id=910098 WHERE id={id}")
            .update()
            .await?;
        let phone = "+12025550198";
        let original = PhoneLoginIntent::ConfirmOriginal(910098);
        assert!(check_phone(owner, id, phone, PhoneLoginIntent::SignIn).await.is_err());
        assert!(
            check_phone(owner, id, phone, PhoneLoginIntent::ConfirmOriginal(910099))
                .await
                .is_err()
        );
        assert!(check_phone(other, id, phone, original).await.is_err());
        check_phone(owner, id, phone, original).await?;
        let tag = phone_tag(phone)?;
        db::query!(
            "UPDATE telegram_sessions SET telegram_account_id=910099, verified_phone_tag={tag} WHERE id={duplicate}"
        )
        .update()
        .await?;
        assert!(check_phone(owner, id, phone, original).await.is_err());
        db::query!("UPDATE telegram_sessions SET verified_phone_tag={tag} WHERE id={id}")
            .update()
            .await?;
        assert!(check_phone(owner, id, "+12025550197", original).await.is_err());
        check_phone(owner, id, "+12025550197", PhoneLoginIntent::ChangeAccount(910098)).await?;
        let other_id = registry::create(other, ConnectionKind::Personal).await?;
        db::query!(
            "UPDATE telegram_sessions SET telegram_account_id=910097, verified_phone_tag={tag} WHERE id={other_id}"
        )
        .update()
        .await?;
        db::query!(
            "UPDATE telegram_sessions SET telegram_account_id=910098, verified_phone_tag=NULL WHERE id={duplicate}"
        )
        .update()
        .await?;
        // Another Roxi user's verified phone tag must not block owner's account change.
        check_phone(owner, id, phone, PhoneLoginIntent::ChangeAccount(910098)).await?;
        Ok(())
    }

    #[laravel::test(app = crate::testing::create)]
    async fn only_explicit_verified_change_can_replace_an_empty_pending_identity(
        _app: laravel::Application,
    ) -> laravel::Result<()> {
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        db::query!("UPDATE telegram_sessions SET telegram_account_id=910020, label='Main' WHERE id={id}")
            .update()
            .await?;
        let lease = registry::acquire(owner, id).await?;
        registry::save(&lease, &"test").await?;
        require_replaceable(owner, id, 910020).await?;
        assert!(registry::authorize(&lease, 910021, false, 2).await.is_err());
        assert!(
            registry::authorize_verified(&lease, 910021, false, 2, None, Some(910000))
                .await
                .is_err()
        );
        assert_eq!(registry::info(owner, id).await?.account_id, Some(910020));
        registry::authorize_verified(&lease, 910021, false, 2, Some("12025550103"), Some(910020)).await?;
        registry::release(&lease).await?;
        let row = db::query!(
            "SELECT telegram_account_id, label, verified_phone_tag, state FROM telegram_sessions WHERE id={id}"
        )
        .select_one()
        .await?
        .unwrap();
        assert_eq!(row.try_get::<i64>("telegram_account_id")?, 910021);
        assert_eq!(row.try_get::<String>("label")?, "Main");
        assert_eq!(row.try_get::<String>("state")?, "authorized");
        assert_eq!(row.try_get::<String>("verified_phone_tag")?, phone_tag("+12025550103")?);
        Ok(())
    }

    #[laravel::test(app = crate::testing::create)]
    async fn account_change_rechecks_dependencies_and_identity_at_approval(
        _app: laravel::Application,
    ) -> laravel::Result<()> {
        let owner = i64::try_from(User::factory().create().await?.id)?;
        let other = i64::try_from(User::factory().create().await?.id)?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        db::query!("UPDATE telegram_sessions SET telegram_account_id=910030 WHERE id={id}")
            .update()
            .await?;
        let lease = registry::acquire(owner, id).await?;
        registry::save(&lease, &"test").await?;
        require_replaceable(owner, id, 910030).await?;
        let own_other = registry::create(owner, ConnectionKind::Personal).await?;
        db::query!(
            "UPDATE telegram_sessions SET state='authorized', telegram_account_id=910031, verified_home_dc=2, encrypted_snapshot='fixture'
             WHERE id={own_other}"
        )
        .update()
        .await?;
        assert!(
            registry::authorize_verified(&lease, 910031, false, 2, None, Some(910030))
                .await
                .is_err()
        );
        db::query!("INSERT INTO account_telegram_identities(user_id, telegram_user_id, first_name) VALUES ({other}, 910033, 'Test')").insert().await?;
        db::query!(
            "INSERT INTO storage_provider_preferences(user_id,default_telegram_session_id) VALUES ({owner},{id})"
        )
        .insert()
        .await?;
        assert!(
            registry::authorize_verified(&lease, 910033, false, 2, None, Some(910030))
                .await
                .is_err()
        );
        assert_eq!(registry::info(owner, id).await?.account_id, Some(910030));
        registry::release(&lease).await?;
        Ok(())
    }
}
