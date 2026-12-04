use app::{
    models::User,
    support::telegram::{proxy::ProxyRoute, proxy_probe as probe, proxy_registry as registry, registry as sessions},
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
    assert!(registry::assigned(owner, session).await?.route == route);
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
    assert!(snapshot.route == replacement);
    assert_eq!(snapshot.revision, 2);
    registry::configure(owner, id, false, false).await?;
    assert!(registry::assigned(owner, session).await.is_err());
    registry::assign(owner, session, None).await?;
    registry::delete(owner, id).await?;
    assert!(registry::route(owner, id).await.is_err());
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
