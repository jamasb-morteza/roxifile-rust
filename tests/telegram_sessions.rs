use app::{
    domains::telegram::registry::{self, ConnectionKind, SessionState},
    models::User,
};
use laravel::{db, testing::prelude::*};

async fn user() -> laravel::Result<i64> {
    Ok(i64::try_from(User::factory().create().await?.id).unwrap())
}

#[laravel::test]
async fn session_registry_is_owner_scoped_and_exclusive(_app: Application) -> laravel::Result<()> {
    let owner = user().await?;
    let other = user().await?;
    let id = registry::create(owner, ConnectionKind::Personal).await?;
    let bot = registry::create(owner, ConnectionKind::Bot).await?;
    assert_ne!(id, bot);
    assert_eq!(registry::info(owner, id).await?.state, SessionState::Pending);
    assert_eq!(registry::info(owner, bot).await?.kind, ConnectionKind::Bot);
    assert!(registry::info(other, id).await.is_err());
    assert!(registry::acquire(other, id).await.is_err());
    let first = registry::acquire(owner, id).await?;
    assert!(registry::info(owner, id).await?.owned);
    assert!(registry::acquire(owner, id).await.is_err());
    // An old reservation is not automatically stolen.
    db::query!("UPDATE telegram_sessions SET acquired_at=clock_timestamp()-interval '1 day' WHERE id={id}")
        .update()
        .await?;
    assert!(registry::acquire(owner, id).await.is_err());
    registry::release(&first).await?;
    let next = registry::acquire(owner, id).await?;
    assert!(registry::release(&first).await.is_err());
    assert!(registry::invalidate(&first).await.is_err());
    registry::invalidate(&next).await?;
    assert_eq!(registry::info(owner, id).await?.state, SessionState::Invalidated);
    assert!(!registry::info(owner, id).await?.owned);
    assert!(registry::acquire(owner, id).await.is_err());
    Ok(())
}

#[cfg(feature = "grammers-client")]
mod postgres_backend {
    use super::*;
    use app::domains::telegram::session::PostgresSession;
    use grammers_client::session::{
        Session,
        types::{PeerId, PeerInfo, UpdateState},
    };

    #[laravel::test]
    async fn session_restores_encrypted_dc_keys_peers_and_update_state(_app: Application) -> laravel::Result<()> {
        let owner = user().await?;
        let id = registry::create(owner, ConnectionKind::Personal).await?;
        let session = PostgresSession::open(owner, id).await?;
        let mut dc = session.dc_option(2)?.unwrap();
        dc.auth_key = Some([0x42; 256]);
        session.set_dc_option(&dc).await?;
        session.set_home_dc_id(2).await?;
        session.cache_peer(PeerInfo::Chat { id: 42 }).await?;
        session
            .set_update_state(UpdateState::Primary {
                pts: 123,
                date: 456,
                seq: 7,
            })
            .await?;
        let encrypted = db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={id}")
            .scalar::<String>()
            .await?
            .unwrap();
        assert!(!encrypted.contains(&"42".repeat(256)));
        assert!(!encrypted.contains("home_dc"));
        session
            .cache_peers(vec![PeerInfo::Chat { id: 42 }, PeerInfo::Chat { id: 42 }])
            .await?;
        let unchanged = db::query!("SELECT encrypted_snapshot={encrypted} FROM telegram_sessions WHERE id={id}")
            .scalar::<bool>()
            .await?;
        assert_eq!(
            unchanged,
            Some(true),
            "revisiting the same peers should not rewrite the session checkpoint"
        );
        session
            .cache_peers(vec![PeerInfo::Chat { id: 42 }, PeerInfo::Chat { id: 43 }])
            .await?;
        assert!(PostgresSession::open(owner, id).await.is_err());
        session.close().await?;
        let restored = PostgresSession::open(owner, id).await?;
        assert_eq!(restored.home_dc_id()?, 2);
        assert_eq!(restored.dc_option(2)?.unwrap().auth_key, Some([0x42; 256]));
        assert!(restored.peer(PeerId::chat_unchecked(42)).await?.is_some());
        assert!(restored.peer(PeerId::chat_unchecked(43)).await?.is_some());
        assert_eq!(restored.updates_state().await?.pts, 123);
        restored.close().await?;
        Ok(())
    }

    #[laravel::test]
    async fn session_rejects_ciphertext_substitution_and_corruption(_app: Application) -> laravel::Result<()> {
        let owner = user().await?;
        let first = registry::create(owner, ConnectionKind::Personal).await?;
        let second = registry::create(owner, ConnectionKind::Personal).await?;
        let session = PostgresSession::open(owner, first).await?;
        session.set_home_dc_id(2).await?;
        session.close().await?;
        let encrypted = db::query!("SELECT encrypted_snapshot FROM telegram_sessions WHERE id={first}")
            .scalar::<String>()
            .await?
            .unwrap();
        db::query!("UPDATE telegram_sessions SET encrypted_snapshot={encrypted} WHERE id={second}")
            .update()
            .await?;
        assert!(PostgresSession::open(owner, second).await.is_err());
        assert!(!registry::info(owner, second).await?.owned);
        db::query!("UPDATE telegram_sessions SET encrypted_snapshot='invalid-ciphertext' WHERE id={first}")
            .update()
            .await?;
        assert!(PostgresSession::open(owner, first).await.is_err());
        assert!(!registry::info(owner, first).await?.owned);
        Ok(())
    }
}

