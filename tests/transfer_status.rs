#[path = "support/tus_app.rs"]
mod tus_app;

use app::models::User;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{db, testing::prelude::*};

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
    let public_id = location.strip_prefix("/tus/").unwrap().to_owned();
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
        .assert_json_path("uploads.0.active_part_claims", 0)
        .assert_json_path("uploads.0.concurrency", serde_json::Value::Null)
        .assert_json_count_at("downloads", 0);

    let row = db::query!("SELECT id,generation FROM upload_transfers WHERE tus_id={public_id}::uuid")
        .select_one()
        .await?
        .unwrap();
    let transfer_id = row.try_get::<i64>("id")?;
    let generation = row.try_get::<i64>("generation")?;
    let fence = 1_i64;
    db::query!("UPDATE upload_transfers SET state='transferring',fence={fence},lease_owner='status-test',lease_expires_at=clock_timestamp()+interval '30 seconds' WHERE id={transfer_id}")
        .update()
        .await?;
    db::query!("INSERT INTO upload_transfer_parts (transfer_id,generation,part_index,start_byte,end_byte,digest,attempt,claim_fence) VALUES ({transfer_id},{generation},0,0,4,decode(repeat('00',32),'hex'),1,{fence}),({transfer_id},{generation},1,4,8,decode(repeat('00',32),'hex'),1,{fence})")
        .insert()
        .await?;
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_json_path("uploads.0.active_part_claims", 2);
    db::query!("UPDATE upload_transfer_parts SET acknowledged_at=clock_timestamp() WHERE transfer_id={transfer_id} AND part_index=0")
        .update()
        .await?;
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_json_path("uploads.0.active_part_claims", 1);

    db::query!("UPDATE upload_transfers SET fence=2 WHERE id={transfer_id}")
        .update()
        .await?;
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_json_path("uploads.0.active_part_claims", 0);

    db::query!("UPDATE upload_transfers SET fence={fence},lease_expires_at=clock_timestamp()-interval '1 second' WHERE id={transfer_id}")
        .update()
        .await?;
    app.get("/transfers/status")
        .acting_as(&user)
        .await
        .assert_json_path("uploads.0.active_part_claims", 0);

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
