use app::{
    domains::{
        networking::{proxy::ProxyRoute, proxy_probe as probe, proxy_registry as registry},
        telegram::registry as sessions,
    },
    models::User,
};
use laravel::{db, testing::prelude::*};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

async fn user() -> laravel::Result<i64> {
    Ok(i64::try_from(User::factory().create().await?.id).unwrap())
}

#[laravel::test]
async fn proxy_owner_assignment_and_encrypted_revision(_app: Application) -> laravel::Result<()> {
    let owner = user().await?;
    let other = user().await?;
    let session = sessions::create(owner, sessions::ConnectionKind::Personal).await?;
    let foreign = sessions::create(other, sessions::ConnectionKind::Personal).await?;
    let route = ProxyRoute::parse("socks5://fixture:synthetic-password@127.0.0.1:1080")?;
    let id = registry::create(owner, "local", &route).await?;
    let second = registry::create(owner, "second", &route).await?;
    let cipher = db::query!("SELECT encrypted_route FROM telegram_proxies WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert!(!cipher.contains("synthetic-password"));
    assert!(registry::route(other, id).await.is_err());
    assert!(registry::assign(other, foreign, Some(id)).await.is_err());
    assert!(registry::assign(owner, foreign, Some(id)).await.is_err());
    registry::assign(owner, session, Some(id)).await?;
    assert_eq!(registry::assigned(owner, session).await?.route.as_str(), route.as_str());
    assert!(registry::delete(owner, id).await.is_err());
    assert!(registry::list(other, 0).await?.is_empty());
    assert_eq!(registry::list(owner, 0).await?.len(), 2);
    // An authenticated payload copied to a different row cannot be used.
    db::query!("UPDATE telegram_proxies SET encrypted_route={cipher} WHERE id={second}")
        .update()
        .await?;
    assert!(registry::route(owner, second).await.is_err());
    let replacement = ProxyRoute::parse("socks5://127.0.0.1:2080")?;
    registry::update(owner, id, "updated", &replacement).await?;
    let snapshot = registry::assigned(owner, session).await?;
    assert_eq!(snapshot.route.as_str(), replacement.as_str());
    assert_eq!(snapshot.revision, 2);
    registry::configure(owner, id, false, false).await?;
    assert!(registry::assigned(owner, session).await.is_err());
    registry::assign(owner, session, None).await?;
    registry::delete(owner, id).await?;
    assert!(registry::route(owner, id).await.is_err());
    Ok(())
}

#[laravel::test]
async fn proxy_fallbacks_preserve_order_owner_and_failure_limit(_app: Application) -> laravel::Result<()> {
    let owner = user().await?;
    let other = user().await?;
    let session = sessions::create(owner, sessions::ConnectionKind::Personal).await?;
    let first = registry::create(owner, "priority one", &ProxyRoute::parse("socks5://127.0.0.1:1001")?).await?;
    let second = registry::create(owner, "priority two", &ProxyRoute::parse("socks5://127.0.0.1:1002")?).await?;
    let foreign = registry::create(other, "foreign route", &ProxyRoute::parse("socks5://127.0.0.1:1003")?).await?;
    assert!(
        registry::assign_many(owner, session, &[first, foreign], 3)
            .await
            .is_err()
    );
    assert!(registry::assign_many(owner, session, &[first, first], 3).await.is_err());
    assert!(registry::assign_many(owner, session, &[first], 0).await.is_err());

    registry::assign_many(owner, session, &[first, second], 4).await?;
    let rows = db::query!("SELECT proxy_id,position FROM telegram_session_proxy_fallbacks WHERE session_id={session} AND user_id={owner} ORDER BY position").select().await?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].try_get::<i64>("proxy_id")?, second);
    assert_eq!(rows[0].try_get::<i16>("position")?, 1);
    let route = registry::assigned(owner, session).await?;
    assert_eq!(route.id, first);
    assert!(route.route.as_str().contains("127.0.0.1:1001"));

    registry::configure(owner, first, false, false).await?;
    assert_eq!(registry::assigned(owner, session).await?.id, second);
    assert!(registry::delete(owner, second).await.is_err());
    registry::assign_many(owner, session, &[second], 2).await?;
    assert_eq!(registry::assigned(owner, session).await?.id, second);
    registry::assign_many(owner, session, &[], 3).await?;
    assert!(registry::optional_assigned(owner, session).await?.is_none());
    Ok(())
}

