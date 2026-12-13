#[path = "support/tus_app.rs"]
mod tus_app;
use tus_app::isolated_tus_app;

use app::{
    config::SpoolStorage,
    domains::{
        telegram::{
            circuit::{self, CircuitAdmission, CircuitFailureReason, CircuitState},
            orchestration::{self, SessionCandidate},
            publication::RemoteReadError,
            registry::{self, ConnectionKind, SessionError},
            rpc,
        },
        transfers::{ByteCount, durable},
    },
    models::User,
};
use laravel::{db, testing::prelude::*};

async fn create_authorized_routed_session(owner: i64, account_id: i64) -> laravel::Result<i64> {
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    let pname = format!("proxy-{session}");
    let proxy_id = db::query!(
        "INSERT INTO telegram_proxies (user_id, name, encrypted_route, enabled)
         VALUES ({owner}, {pname}, 'synthetic-route', true)
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("proxy id");
    db::query!(
        "UPDATE telegram_sessions
         SET state = 'authorized',
             telegram_account_id = {account_id},
             verified_home_dc = 2,
             encrypted_snapshot = 'synthetic-fixture',
             proxy_id = {proxy_id}
         WHERE id = {session}"
    )
    .update()
    .await?;
    Ok(session)
}

async fn bind_upload_with_chunk(app: &Application, user: &User, session: i64) -> laravel::Result<i64> {
    let owner = i64::try_from(user.id)?;
    let size = 524_288usize;
    let res = app
        .post("/tus")
        .acting_as(user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", size.to_string())
        .header("roxifile-telegram-session", session.to_string())
        .await;
    res.assert_created();
    let public_id = res.header("location").unwrap().rsplit('/').next().unwrap();
    let id = durable::tus_info(owner, public_id).await?.id;
    let spool = app.config().section::<SpoolStorage>().open()?;
    let ingress = durable::acquire_ingress(owner, id, 60).await?;
    spool
        .append_ingress(&ingress, ByteCount::ZERO, vec![0x42; size])
        .await?;
    durable::release_ingress(&ingress).await?;
    Ok(id.get())
}

#[laravel::test(app = isolated_tus_app)]
async fn circuit_threshold_durable_cooldown_orchestration_and_budget_isolation(
    app: Application,
) -> laravel::Result<()> {
    let user_a = User::factory().create().await?;
    let user_b = User::factory().create().await?;
    let owner_a = i64::try_from(user_a.id)?;
    let owner_b = i64::try_from(user_b.id)?;

    let session_a = create_authorized_routed_session(owner_a, 91001).await?;
    let session_b = create_authorized_routed_session(owner_b, 91002).await?;
    let transfer_a = bind_upload_with_chunk(&app, &user_a, session_a).await?;
    let _transfer_b = bind_upload_with_chunk(&app, &user_b, session_b).await?;

    let initial = circuit::inspect(owner_a, session_a).await?;
    assert_eq!(initial.state, CircuitState::Closed);
    assert_eq!(initial.failure_count, 0);
    assert_eq!(initial.cooldown_remaining_ms, 0);

    // 1st failure: stays Closed, sets durable 30s cooldown, defers admission.
    let s1 = circuit::record_failure(owner_a, session_a, CircuitFailureReason::ProxyUnavailable, None).await?;
    assert_eq!(s1.state, CircuitState::Closed);
    assert_eq!(s1.failure_count, 1);
    assert!(s1.cooldown_remaining_ms > 0 && s1.cooldown_remaining_ms <= 30_000);
    assert_eq!(s1.cooldown_reason.as_deref(), Some("proxy_unavailable"));
    assert!(matches!(
        circuit::try_admit(owner_a, session_a).await?,
        CircuitAdmission::Deferred {
            state: CircuitState::Closed,
            ..
        }
    ));
    let cand_a = SessionCandidate {
        user_id: owner_a,
        session_id: session_a,
        dc_id: 2,
    };
    let cand_b = SessionCandidate {
        user_id: owner_b,
        session_id: session_b,
        dc_id: 2,
    };
    assert!(!orchestration::is_ready(cand_a, false).await?);
    assert!(orchestration::is_ready(cand_b, false).await?);

    // 2nd failure: stays Closed with failure_count=2.
    let s2 = circuit::record_failure(owner_a, session_a, CircuitFailureReason::RemoteUnavailable, None).await?;
    assert_eq!(s2.state, CircuitState::Closed);
    assert_eq!(s2.failure_count, 2);

    // 3rd failure: opens circuit with >=60s backoff; User B remains unaffected.
    let s3 = circuit::record_failure(owner_a, session_a, CircuitFailureReason::ReconnectBudget, None).await?;
    assert_eq!(s3.state, CircuitState::Open);
    assert_eq!(s3.failure_count, 3);
    assert_eq!(s3.transitions_total, 1);
    assert!(s3.cooldown_remaining_ms > 30_000 && s3.cooldown_remaining_ms <= 60_000);
    assert_eq!(s3.cooldown_reason.as_deref(), Some("reconnect_budget"));

    let cands = orchestration::candidates(0).await?;
    assert!(!cands.contains(&cand_a));
    assert!(cands.contains(&cand_b));

    // Deferral must not alter transfer retry budgets or state.
    let retry_count = db::query!("SELECT retry_count FROM upload_transfers WHERE id = {transfer_a}")
        .scalar::<i32>()
        .await?;
    assert_eq!(retry_count, Some(0));

    // Once cooldown expires, orchestration marks User A eligible again.
    db::query!(
        "UPDATE telegram_sessions
         SET cooldown_until = clock_timestamp() - interval '1 second'
         WHERE id = {session_a}"
    )
    .update()
    .await?;
    assert!(orchestration::is_ready(cand_a, false).await?);
    assert!(orchestration::candidates(0).await?.contains(&cand_a));
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn half_open_probe_concurrency_exclusion_recovery_and_lease_expiry(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = create_authorized_routed_session(owner, 92001).await?;

    for _ in 0..circuit::FAILURE_THRESHOLD {
        circuit::record_failure(owner, session, CircuitFailureReason::TransportError, None).await?;
    }
    db::query!(
        "UPDATE telegram_sessions
         SET cooldown_until = clock_timestamp() - interval '1 second'
         WHERE id = {session}"
    )
    .update()
    .await?;

    // Atomic half-open admission grants at most one worker across concurrent contenders.
    let (a1, a2) = tokio::join!(circuit::try_admit(owner, session), circuit::try_admit(owner, session));
    let (a1, a2) = (a1?, a2?);
    let token_1 = match (&a1, &a2) {
        (
            CircuitAdmission::Allowed { probe_token: Some(t) },
            CircuitAdmission::Deferred {
                state: CircuitState::HalfOpen,
                ..
            },
        )
        | (
            CircuitAdmission::Deferred {
                state: CircuitState::HalfOpen,
                ..
            },
            CircuitAdmission::Allowed { probe_token: Some(t) },
        ) => t.clone(),
        other => panic!("expected exactly one half-open probe winner, got {other:?}"),
    };

    // Stale/unknown failure without matching probe token must not alter the active probe.
    let ignored =
        circuit::record_failure(owner, session, CircuitFailureReason::TransportError, Some("wrong-uuid")).await?;
    assert_eq!(ignored.state, CircuitState::HalfOpen);
    assert!(ignored.probe_active);

    // Release probe cleanly on shutdown/non-circuit deferral, then re-admit a new probe.
    circuit::release_probe(owner, session, &token_1).await?;
    let status_after_release = circuit::inspect(owner, session).await?;
    assert_eq!(status_after_release.state, CircuitState::Open);
    assert!(!status_after_release.probe_active);

    let CircuitAdmission::Allowed {
        probe_token: Some(token_2),
    } = circuit::try_admit(owner, session).await?
    else {
        panic!("expected probe re-admission after release");
    };

    // Failed half-open probe re-opens circuit with 120s exponential backoff (failure 4 -> 60 * 2^1).
    let reopened =
        circuit::record_failure(owner, session, CircuitFailureReason::ProxyUnavailable, Some(&token_2)).await?;
    assert_eq!(reopened.state, CircuitState::Open);
    assert_eq!(reopened.failure_count, 4);
    assert!(reopened.cooldown_remaining_ms > 60_000 && reopened.cooldown_remaining_ms <= 120_000);

    // Simulate expired half-open probe (crashed worker recovery).
    db::query!(
        "UPDATE telegram_sessions
         SET circuit_state = 'half_open',
             circuit_probe_token = gen_random_uuid(),
             circuit_probe_expires_at = clock_timestamp() - interval '5 seconds'
         WHERE id = {session}"
    )
    .update()
    .await?;
    let CircuitAdmission::Allowed {
        probe_token: Some(token_3),
    } = circuit::try_admit(owner, session).await?
    else {
        panic!("expected successor recovery after expired half-open lease");
    };
    assert_ne!(token_3, token_2);

    // Old token cannot clear the newly acquired probe; new token resets cleanly to Closed.
    circuit::record_success(owner, session, Some(&token_2)).await?;
    assert_eq!(circuit::inspect(owner, session).await?.state, CircuitState::HalfOpen);
    circuit::record_success(owner, session, Some(&token_3)).await?;

    let recovered = circuit::inspect(owner, session).await?;
    assert_eq!(recovered.state, CircuitState::Closed);
    assert_eq!(recovered.failure_count, 0);
    assert_eq!(recovered.cooldown_remaining_ms, 0);
    assert!(!recovered.probe_active);
    assert_eq!(recovered.cooldown_reason, None);
    Ok(())
}

#[laravel::test(app = isolated_tus_app)]
async fn flood_precedence_manual_reset_http_auth_audit_logs_and_admin_overview(
    app: Application,
) -> laravel::Result<()> {
    // Provider FloodWait and session quarantine errors never trip the circuit breaker.
    assert_eq!(
        circuit::classify_failure(&RemoteReadError::RateLimited(120).into()),
        None
    );
    assert_eq!(circuit::classify_failure(&rpc::InvalidSession.into()), None);
    assert_eq!(circuit::classify_failure(&rpc::AuthenticationRequired.into()), None);
    assert_eq!(
        circuit::classify_failure(&rpc::DcMigrationRequired { target: Some(4) }.into()),
        None
    );
    assert_eq!(
        circuit::classify_failure(&SessionError::ProxyBeforeDispatch.into()),
        Some(CircuitFailureReason::ProxyUnavailable)
    );
    assert_eq!(
        circuit::classify_failure(&SessionError::ReconnectBudget.into()),
        Some(CircuitFailureReason::ReconnectBudget)
    );

    let owner_user = User::factory().create().await?;
    let stranger = User::factory().create().await?;
    let unverified = User::factory().unverified().create().await?;
    let admin = User::factory().create().await?;
    let owner = i64::try_from(owner_user.id)?;
    let admin_id = i64::try_from(admin.id)?;
    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id})")
        .insert()
        .await?;

    let session = create_authorized_routed_session(owner, 93001).await?;
    for _ in 0..circuit::FAILURE_THRESHOLD {
        circuit::record_failure(owner, session, CircuitFailureReason::TransportError, None).await?;
    }
    db::query!(
        "UPDATE telegram_sessions
         SET flood_until = clock_timestamp() + interval '120 seconds'
         WHERE id = {session}"
    )
    .update()
    .await?;

    // Admin overview reports open & cooling sessions.
    let overview_before = app.get("/admin/overview").acting_as(&admin).await;
    overview_before.assert_ok();
    assert_eq!(overview_before.json()["sessions_circuit_open"].as_i64(), Some(1));
    assert_eq!(overview_before.json()["sessions_circuit_half_open"].as_i64(), Some(0));
    assert_eq!(overview_before.json()["sessions_cooling_down"].as_i64(), Some(1));

    // Connections API exposes circuit/cooldown/flood state cleanly.
    let list_before = app.get("/account/telegram-connections").acting_as(&owner_user).await;
    list_before.assert_ok();
    let conn = &list_before.json()["connections"][0];
    assert_eq!(conn["circuit_state"], "open");
    assert_eq!(conn["circuit_failure_count"], 3);
    assert!(conn["cooldown_remaining_ms"].as_i64().unwrap() > 0);
    assert!(conn["flood_remaining_ms"].as_i64().unwrap() > 0);
    assert_eq!(conn["cooldown_reason"], "transport_error");

    // Auth / verification / ownership checks on reset endpoint.
    let path = format!("/account/telegram-connections/{session}/circuit/reset");
    app.post(&path).await.assert_status(401);
    app.post(&path).acting_as(&unverified).await.assert_status(403);
    app.post(&path).acting_as(&stranger).await.assert_not_found();

    // Owner reset closes the circuit & clears cooldown, but NEVER clears FloodWait.
    let reset_res = app.post(&path).acting_as(&owner_user).await;
    reset_res.assert_ok();
    assert_eq!(reset_res.json()["circuit_state"], "closed");
    assert_eq!(reset_res.json()["circuit_failure_count"], 0);
    assert!(reset_res.json()["cooldown_remaining_ms"].is_null());
    assert!(reset_res.json()["flood_remaining_ms"].as_i64().unwrap() > 0);

    // FloodWait still defers admission after circuit reset.
    assert!(matches!(
        circuit::try_admit(owner, session).await?,
        CircuitAdmission::Deferred {
            state: CircuitState::Closed,
            remaining_ms
        } if remaining_ms > 0
    ));

    // Security audit log recorded without secrets.
    let session_text = session.to_string();
    let audit_count = db::query!(
        "SELECT count(*) FROM account_security_audit_logs
         WHERE target_user_id = {owner}
           AND event_type = 'telegram.circuit.reset'
           AND metadata->>'session_id' = {session_text}"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(audit_count, Some(1));

    let overview_after = app.get("/admin/overview").acting_as(&admin).await;
    overview_after.assert_ok();
    assert_eq!(overview_after.json()["sessions_circuit_open"].as_i64(), Some(0));
    Ok(())
}
