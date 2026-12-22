//! An explicit server response is not a socket failure. A temporary response
//! permits retry only for operations whose effects are safe to repeat.
#[derive(Debug, thiserror::Error)]
#[error("Telegram returned a temporary server RPC error")]
pub struct TemporaryRpcFailure;

/// Deliberately sanitized: never retain the RPC's free-form name or payload.
#[derive(Debug, thiserror::Error)]
#[error("Telegram authentication requires attention; automatic requests stopped")]
pub struct AuthenticationRequired;

/// A missing temporary part is not proof of an invalid permanent file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Telegram temporary upload part {index} is missing")]
pub struct MissingMultipartPart {
    pub index: u32,
}

#[cfg(feature = "grammers-client")]
pub(crate) fn missing_multipart_part(
    error: &grammers_client::sender::RpcError,
    part_count: u32,
) -> Option<MissingMultipartPart> {
    if error.code != 400 || error.name != "FILE_PART_MISSING" {
        return None;
    }
    error
        .value
        .filter(|index| *index < part_count)
        .map(|index| MissingMultipartPart { index })
}

/// A redirect is diagnostic evidence, not permission to change routing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Telegram requires DC migration review; automatic requests stopped (target: {target:?})")]
pub struct DcMigrationRequired {
    pub target: Option<i32>,
}

#[cfg(feature = "grammers-client")]
pub(crate) fn dc_migration(error: &grammers_client::sender::RpcError) -> Option<DcMigrationRequired> {
    (error.code == 303
        && matches!(
            error.name.as_str(),
            "FILE_MIGRATE" | "NETWORK_MIGRATE" | "PHONE_MIGRATE" | "USER_MIGRATE" | "STATS_MIGRATE"
        ))
    .then(|| DcMigrationRequired {
        target: error
            .value
            .and_then(|dc| i32::try_from(dc).ok())
            .filter(|dc| (1..=5).contains(dc)),
    })
}

pub async fn record_dc_migration(user: i64, session: i64, error: DcMigrationRequired) -> laravel::Result<()> {
    use laravel::db;
    let target = error.target.filter(|dc| (1..=5).contains(dc));
    let detail = match target {
        Some(dc) => format!("Telegram requested data center migration to DC {dc}."),
        None => "Telegram requested a data center migration review.".to_owned(),
    };
    // Keep the first known target. Conflicting later redirects do not grant
    // permission to replace it or shorten another durable provider block.
    let changed = db::query!(
        "UPDATE telegram_sessions
         SET dc_migration_required_at=COALESCE(dc_migration_required_at,clock_timestamp()),
             migration_target_dc=COALESCE(migration_target_dc,{target}),
             disconnect_reason_code=COALESCE(disconnect_reason_code,'dc_migration_required'),
             disconnect_reason_detail=COALESCE(disconnect_reason_detail,{detail}),
             updated_at=clock_timestamp()
         WHERE user_id={user} AND id={session}"
    )
    .update()
    .await?;
    if changed != 1 {
        return Err(super::provider::ProviderError::Unavailable.into());
    }
    crate::domains::telegram::actions::events::record(
        user,
        session,
        "dc_migration_required",
        "warning",
        Some("dc_migration_required"),
        &detail,
        serde_json::json!({ "target_dc": target }),
    )
    .await;
    Ok(())
}

pub async fn ensure_dc_route(user: i64, session: i64) -> laravel::Result<()> {
    use laravel::db;
    let row=db::query!("SELECT dc_migration_required_at IS NOT NULL AS blocked,migration_target_dc FROM telegram_sessions WHERE user_id={user} AND id={session}").select_one().await?.ok_or(super::provider::ProviderError::Unavailable)?;
    if row.try_get::<bool>("blocked")? {
        return Err(DcMigrationRequired {
            target: row.try_get("migration_target_dc")?,
        }
        .into());
    }
    Ok(())
}

/// A revoked/expired key cannot be restored by a normal credential retry.
#[derive(Debug, thiserror::Error)]
#[error("Telegram session is invalid; automatic requests stopped; contact the operator")]
pub struct InvalidSession;

