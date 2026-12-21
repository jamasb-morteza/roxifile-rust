//! Process-level round trip with real agent, HTTP, disk and PostgreSQL. Only Telegram is simulated.
use super::*;
use serde_json::{Value, json};
use std::{net::SocketAddr, os::unix::process::ExitStatusExt, path::Path, process::Command};

#[test]
#[ignore = "scripts/qa-crash-local.sh --telegram-mesh creates a private PostgreSQL cluster"]
fn linux_agent_round_trip_after_interrupt() {
    let root = crash_cluster_root();
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let app = crash_app(&root);
            app.scope(async || verify_crash_cluster(&root).await).await.unwrap();
            app.command("migrate --force").await.assert_successful();
            app.scope(async || round_trip(&root).await).await.unwrap();
        });
}

struct Browser {
    address: SocketAddr,
    cookie: String,
    csrf: String,
}

impl Browser {
    async fn post(&self, path: &str, body: Value, status: u16) -> laravel::Result<Value> {
        let response = http_request(
            self.address,
            "POST",
            path,
            &[
                ("X-CSRF-TOKEN", self.csrf.clone()),
                ("Cookie", self.cookie.clone()),
                ("Content-Type", "application/json".into()),
                ("Accept", "application/json".into()),
            ],
            &serde_json::to_vec(&body)?,
        )
        .await?;
        assert_eq!(response.status, status, "POST {path}");
        Ok(serde_json::from_slice(&response.body)?)
    }
    async fn copy(&self, body: Value) -> laravel::Result<i64> {
        let response = self.post("/storage-network/cross-transfers", body, 202).await?;
        Ok(response["id"].as_str().unwrap().parse()?)
    }
}

struct Agent<'a> {
    root: &'a Path,
    device: i64,
    share: i64,
}

