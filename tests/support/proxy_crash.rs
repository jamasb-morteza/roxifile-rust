// Real subprocesses and committed private PostgreSQL rows; no external probes.
use super::{crash_app, crash_cluster_root, verify_crash_cluster};
use app::{
    domains::networking::{proxy::ProxyRoute, proxy_probe as probe, proxy_registry as registry},
    models::User,
};
use laravel::{db, testing::prelude::*};
use std::{os::unix::process::ExitStatusExt, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    process::{Child, Command},
    time::timeout,
};

fn launch(mode: &str, owner: i64, id: i64) -> std::io::Result<Child> {
    Command::new(std::env::current_exe()?)
        .args(["--exact", "proxy_crash::probe_child", "--ignored", "--nocapture"])
        .env("ROXI_PROBE_MODE", mode)
        .env("ROXI_PROBE_OWNER", owner.to_string())
        .env("ROXI_PROBE_ID", id.to_string())
        .kill_on_drop(true)
        .spawn()
}

#[test]
#[ignore = "only launched by private PostgreSQL probe crash test"]
fn probe_child() {
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build().unwrap().block_on(async {
            crash_app(&root).scope(async || -> laravel::Result<()> {
                verify_crash_cluster(&root).await?;
                let mode = std::env::var("ROXI_PROBE_MODE").unwrap();
                let owner = std::env::var("ROXI_PROBE_OWNER").unwrap().parse::<i64>()?;
                let id = std::env::var("ROXI_PROBE_ID").unwrap().parse::<i64>()?;
                // Guard even fixture subprocesses against non-loopback routes.
                let snapshot = registry::route(owner, id).await?;
                let url = url::Url::parse(snapshot.route.as_str())?;
                assert_eq!(url.host_str(), Some("127.0.0.1"));
                match mode.as_str() {
                    "scheduled" => {
                        // Only the intended local route is eligible at launch.
                        let due = db::query!("SELECT count(*) FROM telegram_proxies WHERE enabled AND scheduled AND next_probe_at<=clock_timestamp()").scalar::<i64>().await?;
                        assert_eq!(due, Some(1));
                        probe::scheduled().await?;
                    }
                    "stale" => assert!(probe::run(owner,id).await.is_err()),
                    "manual" => assert_eq!(probe::run(owner,id).await?.len(),5),
                    _ => panic!("unexpected fixture mode"),
                }
                Ok(())
            }).await.unwrap()
        });
}

async fn listener() -> laravel::Result<(TcpListener, ProxyRoute)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let route = ProxyRoute::parse(&format!("socks5://{}", listener.local_addr()?))?;
    Ok((listener, route))
}

async fn held(listener: &TcpListener) -> laravel::Result<TcpStream> {
    let (mut socket, _) = timeout(Duration::from_secs(8), listener.accept()).await??;
    let mut greeting = [0; 3];
    timeout(Duration::from_secs(2), socket.read_exact(&mut greeting)).await??;
    assert_eq!(greeting, [5, 1, 0]);
    Ok(socket)
}

async fn answer(mut socket: TcpStream) -> laravel::Result<()> {
    socket.write_all(&[5, 0]).await?;
    let mut request = [0; 10];
    socket.read_exact(&mut request).await?;
    assert_eq!(request, [5, 1, 0, 1, 149, 154, 167, 51, 1, 187]);
    socket.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]).await?;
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
    Ok(())
}

async fn due(id: i64) -> laravel::Result<()> {
    db::query!("UPDATE telegram_proxies SET next_probe_at=clock_timestamp()-interval '1 second' WHERE id={id}")
        .update()
        .await?;
    Ok(())
}
async fn expire(id: i64) -> laravel::Result<()> {
    assert_eq!(db::query!("UPDATE telegram_proxy_probe_runs SET deadline_at=clock_timestamp()-interval '1 second' WHERE proxy_id={id} AND state='running'").update().await?,1);
    Ok(())
}
async fn active() -> laravel::Result<i64> {
    Ok(
        db::query!("SELECT count(*) FROM telegram_proxy_probe_runs WHERE state='running'")
            .scalar::<i64>()
            .await?
            .unwrap(),
    )
}
async fn token(id: i64) -> laravel::Result<String> {
    Ok(
        db::query!("SELECT probe_token::text FROM telegram_proxies WHERE id={id}")
            .scalar::<String>()
            .await?
            .unwrap(),
    )
}
async fn no_samples(token: &str) -> laravel::Result<()> {
    assert_eq!(
        db::query!("SELECT count(*) FROM telegram_proxy_probes WHERE probe_token::text={token}")
            .scalar::<i64>()
            .await?,
        Some(0)
    );
    Ok(())
}