#[laravel::test]
async fn authorized_identity_is_unique_and_requires_checkpoint(_app: Application) -> laravel::Result<()> {
    let a = user().await?;
    let b = user().await?;
    let first = registry::create(a, ConnectionKind::Personal).await?;
    let second = registry::create(b, ConnectionKind::Personal).await?;
    let third = registry::create(a, ConnectionKind::Personal).await?;
    let result =
        db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=12345 WHERE id={first}")
            .update()
            .await;
    assert!(db::is_check_violation(&result.unwrap_err()));
    // Synthetic database constraint fixture only; no real Telegram identity or secret.
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=12345,encrypted_snapshot='fixture' WHERE id={first}").update().await?;
    // Two distinct Roxi users may authorize the same Telegram account concurrently.
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=12345,encrypted_snapshot='fixture' WHERE id={second}").update().await?;
    assert_eq!(registry::info(b, second).await?.state, SessionState::Authorized);
    // A single Roxi user may not hold two authorized sessions for the same Telegram account.
    let dup = db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=12345,encrypted_snapshot='fixture' WHERE id={third}").update().await;
    assert!(dup.is_err());
    assert_eq!(registry::info(a, third).await?.state, SessionState::Pending);
    Ok(())
}

#[cfg(feature = "grammers-client")]
#[path = "support/tus_app.rs"]
mod tus_app;

#[cfg(feature = "grammers-client")]
#[laravel::test(app = tus_app::isolated_tus_app)]
async fn runtime_start_and_shutdown_reserve_then_release_without_network(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::runtime::Runtime;
    let owner = user().await?;
    let id = registry::create(owner, ConnectionKind::Personal).await?;
    assert!(Runtime::start(owner, id, 1, None, false).await.is_err());
    assert!(!registry::info(owner, id).await?.owned);
    // SenderPool is lazy. No RPC is invoked, so this test never opens a Telegram connection.
    let runtime = Runtime::start(owner, id, 1, None, true).await?;
    assert!(registry::info(owner, id).await?.owned);
    assert!(Runtime::start(owner, id, 1, None, true).await.is_err());
    runtime.shutdown().await?;
    assert!(!registry::info(owner, id).await?.owned);
    let next = Runtime::start(owner, id, 1, None, true).await?;
    next.shutdown().await?;
    Ok(())
}

#[laravel::test]
async fn session_heartbeat_is_fenced_and_stale_is_not_an_expiring_lease(_app: Application) -> laravel::Result<()> {
    use app::domains::telegram::registry::OwnershipHealth;
    let owner = user().await?;
    let id = registry::create(owner, ConnectionKind::Personal).await?;
    let first = registry::acquire(owner, id).await?;
    let healthy = registry::info(owner, id).await?;
    assert_eq!(healthy.ownership_health, OwnershipHealth::Healthy);
    db::query!("UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '30 seconds' WHERE id={id}")
        .update()
        .await?;
    registry::heartbeat(&first).await?;
    assert_eq!(
        db::query!(
            "SELECT last_heartbeat_at>clock_timestamp()-interval '5 seconds' FROM telegram_sessions WHERE id={id}"
        )
        .scalar::<bool>()
        .await?,
        Some(true)
    );
    db::query!("UPDATE telegram_sessions SET last_heartbeat_at=clock_timestamp()-interval '91 seconds' WHERE id={id}")
        .update()
        .await?;
    assert_eq!(
        registry::info(owner, id).await?.ownership_health,
        OwnershipHealth::Stale
    );
    assert!(registry::heartbeat(&first).await.is_err());
    assert!(registry::acquire(owner, id).await.is_err());
    registry::release(&first).await?;
    assert_eq!(
        registry::info(owner, id).await?.ownership_health,
        OwnershipHealth::Unowned
    );
    let next = registry::acquire(owner, id).await?;
    assert!(registry::info(owner, id).await?.fence > healthy.fence);
    assert!(registry::heartbeat(&first).await.is_err());
    assert!(registry::release(&first).await.is_err());
    db::query!("UPDATE telegram_sessions SET last_heartbeat_at=NULL WHERE id={id}")
        .update()
        .await?;
    assert_eq!(
        registry::info(owner, id).await?.ownership_health,
        OwnershipHealth::Unknown
    );
    assert!(registry::heartbeat(&next).await.is_err());
    assert!(registry::acquire(owner, id).await.is_err());
    registry::release(&next).await?;
    Ok(())
}

#[cfg(feature = "grammers-client")]
#[laravel::test]
async fn live_qa_prepare_refuses_testing_environment(app: Application) -> laravel::Result<()> {
    app.command("telegram:qa-prepare --confirm").await.assert_failed();
    assert_eq!(
        laravel::db::query!("SELECT count(*) FROM users WHERE email LIKE 'telegram-qa-%@example.invalid'")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}
