#[path = "support/tus_app.rs"]
mod tus_app;

use app::models::User;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::testing::prelude::*;

#[laravel::test(app = tus_app::isolated_tus_app)]
async fn status_is_owner_scoped_and_uses_committed_decimal_strings(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let fingerprint = "a".repeat(64);
    let nonce = "12345678-1234-4321-8765-123456789abc";
    let metadata = format!(
        "filename dGVzdC50eHQ=,roxifile-fingerprint {},roxifile-client-id {}",
        STANDARD.encode(&fingerprint),
        STANDARD.encode(nonce)
    );
    let created = app
        .post("/tus")
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-length", "8")
        .header("upload-metadata", &metadata)
        .await;
    created.assert_created();
    let location = created.header("location").unwrap().to_owned();
    app.patch(&location)
        .acting_as(&user)
        .header("tus-resumable", "1.0.0")
        .header("upload-offset", "0")
        .header("content-type", "application/offset+octet-stream")
        .body(b"abcd".to_vec())
        .await
        .assert_status(204);
    let status = app.get("/transfers/status").acting_as(&user).await;
    status
        .assert_ok()
        .assert_json_path("owner", user.id.to_string())
        .assert_json_count_at("uploads", 1)
        .assert_json_path("uploads.0.name", "test.txt")
        .assert_json_path("uploads.0.fingerprint", fingerprint)
        .assert_json_path("uploads.0.client_id", nonce)
        .assert_json_path("uploads.0.total_bytes", "8")
        .assert_json_path("uploads.0.ingress_bytes", "4")
        .assert_json_path("uploads.0.confirmed_bytes", "0")
        .assert_json_path("uploads.0.verified", false)
        .assert_json_count_at("downloads", 0);
    app.get("/transfers/status")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("uploads", 0)
        .assert_json_count_at("downloads", 0)
        .assert_json_count_at("connections", 0);
    assert_ne!(app.get("/transfers/status").await.status().as_u16(), 200);
    Ok(())
}