#[cfg(feature = "grammers-client")]
pub(crate) fn is_invalid_session(error: &grammers_client::sender::RpcError) -> bool {
    matches!(
        error.name.as_str(),
        "AUTH_KEY_UNREGISTERED" | "AUTH_KEY_INVALID" | "AUTH_KEY_DUPLICATED" | "SESSION_REVOKED" | "SESSION_EXPIRED"
    )
}

pub async fn record_invalid_session(user: i64, session: i64) -> laravel::Result<()> {
    use laravel::db;
    // Keep an active owner and its ciphertext until the sender is joined.
    // The session ID is never reusable, so repeated observations are safe.
    let changed = db::query!(
        "UPDATE telegram_sessions SET
        invalid_session_at=COALESCE(invalid_session_at,clock_timestamp()),
        disconnected_at=COALESCE(disconnected_at,clock_timestamp()),
        disconnect_reason_code=COALESCE(disconnect_reason_code,'session_invalidated'),
        disconnect_reason_detail=COALESCE(disconnect_reason_detail,'Telegram revoked or rejected this session key. Reconnect and sign in again.'),
        state=CASE WHEN owner_token IS NULL THEN 'invalidated' ELSE state END,
        encrypted_snapshot=CASE WHEN owner_token IS NULL THEN NULL ELSE encrypted_snapshot END,
        verified_home_dc=CASE WHEN owner_token IS NULL THEN NULL ELSE verified_home_dc END,
        authentication_required_at=NULL,
        fence=fence+CASE WHEN owner_token IS NULL AND state<>'invalidated' THEN 1 ELSE 0 END,
        updated_at=clock_timestamp()
        WHERE user_id={user} AND id={session}"
    )
    .update()
    .await?;
    if changed != 1 {
        return Err(super::provider::ProviderError::Unavailable.into());
    }
    crate::domains::telegram::actions::events::record(
        user,
        session,
        "session_invalidated",
        "error",
        Some("session_invalidated"),
        "Telegram revoked or rejected this session key.",
        serde_json::json!({}),
    )
    .await;
    Ok(())
}

pub async fn ensure_valid_session(user: i64, session: i64) -> laravel::Result<()> {
    use laravel::db;
    let invalid = db::query!(
        "SELECT invalid_session_at IS NOT NULL FROM telegram_sessions WHERE user_id={user} AND id={session}"
    )
    .scalar::<bool>()
    .await?
    .ok_or(super::provider::ProviderError::Unavailable)?;
    if invalid {
        return Err(InvalidSession.into());
    }
    Ok(())
}

#[cfg(feature = "grammers-client")]
pub(crate) fn is_authentication(error: &grammers_client::sender::RpcError) -> bool {
    if is_invalid_session(error) {
        return false;
    }
    error.code == 401
        || matches!(
            error.name.as_str(),
            "API_ID_INVALID"
                | "ACCESS_TOKEN_INVALID"
                | "ACCESS_TOKEN_EXPIRED"
                | "PHONE_NUMBER_INVALID"
                | "PHONE_CODE_EXPIRED"
                | "SESSION_PASSWORD_NEEDED"
                | "PASSWORD_HASH_INVALID"
        )
}

pub async fn record_authentication(user: i64, session: i64) -> laravel::Result<()> {
    use laravel::db;
    let changed=db::query!(
        "UPDATE telegram_sessions
         SET authentication_required_at=CASE WHEN invalid_session_at IS NULL THEN COALESCE(authentication_required_at,clock_timestamp()) ELSE NULL END,
             disconnect_reason_code=CASE WHEN invalid_session_at IS NULL THEN COALESCE(disconnect_reason_code,'authentication_required') ELSE disconnect_reason_code END,
             disconnect_reason_detail=CASE WHEN invalid_session_at IS NULL THEN COALESCE(disconnect_reason_detail,'Telegram requires interactive re-authentication on this connection.') ELSE disconnect_reason_detail END
         WHERE user_id={user} AND id={session} AND (state='authorized' OR invalid_session_at IS NOT NULL)"
    ).update().await?;
    if changed != 1 {
        return Err(super::provider::ProviderError::Unavailable.into());
    }
    crate::domains::telegram::actions::events::record(
        user,
        session,
        "auth_required",
        "warning",
        Some("authentication_required"),
        "Telegram requires interactive re-authentication.",
        serde_json::json!({}),
    )
    .await;
    Ok(())
}

