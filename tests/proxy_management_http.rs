use app::{
    domains::networking::{proxy::ProxyRoute, services::http_connect_bridge::HttpConnectBridge},
    models::User,
};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use std::net::SocketAddr;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
};

async fn spawn_http_connect_res_pq_mock(
    expected_user: &str,
    expected_pass: &str,
    reject_auth: bool,
) -> laravel::Result<(SocketAddr, tokio::task::JoinHandle<()>)> {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let addr = listener.local_addr()?;
    let expected_auth = format!(
        "Proxy-Authorization: Basic {}",
        STANDARD.encode(format!("{expected_user}:{expected_pass}"))
    );
    let task = tokio::spawn(async move {
        if let Ok((mut socket, _)) = listener.accept().await {
            let mut buf = Vec::with_capacity(512);
            let mut b = [0u8; 1];
            while buf.len() < 4096 {
                if socket.read(&mut b).await.unwrap_or(0) == 0 {
                    return;
                }
                buf.push(b[0]);
                if buf.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let headers = String::from_utf8_lossy(&buf);
            assert!(headers.starts_with("CONNECT 149.154.167.51:443 HTTP/1.1\r\n"));
            assert!(headers.contains(&expected_auth));
            if reject_auth {
                let _ = socket
                    .write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\n\r\n")
                    .await;
                return;
            }
            let _ = socket.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").await;
            let mut req = [0u8; 42];
            if socket.read_exact(&mut req).await.is_ok() {
                assert_eq!(&req[..2], &[0xef, 10]);
                assert_eq!(&req[22..26], &0xbe7e8ef1u32.to_le_bytes());
                let mut response = vec![0u8; 76];
                response[16..20].copy_from_slice(&56u32.to_le_bytes());
                response[20..24].copy_from_slice(&0x05162463u32.to_le_bytes());
                response[24..40].copy_from_slice(&req[26..42]);
                response[56] = 1;
                response[57] = 15;
                response[60..64].copy_from_slice(&0x1cb5c415u32.to_le_bytes());
                response[64..68].copy_from_slice(&1u32.to_le_bytes());
                let _ = socket.write_u8(19).await;
                let _ = socket.write_all(&response).await;
            }
        }
    });
    Ok((addr, task))
}

#[laravel::test]
async fn proxy_http_crud_secret_redaction_isolation_and_connection_assignment(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;

    app.get("/account/proxies").await.assert_status(401);

    // Fail closed on unsupported schemes or malformed authorities.
    app.post("/account/proxies")
        .acting_as(&owner)
        .json(json!({ "name": "Bad", "url": "https://127.0.0.1:443" }))
        .await
        .assert_status(422);
    app.post("/account/proxies")
        .acting_as(&owner)
        .json(json!({ "name": "BadAuth", "url": "http://:onlypass@127.0.0.1:8080" }))
        .await
        .assert_status(422);

    // Create SOCKS5 and HTTP CONNECT proxies.
    let s5_res = app
        .post("/account/proxies")
        .acting_as(&owner)
        .json(json!({
            "name": "EU Socks5",
            "url": "socks5://alice:supersecret5@127.0.0.1:1080"
        }))
        .await;
    s5_res.assert_created();
    let s5_id = s5_res.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(s5_res.json()["scheme"], "socks5");
    assert_eq!(s5_res.json()["host"], "127.0.0.1");
    assert_eq!(s5_res.json()["port"], 1080);
    assert_eq!(s5_res.json()["has_auth"], true);

    let hc_res = app
        .post("/account/proxies")
        .acting_as(&owner)
        .json(json!({
            "name": "Corp HTTP",
            "url": "http://bob:httppass9@127.0.0.1:8080"
        }))
        .await;
    hc_res.assert_created();
    let hc_id = hc_res.json()["id"].as_str().unwrap().to_owned();
    assert_eq!(hc_res.json()["scheme"], "http");
    assert_eq!(hc_res.json()["has_auth"], true);

    // Secrets/credentials must never be serialized in list or diagnostics responses.
    let list_res = app.get("/account/proxies").acting_as(&owner).await;
    list_res.assert_ok();
    let raw_list = serde_json::to_string(&list_res.json())?;
    assert!(!raw_list.contains("supersecret5"));
    assert!(!raw_list.contains("httppass9"));
    assert!(!raw_list.contains("alice"));
    assert!(!raw_list.contains("bob"));

    // Cross-owner operations return 404.
    app.get(format!("/account/proxies/{s5_id}/diagnostics"))
        .acting_as(&stranger)
        .await
        .assert_status(404);
    app.patch(format!("/account/proxies/{s5_id}"))
        .acting_as(&stranger)
        .json(json!({ "name": "Hijacked" }))
        .await
        .assert_status(404);
    app.delete(format!("/account/proxies/{s5_id}"))
        .acting_as(&stranger)
        .await
        .assert_status(404);

    // Name-only update retains encrypted route and bumps revision.
    let upd_res = app
        .patch(format!("/account/proxies/{s5_id}"))
        .acting_as(&owner)
        .json(json!({ "name": "پروکسی آزمایشی ۲" }))
        .await;
    upd_res.assert_ok();
    assert_eq!(upd_res.json()["name"], "پروکسی آزمایشی ۲");
    assert_eq!(upd_res.json()["revision"], 2);

    // Create a Telegram connection and assign the HTTP CONNECT proxy to it.
    let conn_res = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Route Target" }))
        .await;
    conn_res.assert_created();
    let conn_id = conn_res.json()["id"].as_str().unwrap().to_owned();

    let created_with_routes = app
        .post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "label": "Multi route", "proxy_ids": [s5_id, hc_id], "proxy_failure_limit": 4 }))
        .await;
    created_with_routes.assert_created();
    assert_eq!(created_with_routes.json()["proxy_ids"], json!([s5_id, hc_id]));
    assert_eq!(created_with_routes.json()["proxy_failure_limit"], 4);
    app.post("/account/telegram-connections")
        .acting_as(&owner)
        .json(json!({ "kind": "personal", "proxy_ids": [s5_id], "proxy_failure_limit": 0 }))
        .await
        .assert_status(422);
    app.post("/account/telegram-connections")
        .acting_as(&stranger)
        .json(json!({ "kind": "personal", "proxy_ids": [s5_id] }))
        .await
        .assert_status(404);
    let other_id = created_with_routes.json()["id"].as_str().unwrap().to_owned();
    app.patch(format!("/account/telegram-connections/{other_id}"))
        .acting_as(&owner)
        .json(json!({"label":"No routes", "proxy_ids":[], "proxy_failure_limit": 7}))
        .await
        .assert_ok()
        .assert_json_path("proxy_ids", json!([]))
        .assert_json_path("proxy_failure_limit", 7);

    let assign_res = app
        .patch(format!("/account/telegram-connections/{conn_id}/proxy"))
        .acting_as(&owner)
        .json(json!({ "proxy_id": hc_id.parse::<i64>()? }))
        .await;
    assign_res.assert_ok();
    assert_eq!(assign_res.json()["proxy_id"], hc_id);

    let ordered = app
        .patch(format!("/account/telegram-connections/{conn_id}/proxy"))
        .acting_as(&owner)
        .json(json!({ "proxy_ids": [s5_id, hc_id], "proxy_failure_limit": 2 }))
        .await;
    ordered.assert_ok();
    assert_eq!(ordered.json()["proxy_ids"], json!([s5_id, hc_id]));
    assert_eq!(ordered.json()["proxy_failure_limit"], 2);

    app.patch(format!("/account/telegram-connections/{conn_id}/proxy"))
        .acting_as(&stranger)
        .json(json!({ "proxy_ids": [s5_id] }))
        .await
        .assert_status(404);
    app.patch(format!("/account/telegram-connections/{conn_id}/proxy"))
        .acting_as(&owner)
        .json(json!({ "proxy_ids": [s5_id, s5_id] }))
        .await
        .assert_status(422);
    app.patch(format!("/account/telegram-connections/{conn_id}/proxy"))
        .acting_as(&owner)
        .json(json!({ "proxy_ids": [s5_id], "proxy_failure_limit": 0 }))
        .await
        .assert_status(422);

    // The card submits route preferences and label together. A bad list rolls back both.
    let path = format!("/account/telegram-connections/{conn_id}");
    app.patch(path.as_str())
        .acting_as(&owner)
        .json(json!({"label":"Via proxies", "proxy_ids":[hc_id,s5_id],"proxy_failure_limit":5}))
        .await
        .assert_ok()
        .assert_json_path("proxy_ids", json!([hc_id, s5_id]))
        .assert_json_path("proxy_failure_limit", 5);
    app.patch(path.as_str())
        .acting_as(&owner)
        .json(json!({"label":"Do not save", "proxy_ids":[hc_id,hc_id],"proxy_failure_limit":1}))
        .await
        .assert_status(422);
    app.patch(path.as_str())
        .acting_as(&owner)
        .json(json!({"label":"Via proxies"}))
        .await
        .assert_ok()
        .assert_json_path("proxy_ids", json!([hc_id, s5_id]));
    for body in [
        json!({}),
        json!({"proxy_ids":null}),
        json!({"proxy_ids":["0"]}),
        json!({"proxy_ids":[s5_id], "proxy_id":null}),
        json!({"proxy_ids":[s5_id], "proxy_failure_limit":11}),
    ] {
        app.patch(format!("{path}/proxy"))
            .acting_as(&owner)
            .json(body)
            .await
            .assert_status(422);
    }
    let conns_json = app.get("/account/telegram-connections").acting_as(&owner).await.json();
    let assigned = conns_json["connections"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == conn_id)
        .unwrap();
    assert_eq!(assigned["proxy_id"], hc_id);
    assert_eq!(assigned["proxy_ids"], json!([hc_id, s5_id]));
    assert_eq!(assigned["proxy_failure_limit"], 5);
    assert_eq!(assigned["label"], "Via proxies");
    app.delete(format!("/account/proxies/{s5_id}"))
        .acting_as(&owner)
        .await
        .assert_status(409);

    // Deleting an assigned proxy is refused (409) until unassigned.
    app.delete(format!("/account/proxies/{hc_id}"))
        .acting_as(&owner)
        .await
        .assert_status(409);

    app.patch(format!("/account/telegram-connections/{conn_id}/proxy"))
        .acting_as(&owner)
        .json(json!({ "proxy_id": Value::Null }))
        .await
        .assert_ok()
        .assert_json_path("proxy_id", Value::Null);

    let unassigned = app.get("/account/telegram-connections").acting_as(&owner).await.json();
    assert!(
        unassigned["connections"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["proxy_ids"] == json!([]))
    );

    app.delete(format!("/account/proxies/{hc_id}"))
        .acting_as(&owner)
        .await
        .assert_status(204);

    Ok(())
}