// This mock accepts the fixed CONNECT request and returns a synthetic reply.
// No data is forwarded; no connection to the real DC is made.
async fn fake_proxy(
    auth: bool,
    reject: bool,
    tunnel_ok: bool,
) -> laravel::Result<(ProxyRoute, tokio::task::JoinHandle<std::io::Result<()>>)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let address = listener.local_addr()?;
    let prefix = if auth { "fixture:synthetic@" } else { "" };
    let route = ProxyRoute::parse(&format!("socks5://{prefix}{address}"))?;
    let task = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await?;
        let mut greeting = [0; 3];
        socket.read_exact(&mut greeting).await?;
        let method = if auth { 2 } else { 0 };
        assert_eq!(greeting, [5, 1, method]);
        socket.write_all(&[5, method]).await?;
        if auth {
            assert_eq!(socket.read_u8().await?, 1);
            let mut username = vec![0; socket.read_u8().await? as usize];
            socket.read_exact(&mut username).await?;
            let mut password = vec![0; socket.read_u8().await? as usize];
            socket.read_exact(&mut password).await?;
            assert_eq!(username, b"fixture");
            assert_eq!(password, b"synthetic");
            socket.write_all(&[1, u8::from(reject)]).await?;
            if reject {
                return Ok(());
            }
        }
        let mut request = [0; 10];
        socket.read_exact(&mut request).await?;
        assert_eq!(request, [5, 1, 0, 1, 149, 154, 167, 51, 1, 187]);
        socket
            .write_all(&[5, if tunnel_ok { 0 } else { 5 }, 0, 1, 127, 0, 0, 1, 0, 0])
            .await?;
        if tunnel_ok {
            let mut request = [0; 42];
            socket.read_exact(&mut request).await?;
            assert_eq!(&request[..2], &[0xef, 10]);
            assert_eq!(&request[22..26], &0xbe7e8ef1u32.to_le_bytes());
            let mut response = vec![0; 76];
            response[16..20].copy_from_slice(&56u32.to_le_bytes());
            response[20..24].copy_from_slice(&0x05162463u32.to_le_bytes());
            response[24..40].copy_from_slice(&request[26..42]);
            response[56] = 1;
            response[57] = 15;
            response[60..64].copy_from_slice(&0x1cb5c415u32.to_le_bytes());
            response[64..68].copy_from_slice(&1u32.to_le_bytes());
            socket.write_u8(19).await?;
            socket.write_all(&response).await?;
        }
        Ok(())
    });
    Ok((route, task))
}

#[laravel::test]
async fn proxy_probe_records_only_current_revision_and_enforces_interval(_app: Application) -> laravel::Result<()> {
    let owner = user().await?;
    let other = user().await?;
    let (route, server) = fake_proxy(true, false, true).await?;
    let id = registry::create(owner, "local", &route).await?;
    assert!(probe::run(other, id).await.is_err());
    probe::scheduled().await?; // opt-in is false
    assert!(probe::history(owner, id).await?.is_empty());
    let samples = probe::run(owner, id).await?;
    server.await??;
    assert_eq!(
        samples.iter().map(|s| s.outcome).collect::<Vec<_>>(),
        vec!["skipped", "ok", "ok", "ok", "ok"]
    );
    assert_eq!(probe::history(owner, id).await?.len(), 5);
    assert!(probe::history(other, id).await?.is_empty());
    assert_eq!(registry::list(owner, 0).await?[0].latest.as_deref(), Some("ok"));
    assert!(probe::run(owner, id).await?.is_empty());
    let (route, server) = fake_proxy(true, true, false).await?;
    registry::update(owner, id, "replacement", &route).await?;
    assert!(probe::history(owner, id).await?.is_empty());
    assert!(registry::list(owner, 0).await?[0].latest.is_none());
    registry::configure(owner, id, true, true).await?;
    probe::scheduled().await?;
    server.await??;
    let history = probe::history(owner, id).await?;
    assert_eq!(history[0].outcome, "skipped");
    assert_eq!(history[2].outcome, "auth_rejected");
    assert_eq!(history.len(), 5);
    assert_eq!(
        db::query!("SELECT count(*) FROM telegram_proxy_probes WHERE proxy_id={id}")
            .scalar::<i64>()
            .await?,
        Some(10)
    );
    Ok(())
}
#[laravel::test]
async fn proxy_probe_distinguishes_tcp_handshake_and_dc_failure(_app: Application) -> laravel::Result<()> {
    let (route, server) = fake_proxy(false, false, false).await?;
    let samples = probe::measure(&route).await;
    server.await??;
    assert_eq!(
        samples.iter().map(|s| s.outcome).collect::<Vec<_>>(),
        vec!["skipped", "ok", "ok", "failed", "skipped"]
    );
    // A closed local listener cannot be misreported as a SOCKS success.
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
    drop(listener);
    let samples = probe::measure(&route).await;
    assert_eq!(
        samples.iter().map(|s| s.outcome).collect::<Vec<_>>(),
        vec!["skipped", "failed", "skipped", "skipped", "skipped"]
    );
    Ok(())
}