pub async fn ensure_authenticated(user: i64, session: i64) -> laravel::Result<()> {
    use laravel::db;
    let blocked = db::query!(
        "SELECT authentication_required_at IS NOT NULL FROM telegram_sessions WHERE user_id={user} AND id={session}"
    )
    .scalar::<bool>()
    .await?
    .ok_or(super::provider::ProviderError::Unavailable)?;
    if blocked {
        return Err(AuthenticationRequired.into());
    }
    Ok(())
}

pub(crate) async fn ensure_ready(user: i64, session: i64) -> laravel::Result<()> {
    let row = laravel::db::query!(
        "SELECT invalid_session_at IS NOT NULL AS invalid,
                authentication_required_at IS NOT NULL AS requires_auth,
                dc_migration_required_at IS NOT NULL AS migrating, migration_target_dc,
                GREATEST(0,COALESCE(CEIL(EXTRACT(EPOCH FROM (flood_until-clock_timestamp())))::bigint,0)) AS remaining
         FROM telegram_sessions WHERE id={session} AND user_id={user}"
    )
    .select_one()
    .await?
    .ok_or(super::provider::ProviderError::Unavailable)?;
    if row.try_get::<bool>("invalid")? {
        return Err(InvalidSession.into());
    }
    if row.try_get::<bool>("requires_auth")? {
        return Err(AuthenticationRequired.into());
    }
    if row.try_get::<bool>("migrating")? {
        return Err(DcMigrationRequired {
            target: row.try_get("migration_target_dc")?,
        }
        .into());
    }
    let remaining: i64 = row.try_get("remaining")?;
    if remaining > 0 {
        return Err(
            super::publication::RemoteReadError::RateLimited(u32::try_from(remaining).unwrap_or(u32::MAX)).into(),
        );
    }
    Ok(())
}

/// Session-wide provider restriction may have been lost during DB failure.
/// Joined shutdown must retain the session reservation for operator review.
#[derive(Debug, thiserror::Error)]
#[error("Provider restriction could not be durably recorded; session ownership requires review")]
pub struct ProviderEvidenceUnstored;

pub(crate) async fn record_error<T>(
    b: super::provider::UploadBinding,
    result: laravel::Result<T>,
) -> laravel::Result<T> {
    if result
        .as_ref()
        .err()
        .is_some_and(|e| e.downcast_ref::<InvalidSession>().is_some())
    {
        record_invalid_session(
            super::provider::service_owner(b)
                .await
                .map_err(|_| ProviderEvidenceUnstored)?,
            b.session_id,
        )
        .await
        .map_err(|_| ProviderEvidenceUnstored)?;
    }
    if result
        .as_ref()
        .err()
        .is_some_and(|e| e.downcast_ref::<AuthenticationRequired>().is_some())
    {
        record_authentication(
            super::provider::service_owner(b)
                .await
                .map_err(|_| ProviderEvidenceUnstored)?,
            b.session_id,
        )
        .await
        .map_err(|_| ProviderEvidenceUnstored)?;
    }
    if let Some(error) = result
        .as_ref()
        .err()
        .and_then(|e| e.downcast_ref::<DcMigrationRequired>())
    {
        record_dc_migration(
            super::provider::service_owner(b)
                .await
                .map_err(|_| ProviderEvidenceUnstored)?,
            b.session_id,
            *error,
        )
        .await
        .map_err(|_| ProviderEvidenceUnstored)?;
    }
    // Do not turn a successfully persisted FloodWait into a checkpoint error.
    if let Some(super::publication::RemoteReadError::RateLimited(seconds)) = result
        .as_ref()
        .err()
        .and_then(|e| e.downcast_ref::<super::publication::RemoteReadError>())
    {
        super::flood::record(
            super::provider::service_owner(b)
                .await
                .map_err(|_| ProviderEvidenceUnstored)?,
            b.session_id,
            *seconds,
        )
        .await
        .map_err(|_| ProviderEvidenceUnstored)?;
    }
    result
}