#[laravel::test]
async fn http_connect_probe_handles_407_and_reachable_res_pq(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;

    // 1. 407 Proxy Auth Required -> http_connect: auth_rejected, run result: unreachable.
    let (bad_addr, bad_task) = spawn_http_connect_res_pq_mock("alice", "wrong", true).await?;
    let create_res = app
        .post("/account/proxies")
        .acting_as(&owner)
        .json(json!({
            "name": "HTTP Auth Reject",
            "url": format!("http://alice:wrong@{bad_addr}")
        }))
        .await;
    create_res.assert_created();
    let pid = create_res.json()["id"].as_str().unwrap().to_owned();

    let probe_bad = app
        .post(format!("/account/proxies/{pid}/probe"))
        .acting_as(&owner)
        .json(json!({ "extended": false }))
        .await;
    probe_bad.assert_ok();
    let bad_json = probe_bad.json();
    let bad_samples = bad_json["samples"].as_array().unwrap();
    assert!(
        bad_samples
            .iter()
            .any(|s| s["layer"] == "http_connect" && s["outcome"] == "auth_rejected")
    );
    assert_eq!(bad_json["diagnostics"]["runs"][0]["result"], "unreachable");
    let _ = bad_task.await;

    // 2. Update proxy to valid HTTP CONNECT mock -> bumps revision & resets cooldown -> reachable!
    let (ok_addr, ok_task) = spawn_http_connect_res_pq_mock("alice", "secret123", false).await?;
    app.patch(format!("/account/proxies/{pid}"))
        .acting_as(&owner)
        .json(json!({
            "name": "HTTP Ready",
            "url": format!("http://alice:secret123@{ok_addr}")
        }))
        .await
        .assert_ok();

    let probe_ok = app
        .post(format!("/account/proxies/{pid}/probe"))
        .acting_as(&owner)
        .json(json!({ "extended": false }))
        .await;
    probe_ok.assert_ok();
    let ok_json = probe_ok.json();
    let ok_samples = ok_json["samples"].as_array().unwrap();
    assert!(
        ok_samples
            .iter()
            .any(|s| s["layer"] == "http_connect" && s["outcome"] == "ok")
    );
    assert!(ok_samples.iter().any(|s| s["layer"] == "dc2" && s["outcome"] == "ok"));
    assert!(
        ok_samples
            .iter()
            .any(|s| s["layer"] == "mtproto" && s["outcome"] == "ok")
    );
    assert_eq!(ok_json["diagnostics"]["runs"][0]["result"], "reachable");
    let _ = ok_task.await;

    Ok(())
}