#[test]
#[ignore = "requires disposable private PostgreSQL; scripts/qa-crash-local.sh --proxy-probe"]
fn local_probe_process_crash_and_late_result_fencing() {
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let app=crash_app(&root);
        app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
        app.command("migrate --force").await.assert_successful();
        app.scope(async || -> laravel::Result<()> {
            let owner=i64::try_from(User::factory().create().await?.id).unwrap();
            let other=i64::try_from(User::factory().create().await?.id).unwrap();
            let (a_listener,a_route)=listener().await?;
            let (b_listener,b_route)=listener().await?;
            let (c_listener,c_route)=listener().await?;
            let a=registry::create(owner,"scheduled crash",&a_route).await?;
            let b=registry::create(other,"manual stale",&b_route).await?;
            let c=registry::create(owner,"next scheduled",&c_route).await?;

            // Establish a real measured success to preserve across the crash.
            let (result,server)=tokio::join!(probe::run(owner,a),async {answer(held(&a_listener).await?).await});
            assert_eq!(result?.len(),5);
            server?;
            assert_eq!(probe::availability(owner,a).await?.percent(),Some(100.0));
            registry::configure(owner,a,true,true).await?;
            let mut first=launch("scheduled",owner,a)?;
            let mut a_socket=held(&a_listener).await?;
            let a_token=token(a).await?;
            let cooldown=probe::availability(owner,a).await?.next_due_ms;

            let mut second=launch("stale",other,b)?;
            let b_socket=held(&b_listener).await?;
            let b_token=token(b).await?;
            assert_eq!(active().await?,2);
            registry::configure(owner,c,true,true).await?;
            assert!(probe::run(owner,c).await?.is_empty());
            // A running claim blocks deletion and a duplicate manual request.
            assert!(registry::delete(owner,a).await.is_err());
            assert!(probe::run(owner,a).await?.is_empty());
            assert_eq!(probe::recover_expired().await?,0);

            first.start_kill()?;
            assert_eq!(timeout(Duration::from_secs(3),first.wait()).await??.signal(),Some(9));
            assert_eq!(timeout(Duration::from_secs(2),a_socket.read_u8()).await?.unwrap_err().kind(),std::io::ErrorKind::UnexpectedEof);
            assert_eq!(active().await?,2);
            assert_eq!(probe::recover_expired().await?,0);
            no_samples(&a_token).await?;

            // Only private fixture time is advanced. Scheduler discovers the
            // expired claim and the next eligible route, not a supplied ID.
            expire(a).await?;
            let (scheduled,server)=tokio::join!(probe::scheduled(),async {answer(held(&c_listener).await?).await});
            scheduled?;
            server?;
            let a_state=probe::availability(owner,a).await?;
            assert_eq!((a_state.reachable,a_state.unreachable,a_state.unknown,a_state.running),(1,0,1,0));
            assert_eq!(a_state.percent(),Some(100.0));
            assert_eq!(a_state.next_due_ms,cooldown);
            let rows=probe::run_history(owner,a).await?;
            let crashed=rows.iter().find(|r| r.token==a_token).unwrap();
            assert_eq!((crashed.state.as_str(),crashed.source.as_str()),("interrupted","scheduled"));
            assert!(crashed.finished_ms.is_some() && crashed.duration_ms.is_none() && crashed.result.is_none() && crashed.failure_code.is_none());
            assert_eq!(probe::history(owner,a).await?.len(),5);
            no_samples(&a_token).await?;
            assert!(probe::run(owner,a).await?.is_empty());
            assert_eq!(probe::availability(owner,c).await?.reachable,1);
            assert_eq!(probe::run_history(owner,c).await?[0].source,"scheduled");

            // One free global slot is not sufficient for a duplicate route.
            assert_eq!(active().await?,1);
            due(b).await?;
            assert!(probe::run(other,b).await?.is_empty());
            assert_eq!(token(b).await?,b_token);

            // Expire the still-live manual process and admit a successor
            // before returning its old reply. The old token cannot settle
            // samples or clear the successor's token.
            expire(b).await?;
            assert_eq!(probe::recover_expired().await?,1);
            assert_eq!(probe::recover_expired().await?,0);
            assert_eq!(probe::availability(other,b).await?.percent(),None);
            due(b).await?;
            let mut successor=launch("manual",other,b)?;
            let successor_socket=held(&b_listener).await?;
            let fresh_token=token(b).await?;
            assert_ne!(fresh_token,b_token);
            assert!(second.try_wait()?.is_none());
            answer(b_socket).await?;
            assert!(timeout(Duration::from_secs(4),second.wait()).await??.success());
            assert_eq!(token(b).await?,fresh_token);
            assert_eq!(active().await?,1);
            no_samples(&b_token).await?;
            answer(successor_socket).await?;
            assert!(timeout(Duration::from_secs(4),successor.wait()).await??.success());
            let state=probe::availability(other,b).await?;
            assert_eq!((state.reachable,state.unreachable,state.unknown,state.running),(1,0,1,0));
            assert_eq!(state.percent(),Some(100.0));

            // First route can be scheduled again only after cooldown.
            due(a).await?;
            let (scheduled,server)=tokio::join!(probe::scheduled(),async {answer(held(&a_listener).await?).await});
            scheduled?;
            server?;
            let state=probe::availability(owner,a).await?;
            assert_eq!((state.reachable,state.unreachable,state.unknown,state.running),(2,0,1,0));
            assert_eq!(probe::history(owner,a).await?.len(),10);
            assert!(probe::history(other,a).await?.is_empty());
            assert_eq!(active().await?,0);
            assert_eq!(probe::recover_expired().await?,0);
            println!("PROBE_CRASH_RESULT sigkill=9 independent_processes=3 max_admitted=2 interrupted=2 stale_samples=0 stale_valid_reply_rejected=true duplicate_route_blocked=true successor_preserved=true cooldown_preserved=true availability_unchanged=true scheduled_recovered=true");
            Ok(())
        }).await.unwrap()
    });
}