pub(crate) async fn call<T>(
    b: super::provider::UploadBinding,
    rpc: impl std::future::Future<Output = laravel::Result<T>>,
) -> laravel::Result<T> {
    let owner = super::provider::service_owner(b).await?;
    super::provider::ensure_runtime_binding(b, owner).await?;
    ensure_ready(owner, b.session_id).await?;
    record_error(b, rpc.await).await
}

/// A malformed/missing duration retains the existing conservative 86401s
/// default; a reported zero is paced for at least one second.
#[cfg(feature = "grammers-client")]
pub(crate) fn flood_seconds(error: &grammers_client::sender::RpcError) -> Option<u32> {
    matches!(error.name.as_str(), "FLOOD_WAIT" | "FLOOD_PREMIUM_WAIT").then(|| error.value.unwrap_or(86401).max(1))
}

#[cfg(feature = "grammers-client")]
pub(crate) fn is_temporary(error: &grammers_client::sender::RpcError) -> bool {
    (500..600).contains(&error.code)
        && flood_seconds(error).is_none()
        && !is_authentication(error)
        && !is_invalid_session(error)
}

#[cfg(all(test, feature = "grammers-client"))]
mod tests {
    use super::*;
    #[test]
    fn multipart_missing_part_requires_explicit_index_and_not_invalid_geometry() {
        use grammers_client::{sender::RpcError, tl};
        let raw = RpcError::from(tl::types::RpcError {
            error_code: 400,
            error_message: "FILE_PART_0_MISSING".into(),
        });
        assert_eq!(missing_multipart_part(&raw, 3), Some(MissingMultipartPart { index: 0 }));
        let rpc = |code, name: &str, value| RpcError {
            code,
            name: name.into(),
            value,
            caused_by: None,
        };
        for name in [
            "FILE_PARTS_INVALID",
            "FILE_PART_INVALID",
            "FILE_PART_SIZE_CHANGED",
            "FILE_ID_INVALID",
            "FILE_REFERENCE_EXPIRED",
            "MD5_CHECKSUM_INVALID",
        ] {
            assert_eq!(missing_multipart_part(&rpc(400, name, Some(0)), 3), None);
        }
        for value in [None, Some(3), Some(u32::MAX)] {
            assert_eq!(missing_multipart_part(&rpc(400, "FILE_PART_MISSING", value), 3), None);
        }
        assert_eq!(missing_multipart_part(&rpc(500, "FILE_PART_MISSING", Some(0)), 3), None);
    }

    #[test]
    fn dc_migration_classifies_only_explicit_redirects_and_valid_target() {
        use grammers_client::{sender::RpcError, tl};
        for name in [
            "FILE_MIGRATE",
            "NETWORK_MIGRATE",
            "PHONE_MIGRATE",
            "USER_MIGRATE",
            "STATS_MIGRATE",
        ] {
            let error = RpcError::from(tl::types::RpcError {
                error_code: 303,
                error_message: format!("{name}_4"),
            });
            assert_eq!(dc_migration(&error), Some(DcMigrationRequired { target: Some(4) }));
            assert!(!is_temporary(&error) && !is_authentication(&error) && !is_invalid_session(&error));
            assert!(flood_seconds(&error).is_none());
        }
        let rpc = |code, name: &str, value| RpcError {
            code,
            name: name.into(),
            value,
            caused_by: None,
        };
        for value in [None, Some(0), Some(6), Some(u32::MAX)] {
            assert_eq!(
                dc_migration(&rpc(303, "FILE_MIGRATE", value)),
                Some(DcMigrationRequired { target: None })
            );
        }
        assert!(dc_migration(&rpc(303, "UNKNOWN", Some(4))).is_none());
        assert!(dc_migration(&rpc(400, "FILE_REFERENCE_EXPIRED", None)).is_none());
        assert!(dc_migration(&rpc(500, "FILE_MIGRATE", Some(4))).is_none());
    }