#[laravel::test]
async fn proxy_probe_stale_result_is_discarded_and_duplicate_claim_refused(_app: Application) -> laravel::Result<()> {
    let owner = user().await?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
    let id = registry::create(owner, "old", &route).await?;
    let (result, revision) = tokio::join!(probe::run(owner, id), async {
        let (mut socket, _) = listener.accept().await?;
        let mut greeting = [0; 3];
        socket.read_exact(&mut greeting).await?;
        assert!(probe::run(owner, id).await?.is_empty());
        registry::update(owner, id, "new", &ProxyRoute::parse("socks5://127.0.0.1:2081")?).await?;
        socket.write_all(&[5, 255]).await?;
        Ok::<_, laravel::Error>(())
    });
    revision?;
    assert!(result.is_err());
    assert_eq!(registry::route(owner, id).await?.revision, 2);
    assert_eq!(
        db::query!("SELECT count(*) FROM telegram_proxy_probes WHERE proxy_id={id}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

#[laravel::test]
async fn extended_probe_history_is_typed_owner_scoped_and_revision_scoped(_app: Application) -> laravel::Result<()> {
    let owner = user().await?;
    let other = user().await?;
    let route = ProxyRoute::parse("socks5://127.0.0.1:1080")?;
    let id = registry::create(owner, "extended", &route).await?;
    // Synthetic evidence only; no external DNS, gateway or HTTP traffic.
    db::query!("INSERT INTO telegram_proxy_probes(proxy_id,user_id,revision,probe_token,layer,outcome,duration_ms,started_at,http_status,answer_count)
        VALUES({id},{owner},1,gen_random_uuid(),'doh','ok',12,clock_timestamp(),200,1)").insert().await?;
    db::query!("INSERT INTO telegram_proxy_probes(proxy_id,user_id,revision,probe_token,layer,outcome,duration_ms,started_at,out_segments,retransmitted_segments)
        VALUES({id},{owner},1,gen_random_uuid(),'tcp_retransmissions','ok',30,clock_timestamp(),300,2)").insert().await?;
    let history = probe::history(owner, id).await?;
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].layer, "tcp_retransmissions");
    assert_eq!(
        (history[0].out_segments, history[0].retransmitted_segments),
        (Some(300), Some(2))
    );
    assert_eq!((history[1].http_status, history[1].answer_count), (Some(200), Some(1)));
    assert!(probe::history(other, id).await?.is_empty());
    assert!(db::query!("INSERT INTO telegram_proxy_probes(proxy_id,user_id,revision,probe_token,layer,outcome,duration_ms,started_at,http_status)
        VALUES({id},{owner},1,gen_random_uuid(),'tcp','ok',1,clock_timestamp(),200)").insert().await.is_err());
    registry::update(owner, id, "updated", &route).await?;
    assert!(probe::history(owner, id).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn run_availability_measures_protocol_success_and_prerequisite_failure(_app: Application) -> laravel::Result<()> {
    let owner = user().await?;
    let other = user().await?;
    let (route, server) = fake_proxy(false, false, true).await?;
    let id = registry::create(owner, "availability", &route).await?;
    assert_eq!(probe::availability(owner, id).await?.percent(), None);
    probe::run(owner, id).await?;
    server.await??;
    let a = probe::availability(owner, id).await?;
    assert_eq!((a.reachable, a.unreachable, a.unknown, a.running), (1, 0, 0, 0));
    assert_eq!(a.percent(), Some(100.0));
    let runs = probe::run_history(owner, id).await?;
    assert_eq!(runs[0].result.as_deref(), Some("reachable"));
    assert_eq!(runs[0].source, "manual");
    assert!(runs[0].duration_ms.is_some());
    assert!(runs[0].finished_ms.unwrap() >= runs[0].started_ms);
    // Same route, listener no longer exists; failure must not be excluded
    // because MTProto was skipped after its prerequisite failed.
    db::query!("UPDATE telegram_proxies SET next_probe_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    probe::run(owner, id).await?;
    let a = probe::availability(owner, id).await?;
    assert_eq!((a.reachable, a.unreachable, a.unknown), (1, 1, 0));
    assert_eq!(a.percent(), Some(50.0));
    let runs = probe::run_history(owner, id).await?;
    assert_eq!(runs[0].failure_layer.as_deref(), Some("tcp"));
    assert_eq!(runs[0].failure_code.as_deref(), Some("failed"));
    assert!(probe::availability(other, id).await.is_err());
    assert!(probe::run_history(other, id).await?.is_empty());
    registry::update(owner, id, "replacement", &route).await?;
    assert_eq!(probe::availability(owner, id).await?.percent(), None);
    assert!(probe::run_history(owner, id).await?.is_empty());
    Ok(())
}

#[laravel::test]
async fn run_admission_caps_global_concurrency_and_refuses_duplicate_route(_app: Application) -> laravel::Result<()> {
    let owner = user().await?;
    let first = TcpListener::bind(("127.0.0.1", 0)).await?;
    let second = TcpListener::bind(("127.0.0.1", 0)).await?;
    let third = TcpListener::bind(("127.0.0.1", 0)).await?;
    let route = |l: &TcpListener| ProxyRoute::parse(&format!("socks5://{}", l.local_addr().unwrap())).unwrap();
    let a = registry::create(owner, "one", &route(&first)).await?;
    let b = registry::create(owner, "two", &route(&second)).await?;
    let c = registry::create(owner, "three", &route(&third)).await?;
    let (one, two, driver) = tokio::join!(probe::run(owner, a), probe::run(owner, b), async {
        let (mut one, _) = first.accept().await?;
        let (mut two, _) = second.accept().await?;
        let mut greeting = [0; 3];
        one.read_exact(&mut greeting).await?;
        two.read_exact(&mut greeting).await?;
        assert_eq!(probe::availability(owner, a).await?.running, 1);
        assert!(probe::run(owner, c).await?.is_empty());
        assert!(probe::run(owner, a).await?.is_empty());
        assert!(registry::delete(owner, a).await.is_err());
        one.write_all(&[5, 255]).await?;
        two.write_all(&[5, 255]).await?;
        Ok::<_, laravel::Error>(())
    });
    driver?;
    assert_eq!(one?.len(), 5);
    assert_eq!(two?.len(), 5);
    assert!(probe::run_history(owner, c).await?.is_empty());
    assert_eq!(probe::availability(owner, a).await?.unreachable, 1);
    assert_eq!(probe::availability(owner, b).await?.unreachable, 1);
    Ok(())
}

#[laravel::test]
async fn abandoned_probe_is_recovered_as_unknown_not_outage(_app: Application) -> laravel::Result<()> {
    let owner = user().await?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
    let id = registry::create(owner, "abandoned", &route).await?;
    let socket = tokio::select! {
        result=probe::run(owner,id)=>panic!("probe finished before cancellation: {result:?}"),
        accepted=async{
            let (mut socket,_)=listener.accept().await?;
            let mut hello=[0;3];
            socket.read_exact(&mut hello).await?;
            Ok::<_,std::io::Error>(socket)
        }=>accepted?,
    };
    drop(socket);
    assert_eq!(probe::availability(owner, id).await?.running, 1);
    db::query!("UPDATE telegram_proxy_probe_runs SET deadline_at=clock_timestamp()-interval '1 second' WHERE proxy_id={id} AND state='running'").update().await?;
    assert_eq!(probe::recover_expired().await?, 1);
    assert_eq!(probe::recover_expired().await?, 0);
    let a = probe::availability(owner, id).await?;
    assert_eq!((a.reachable, a.unreachable, a.unknown, a.running), (0, 0, 1, 0));
    assert_eq!(a.percent(), None);
    let runs = probe::run_history(owner, id).await?;
    assert_eq!(runs[0].state, "interrupted");
    assert!(runs[0].duration_ms.is_none());
    assert!(probe::history(owner, id).await?.is_empty());
    assert!(probe::run(owner, id).await?.is_empty()); // cooldown survives recovery
    assert_eq!(
        db::query!("SELECT probe_token IS NULL FROM telegram_proxies WHERE id={id}")
            .scalar::<bool>()
            .await?,
        Some(true)
    );
    Ok(())
}

#[laravel::test]
async fn corrupt_route_is_a_configuration_error_and_does_not_starve_scheduler(
    _app: Application,
) -> laravel::Result<()> {
    let owner = user().await?;
    let route = ProxyRoute::parse("socks5://127.0.0.1:1080")?;
    let id = registry::create(owner, "corrupt", &route).await?;
    registry::configure(owner, id, true, true).await?;
    db::query!("UPDATE telegram_proxies SET encrypted_route='invalid' WHERE id={id}")
        .update()
        .await?;
    probe::scheduled().await?;
    let runs = probe::run_history(owner, id).await?;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].state, "configuration_error");
    assert_eq!(runs[0].source, "scheduled");
    assert_eq!(probe::availability(owner, id).await?.percent(), None);
    assert_eq!(probe::availability(owner, id).await?.unknown, 1);
    probe::scheduled().await?;
    assert_eq!(probe::run_history(owner, id).await?.len(), 1);
    Ok(())
}

#[laravel::test]
async fn run_retention_keeps_complete_groups_and_excludes_old_window(_app: Application) -> laravel::Result<()> {
    let owner = user().await?;
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
    drop(listener);
    let id = registry::create(owner, "retention", &route).await?;
    // Populate old evidence without network traffic.
    db::query!("INSERT INTO telegram_proxy_probe_runs(token,proxy_id,user_id,revision,source,mode,state,result,started_at,deadline_at,finished_at)
        SELECT gen_random_uuid(),{id},{owner},1,'legacy','legacy','completed','reachable',
        clock_timestamp()-interval '2 days'-n*interval '1 second',clock_timestamp()-interval '2 days',clock_timestamp()-interval '2 days'
        FROM generate_series(1,305) n").insert().await?;
    db::query!("INSERT INTO telegram_proxy_probes(proxy_id,user_id,revision,probe_token,layer,outcome,duration_ms,started_at)
        SELECT proxy_id,user_id,revision,token,'mtproto','ok',1,started_at FROM telegram_proxy_probe_runs WHERE proxy_id={id}").insert().await?;
    assert_eq!(probe::availability(owner, id).await?.percent(), None);
    probe::run(owner, id).await?;
    assert_eq!(
        db::query!("SELECT count(*) FROM telegram_proxy_probe_runs WHERE proxy_id={id}")
            .scalar::<i64>()
            .await?,
        Some(300)
    );
    assert_eq!(
        db::query!("SELECT count(*) FROM telegram_proxy_probes WHERE proxy_id={id}")
            .scalar::<i64>()
            .await?,
        Some(304)
    );
    assert_eq!(probe::availability(owner, id).await?.percent(), Some(0.0));
    Ok(())
}

#[laravel::test]
async fn old_revision_and_foreign_owner_ciphertexts_fail_closed(_app: Application) -> laravel::Result<()> {
    let owner = user().await?;
    let other = user().await?;
    let route = ProxyRoute::parse("socks5://fixture:synthetic-replay@127.0.0.1:1080")?;
    let id = registry::create(owner, "original", &route).await?;
    let foreign_id = registry::create(other, "foreign", &route).await?;
    let session = sessions::create(owner, sessions::ConnectionKind::Personal).await?;
    registry::assign(owner, session, Some(id)).await?;
    let old = db::query!("SELECT encrypted_route FROM telegram_proxies WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    registry::update(owner, id, "rotated", &route).await?;
    let current = db::query!("SELECT encrypted_route FROM telegram_proxies WHERE id={id}")
        .scalar::<String>()
        .await?
        .unwrap();
    assert_ne!(old, current);
    db::query!("UPDATE telegram_proxies SET encrypted_route={old} WHERE id={id}")
        .update()
        .await?;
    assert!(registry::route(owner, id).await.is_err());
    assert!(registry::assigned(owner, session).await.is_err());
    assert!(probe::run(owner, id).await.is_err());
    let runs = probe::run_history(owner, id).await?;
    assert_eq!(runs[0].state, "configuration_error");
    assert_eq!(probe::availability(owner, id).await?.percent(), None);
    assert!(probe::history(owner, id).await?.is_empty());
    db::query!("UPDATE telegram_proxies SET encrypted_route={current} WHERE id={foreign_id}")
        .update()
        .await?;
    assert!(registry::route(other, foreign_id).await.is_err());
    assert!(registry::update(other, id, "foreign attempt", &route).await.is_err());
    assert!(registry::configure(other, id, false, false).await.is_err());
    assert!(registry::delete(other, id).await.is_err());
    db::query!("UPDATE telegram_proxies SET encrypted_route={current} WHERE id={id}")
        .update()
        .await?;
    assert_eq!(registry::assigned(owner, session).await?.route.as_str(), route.as_str());
    assert_eq!(registry::route(owner, id).await?.revision, 2);
    Ok(())
}

#[laravel::test]
async fn proxy_cli_redacts_route_and_credentials_on_success_and_failure(app: Application) -> laravel::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let owner = user().await?;
    let other = user().await?;
    let (route, server) = fake_proxy(true, true, false).await?;
    let root = tempfile::tempdir()?;
    std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o700))?;
    let file = root.path().join("private-route");
    std::fs::write(&file, route.as_str())?;
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600))?;
    let owner_arg = owner.to_string();
    let result = app
        .command_args(["proxy:create", &owner_arg, "fixture-route", file.to_str().unwrap()])
        .await;
    result
        .assert_successful()
        .assert_error_output_contains("Registered proxy");
    let id = registry::list(owner, 0).await?[0].id;
    let mut results = vec![result];
    let (result, served) = tokio::join!(app.command(&format!("proxy:probe {owner} {id}")), server);
    served??;
    result
        .assert_successful()
        .assert_output_contains("socks5 auth_rejected");
    results.push(result);
    for command in [
        format!("proxy:list {owner}"),
        format!("proxy:history {owner} {id}"),
        format!("proxy:runs {owner} {id}"),
        format!("proxy:availability {owner} {id}"),
    ] {
        let result = app.command(&command).await;
        result.assert_successful();
        results.push(result);
    }
    let result = app.command(&format!("proxy:probe {other} {id}")).await;
    result.assert_failed();
    results.push(result);
    let result = app.command(&format!("proxy:history {other} {id}")).await;
    result.assert_successful().assert_no_output();
    results.push(result);
    let result = app.command(&format!("proxy:runs {other} {id}")).await;
    result.assert_successful().assert_no_output();
    results.push(result);
    let result = app.command(&format!("proxy:availability {other} {id}")).await;
    result.assert_failed();
    results.push(result);
    // Malformed input must not echo the original secret or private filename.
    std::fs::write(&file, "socks5://fixture:synthetic@127.0.0.1:0")?;
    let result = app
        .command_args(["proxy:create", &owner_arg, "invalid", file.to_str().unwrap()])
        .await;
    result.assert_failed();
    results.push(result);
    for result in results {
        for secret in [
            "synthetic",
            "fixture:",
            "socks5://",
            "127.0.0.1",
            file.to_str().unwrap(),
        ] {
            result.assert_output_missing(secret).assert_error_output_missing(secret);
        }
    }
    assert_eq!(probe::availability(owner, id).await?.unreachable, 1);
    Ok(())
}

fn direct_app(allow_direct: bool) -> laravel::Application {
    use app::config::SpoolStorage;
    use std::os::unix::fs::PermissionsExt;

    struct TestSpoolRoot {
        _directory: tempfile::TempDir,
    }

    app::testing::configure()
        .with_env(
            "TELEGRAM_ADMIN_ALLOW_DIRECT",
            if allow_direct { "true" } else { "false" },
        )
        .with_config(|config, _| {
            let directory = tempfile::tempdir().expect("private test spool");
            std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
                .expect("private spool permissions");
            config.set(SpoolStorage {
                path: directory.path().to_str().expect("UTF-8 test path").to_owned(),
                global_limit_bytes: 64 * 1024 * 1024,
                user_limit_bytes: 64 * 1024 * 1024,
                min_free_bytes: 0,
            });
            config.set(TestSpoolRoot { _directory: directory });
        })
        .create()
}

fn direct_disabled_app() -> laravel::Application {
    direct_app(false)
}

fn direct_enabled_app() -> laravel::Application {
    direct_app(true)
}

async fn seed_authorized_session_with_queued_upload(
    app: &laravel::Application,
    actor: &User,
    account_id: i64,
) -> laravel::Result<app::domains::telegram::orchestration::SessionCandidate> {
    use app::domains::{
        telegram::orchestration::SessionCandidate,
        transfers::{ByteCount, durable},
    };
    let owner = i64::try_from(actor.id)?;
    let session_id = sessions::create(owner, sessions::ConnectionKind::Personal).await?;
    db::query!(
        "UPDATE telegram_sessions
         SET state='authorized', telegram_account_id={account_id}, verified_home_dc=2, encrypted_snapshot='fixture'
         WHERE id={session_id} AND user_id={owner}"
    )
    .update()
    .await?;
    let res = app
        .post("/tus")
        .acting_as(actor)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "524288")
        .header("roxifile-telegram-session", session_id.to_string())
        .await;
    res.assert_created();
    let public_id = res.header("location").unwrap().rsplit('/').next().unwrap();
    let transfer = durable::tus_info(owner, public_id).await?.id;
    let ingress = durable::acquire_ingress(owner, transfer, 60).await?;
    let spool = laravel::config().section::<app::config::SpoolStorage>().open()?;
    spool.append_ingress(&ingress, ByteCount::ZERO, vec![7; 524288]).await?;
    Ok(SessionCandidate {
        user_id: owner,
        session_id,
        dc_id: 2,
    })
}

#[laravel::test(app = direct_disabled_app)]
async fn supervisor_excludes_unproxied_session_when_direct_disabled(app: Application) -> laravel::Result<()> {
    use app::domains::telegram::orchestration;
    let actor = User::factory().create().await?;
    let candidate = seed_authorized_session_with_queued_upload(&app, &actor, 910_001).await?;
    assert!(orchestration::candidates(0).await?.is_empty());
    assert!(!orchestration::is_ready(candidate, true).await?);
    Ok(())
}

#[laravel::test(app = direct_enabled_app)]
async fn supervisor_admits_unproxied_session_only_without_configured_proxy(app: Application) -> laravel::Result<()> {
    use app::domains::telegram::orchestration;
    let actor = User::factory().create().await?;
    let owner = i64::try_from(actor.id)?;
    let candidate = seed_authorized_session_with_queued_upload(&app, &actor, 910_002).await?;
    assert_eq!(orchestration::candidates(0).await?, vec![candidate]);
    assert!(orchestration::is_ready(candidate, true).await?);

    let route = ProxyRoute::parse("socks5://127.0.0.1:1089")?;
    let proxy_id = registry::create(owner, "disabled route", &route).await?;
    registry::assign(owner, candidate.session_id, Some(proxy_id)).await?;
    registry::configure(owner, proxy_id, false, false).await?;

    assert!(orchestration::candidates(0).await?.is_empty());
    assert!(!orchestration::is_ready(candidate, true).await?);
    Ok(())
}

#[laravel::test]
async fn gateway_probe_uses_laravel_process_for_ok_failed_timeout_and_skipped(
    _app: Application,
) -> laravel::Result<()> {
    use app::domains::networking::proxy_probe::probe_gateway_ip;
    use std::net::Ipv4Addr;

    let ip = Ipv4Addr::new(10, 0, 0, 1);
    let processes = laravel::process::fake()
        .with(
            "/usr/bin/ping *",
            laravel::process::sequence([
                laravel::process::result().exit_code(0),
                laravel::process::result().exit_code(1),
                laravel::process::result().timed_out(),
                laravel::process::result().exit_code(2),
                laravel::process::result().failed_to_start(std::io::ErrorKind::NotFound),
            ]),
        )
        .prevent_stray_processes();

    assert_eq!(probe_gateway_ip(ip).await.outcome, "ok");
    assert_eq!(probe_gateway_ip(ip).await.outcome, "failed");
    assert_eq!(probe_gateway_ip(ip).await.outcome, "timeout");
    assert_eq!(probe_gateway_ip(ip).await.outcome, "skipped");
    assert_eq!(probe_gateway_ip(ip).await.outcome, "skipped");

    processes.assert_ran_times("/usr/bin/ping -n -q -c 2 -W 1 -w 3 10.0.0.1", 5);
    Ok(())
}