#[laravel::test]
async fn http_connect_bridge_tunnels_socks5_strictly_through_http_connect(_app: Application) -> laravel::Result<()> {
    // Echo server representing remote destination.
    let echo_listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let echo_addr = echo_listener.local_addr()?;
    tokio::spawn(async move {
        if let Ok((mut s, _)) = echo_listener.accept().await {
            let mut buf = [0u8; 19];
            if s.read_exact(&mut buf).await.is_ok() {
                let _ = s.write_all(&buf).await;
            }
        }
    });

    // Upstream HTTP CONNECT proxy requiring Basic auth and bridging to echo_addr.
    let proxy_listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let proxy_addr = proxy_listener.local_addr()?;
    let expected_auth = format!("Proxy-Authorization: Basic {}", STANDARD.encode("br_u:br_p"));
    tokio::spawn(async move {
        if let Ok((mut client_sock, _)) = proxy_listener.accept().await {
            let mut buf = Vec::new();
            let mut b = [0u8; 1];
            while buf.len() < 4096 {
                if client_sock.read(&mut b).await.unwrap_or(0) == 0 {
                    return;
                }
                buf.push(b[0]);
                if buf.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let headers = String::from_utf8_lossy(&buf);
            assert!(headers.contains(&expected_auth));
            assert!(headers.starts_with(&format!("CONNECT {echo_addr} HTTP/1.1\r\n")));
            if let Ok(mut target) = TcpStream::connect(echo_addr).await {
                let _ = client_sock
                    .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                    .await;
                let _ = tokio::io::copy_bidirectional(&mut client_sock, &mut target).await;
            }
        }
    });

    let route = ProxyRoute::parse(&format!("http://br_u:br_p@{proxy_addr}"))?;
    let bridge = HttpConnectBridge::start(&route).await?;
    let bridge_url = url::Url::parse(&bridge.socks5_url()).unwrap();
    let bridge_addr = format!("{}:{}", bridge_url.host_str().unwrap(), bridge_url.port().unwrap());

    // Wrong SOCKS5 credentials to the loopback bridge must fail closed.
    {
        let mut bad_sock = TcpStream::connect(&bridge_addr).await?;
        bad_sock.write_all(&[5, 1, 2]).await?;
        let mut rep = [0u8; 2];
        bad_sock.read_exact(&mut rep).await?;
        assert_eq!(rep, [5, 2]);
        bad_sock
            .write_all(&[1, 3, b'b', b'a', b'd', 3, b'b', b'a', b'd'])
            .await?;
        bad_sock.read_exact(&mut rep).await?;
        assert_ne!(rep, [1, 0]);
    }

    // Valid ephemeral SOCKS5 credentials tunnel end-to-end through the HTTP CONNECT proxy.
    let mut good_sock = TcpStream::connect(&bridge_addr).await?;
    good_sock.write_all(&[5, 1, 2]).await?;
    let mut method_rep = [0u8; 2];
    good_sock.read_exact(&mut method_rep).await?;
    assert_eq!(method_rep, [5, 2]);

    let u = bridge_url.username().as_bytes();
    let p = bridge_url.password().unwrap_or("").as_bytes();
    let mut auth_req = vec![1u8, u.len() as u8];
    auth_req.extend_from_slice(u);
    auth_req.push(p.len() as u8);
    auth_req.extend_from_slice(p);
    good_sock.write_all(&auth_req).await?;
    let mut auth_rep = [0u8; 2];
    good_sock.read_exact(&mut auth_rep).await?;
    assert_eq!(auth_rep, [1, 0]);

    let std::net::SocketAddr::V4(v4) = echo_addr else {
        panic!("expected ipv4 echo addr");
    };
    let mut connect_req = vec![5, 1, 0, 1];
    connect_req.extend_from_slice(&v4.ip().octets());
    connect_req.extend_from_slice(&v4.port().to_be_bytes());
    good_sock.write_all(&connect_req).await?;
    let mut connect_rep = [0u8; 10];
    good_sock.read_exact(&mut connect_rep).await?;
    assert_eq!(connect_rep[..2], [5, 0]);

    let payload = b"roxi-http-bridge-ok";
    good_sock.write_all(payload).await?;
    let mut echoed = [0u8; 19];
    good_sock.read_exact(&mut echoed).await?;
    assert_eq!(&echoed, payload);

    Ok(())
}