    #[test]
    fn invalid_session_rpc_has_distinct_terminal_classification() {
        let rpc = |code, name: &str| grammers_client::sender::RpcError {
            code,
            name: name.into(),
            value: None,
            caused_by: None,
        };
        for (code, name) in [
            (401, "AUTH_KEY_UNREGISTERED"),
            (401, "AUTH_KEY_INVALID"),
            (406, "AUTH_KEY_DUPLICATED"),
            (401, "SESSION_REVOKED"),
            (401, "SESSION_EXPIRED"),
            (500, "SESSION_REVOKED"),
        ] {
            let error = rpc(code, name);
            assert!(is_invalid_session(&error));
            assert!(!is_authentication(&error));
            assert!(!is_temporary(&error));
            assert!(flood_seconds(&error).is_none());
        }
        for (code, name) in [
            (401, "AUTHENTICATION_REQUIRED"),
            (420, "FLOOD_WAIT"),
            (400, "FILE_REFERENCE_EXPIRED"),
            (500, "INTERNAL"),
        ] {
            assert!(!is_invalid_session(&rpc(code, name)));
        }
    }

    #[test]
    fn authentication_rpc_is_not_temporary_or_invalid_session() {
        let rpc = |code, name: &str| grammers_client::sender::RpcError {
            code,
            name: name.into(),
            value: None,
            caused_by: None,
        };
        for (code, name) in [
            (401, "AUTHENTICATION_REQUIRED"),
            (401, "SESSION_PASSWORD_NEEDED"),
            (400, "API_ID_INVALID"),
            (400, "ACCESS_TOKEN_INVALID"),
            (400, "PHONE_CODE_EXPIRED"),
            (500, "PASSWORD_HASH_INVALID"),
        ] {
            let error = rpc(code, name);
            assert!(is_authentication(&error));
            assert!(!is_temporary(&error));
        }
        for (code, name) in [
            (401, "AUTH_KEY_UNREGISTERED"),
            (401, "AUTH_KEY_INVALID"),
            (401, "AUTH_KEY_DUPLICATED"),
            (401, "SESSION_REVOKED"),
            (401, "SESSION_EXPIRED"),
            (420, "FLOOD_WAIT"),
            (500, "INTERNAL"),
            (400, "FILE_REFERENCE_EXPIRED"),
        ] {
            assert!(!is_authentication(&rpc(code, name)));
        }
        assert_eq!(
            AuthenticationRequired.to_string(),
            "Telegram authentication requires attention; automatic requests stopped"
        );
    }

    #[test]
    fn flood_wait_preserves_reported_duration_and_excludes_other_rpc_errors() {
        let rpc = |name: &str, value| grammers_client::sender::RpcError {
            code: 420,
            name: name.into(),
            value,
            caused_by: None,
        };
        for name in ["FLOOD_WAIT", "FLOOD_PREMIUM_WAIT"] {
            assert_eq!(flood_seconds(&rpc(name, Some(u32::MAX))), Some(u32::MAX));
            assert_eq!(flood_seconds(&rpc(name, Some(0))), Some(1));
            assert_eq!(flood_seconds(&rpc(name, None)), Some(86401));
        }
        assert_eq!(flood_seconds(&rpc("SLOWMODE_WAIT", Some(60))), None);
        assert_eq!(flood_seconds(&rpc("AUTH_KEY_UNREGISTERED", None)), None);
    }

    #[test]
    fn temporary_rpc_requires_explicit_server_error_code() {
        let rpc = |code, name: &str| grammers_client::sender::RpcError {
            code,
            name: name.into(),
            value: None,
            caused_by: None,
        };
        for code in [500, 503, 599] {
            assert!(is_temporary(&rpc(code, "INTERNAL")));
        }
        for (code, name) in [
            (400, "FILE_PART_INVALID"),
            (401, "AUTH_KEY_UNREGISTERED"),
            (303, "FILE_MIGRATE"),
            (420, "FLOOD_WAIT"),
            (600, "UNKNOWN"),
            (-500, "UNKNOWN"),
        ] {
            assert!(!is_temporary(&rpc(code, name)));
        }
        assert!(!is_temporary(&rpc(500, "FLOOD_WAIT")));
    }
}
