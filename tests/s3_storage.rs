use app::models::User;
use laravel::{Application, testing::prelude::*};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[laravel::test]
async fn s3_compatible_connection_crud_sigv4_probe_and_isolation_work(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let stranger = User::factory().create().await?;

    app.get("/storage-network/s3").await.assert_status(401);

    // Local loopback mock S3 server asserting AWS SigV4 header presence.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let status = if req.contains("AWS4-HMAC-SHA256")
                    && req.to_ascii_lowercase().contains("x-amz-date:")
                    && req.to_ascii_lowercase().contains("x-amz-content-sha256:")
                {
                    "200 OK"
                } else {
                    "403 Forbidden"
                };
                let resp = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                let _ = stream.write_all(resp.as_bytes()).await;
            });
        }
    });

    // Reject invalid bucket name or credentials.
    app.post("/storage-network/s3")
        .acting_as(&owner)
        .json(json!({
            "label": "Bad Bucket",
            "endpoint_url": format!("http://{addr}"),
            "region": "us-east-1",
            "bucket": "UPPERCASE_INVALID",
            "access_key_id": "AKIA123456",
            "secret_access_key": "super-secret-s3-value",
        }))
        .await
        .assert_status(422);

    // Valid S3 connection succeeds and masks/withholds secret_access_key.
    let created = app
        .post("/storage-network/s3")
        .acting_as(&owner)
        .json(json!({
            "label": "Home MinIO",
            "endpoint_url": format!("http://{addr}"),
            "region": "us-east-1",
            "bucket": "roxifile-archive",
            "key_prefix": "backup",
            "access_key_id": "AKIA_MINIO_99",
            "secret_access_key": "super-secret-s3-value",
            "path_style": true,
        }))
        .await;
    created.assert_created();
    assert!(!created.text().contains("super-secret-s3-value"));
    assert_eq!(created.json()["data"]["access_key_id_masked"].as_str(), Some("AKIA…99"));
    let conn_id = created.json()["data"]["id"].as_str().unwrap().to_owned();

    // Stranger cannot probe or delete owner's S3 bucket -> 404.
    app.post(format!("/storage-network/s3/{conn_id}/probe"))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.delete(format!("/storage-network/s3/{conn_id}"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    // Probe sends real SigV4 HEAD request to mock S3 server and updates last_probe_ok.
    let probed = app
        .post(format!("/storage-network/s3/{conn_id}/probe"))
        .acting_as(&owner)
        .await;
    probed.assert_ok();
    assert_eq!(probed.json()["data"]["last_probe_ok"].as_bool(), Some(true));

    // Overview lists S3 connection as a provider without leaking secrets.
    let page = app.get("/storage-network").acting_as(&owner).await;
    page.assert_ok();
    assert!(!page.text().contains("super-secret-s3-value"));
    page.assert_inertia().component("StorageNetwork/Index").satisfies(
        "network.providers",
        |providers: Vec<serde_json::Value>| {
            providers
                .iter()
                .any(|p| p["provider_kind"] == "s3_compatible" && p["online"] == true)
        },
    );

    // Owner deletes connection cleanly.
    app.delete(format!("/storage-network/s3/{conn_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();

    Ok(())
}