impl Agent<'_> {
    fn start(&self) -> std::io::Result<HttpServerChild> {
        let agent = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/roxifile-mesh-agent");
        let child = Command::new(agent)
            .args(["serve", "--config"])
            .arg(self.root.join("agent.json"))
            .arg("--root")
            .arg(format!("{}={}", self.share, self.root.join("shared").display()))
            .args(["--listen", "127.0.0.1:0", "--once"])
            .env("NO_PROXY", "127.0.0.1")
            .env("no_proxy", "127.0.0.1")
            .spawn()?;
        Ok(HttpServerChild(child))
    }

    async fn run(&self, interrupt: Option<i64>) -> laravel::Result<i64> {
        let mut process = self.start()?;
        let deadline = Instant::now() + Duration::from_secs(90);
        let checkpoint = loop {
            assert!(Instant::now() < deadline, "agent failed to finish its poll cycle");
            if let Some(status) = process.0.try_wait()? {
                assert!(status.success());
                assert!(interrupt.is_none(), "agent exited before the interruption checkpoint");
                break 0;
            }
            if let Some(id) = interrupt {
                let offset = db::query!("SELECT bytes_transferred FROM storage_provider_transfers WHERE id={id}")
                    .scalar::<i64>()
                    .await?
                    .unwrap();
                if offset >= 2 * PART as i64 {
                    assert_eq!(process.stop()?.signal(), Some(9));
                    break offset;
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        };
        // Only the exited process's lease is advanced. The next process must sign a new session.
        let id = self.device;
        assert_eq!(
            db::query!(
                "UPDATE mesh_devices SET control_session_expires_at=clock_timestamp()-interval '1 second'
            WHERE id={id} AND control_session_required AND control_session_expires_at>clock_timestamp()"
            )
            .update()
            .await?,
            1
        );
        Ok(checkpoint)
    }
}

async fn round_trip(root: &Path) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;
    let session = registry::create(owner, ConnectionKind::Personal).await?;
    db::query!("UPDATE telegram_sessions SET state='authorized',telegram_account_id=123456789,verified_home_dc=2,encrypted_snapshot='simulated-test-only' WHERE id={session}").update().await?;
    let path = root.join("guarded-spool");
    std::fs::create_dir(&path)?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    let limit = ByteCount::new(64 * 1024 * 1024)?;
    let spool = Spool::open(&path, limit, limit, ByteCount::ZERO)?;
    let (mut server, address) = start_http_server(root, &path)?;
    wait_http_server(&mut server, address).await?;
    let (cookies, csrf) = auth_via_http(address, &user.email, "password").await?;
    let browser = Browser {
        address,
        cookie: cookie_header(&cookies),
        csrf,
    };
    let pairing = browser
        .post(
            "/storage-network/pairings",
            json!({"label":"Linux fixture","platform":"linux"}),
            201,
        )
        .await?;
    let paired = browser
        .post(
            "/api/v1/mesh/pair",
            json!({"pairing_code":pairing["pairing_code"],"device_name":"Linux fixture","agent_version":"test"}),
            201,
        )
        .await?;
    let device: i64 = paired["device"]["id"].as_str().unwrap().parse()?;
    let registered = browser
        .post(
            &format!("/storage-network/devices/{device}/roots"),
            json!({
                "label":"Fixture","root_kind":"directory","relative_label_path":"shared",
                "allow_read":true,"allow_write":true,"allow_delete":false
            }),
            201,
        )
        .await?;
    let share: i64 = registered["data"]["id"].as_str().unwrap().parse()?;
    let agent = Agent { root, device, share };
    let config = root.join("agent.json");
    std::fs::write(
        &config,
        serde_json::to_vec(&json!({
            "server_url":format!("http://{address}"),"device_id":device.to_string(),
            "device_name":"Linux fixture","auth_token":paired["auth_token"]
        }))?,
    )?;
    std::fs::set_permissions(config, std::fs::Permissions::from_mode(0o600))?;
    let shared = root.join("shared");
    std::fs::create_dir(&shared)?;
    let backlog = durable::spool::MAX_FORWARD_BACKLOG as usize;
    let bytes = payload(0, backlog + PART + 37);
    std::fs::write(shared.join("sample.bin"), &bytes)?;
    let start = Instant::now();
    let outgoing = browser
        .copy(json!({
            "request_id":"720908a1-f5f1-442f-afec-49111ca19ac2","operation":"copy",
            "source_kind":"mesh","source_device_id":device,"source_root_id":share,"source_object_key":"sample.bin",
            "destination_kind":"telegram","destination_connection_id":session
        }))
        .await?;
    let sent = agent.run(Some(outgoing)).await?;
    assert!(sent < backlog as i64);
    agent.run(None).await?;
    let row=db::query!("SELECT telegram_upload_id,bytes_transferred FROM storage_provider_transfers WHERE id={outgoing} AND status='in_progress'").select_one().await?.unwrap();
    assert_eq!(row.try_get::<i64>("bytes_transferred")?, backlog as i64);
    let child: i64 = row.try_get("telegram_upload_id")?;
    let binding = provider::read(owner, durable::UploadId::from_db(child)?)
        .await?
        .unwrap();
    let sim = Simulator::start(binding, Duration::ZERO, Fault::None).await?;
    let tick = pipeline::tick(&spool, &sim, owner, binding.transfer, "before-resume", nz(4)).await?;
    assert!(tick.progress.confirmed.get() > PART as u64);
    agent.run(None).await?;
    assert_eq!(forward(&spool, &sim, binding, 4).await?, TickOutcome::ReadyToPublish);
    publication::publish_and_verify(&spool, &sim, binding).await?;
    assert_eq!(sim.sends(), bytes.len().div_ceil(PART));
    assert_eq!(sim.publishes(), 1);
    let file=db::query!("SELECT destination_file_id FROM storage_provider_transfers WHERE id={outgoing} AND telegram_upload_id={child} AND verified AND status='completed'").scalar::<i64>().await?.unwrap();
    let incoming = browser
        .copy(json!({
            "request_id":"f70209ff-0c38-4012-9abc-8d8b91a05b31","operation":"copy",
            "source_kind":"telegram","source_file_id":file,"destination_kind":"mesh",
            "destination_device_id":device,"destination_root_id":share,"destination_object_key":"roundtrip.bin"
        }))
        .await?;
    let received = agent.run(Some(incoming)).await?;
    let target = shared.join("roundtrip.bin");
    assert!(received < bytes.len() as i64 && !target.exists());
    agent.run(None).await?;
    assert!(std::fs::read(target)? == bytes);
    assert_eq!(db::query!("SELECT verified AND status='completed' AND destination_sha256=source_sha256 AND bytes_transferred=bytes_total FROM storage_provider_transfers WHERE id={incoming}").scalar::<bool>().await?,Some(true));
    eprintln!(
        "TELEGRAM_MESH_RESULT bytes={} sent_at_kill={sent} received_at_kill={received} backlog={backlog} sends={} publishes=1 exact_round_trip=true elapsed_ms={}",
        bytes.len(),
        sim.sends(),
        start.elapsed().as_millis()
    );
    Ok(())
}
