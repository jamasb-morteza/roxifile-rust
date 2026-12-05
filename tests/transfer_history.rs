#[path = "support/tus_app.rs"]
mod tus_app;

use app::models::User;
use laravel::{db, testing::prelude::*};

#[laravel::test(app = tus_app::isolated_tus_app)]
async fn completed_transfer_history_is_owner_scoped_and_keyset_paginated(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;
    let owner = i64::try_from(user.id).unwrap();
    db::query!(
        "INSERT INTO upload_transfers (
            user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,
            publication_key,destination_key,source_digest,verified_digest,verified_bytes,
            destination_verified_at,file_identifier,tus_enabled,tus_expires_at,tus_metadata
         )
         SELECT {owner},8,8,8,4,2,4,'completed',
            'history-'||n::text,'telegram:saved_messages',decode(repeat('ab',32),'hex'),
            decode(repeat('ab',32),'hex'),8,transaction_timestamp()-CASE WHEN n<=26 THEN interval '1 second' ELSE interval '2 seconds' END,
            'telegram:saved_messages:test',TRUE,clock_timestamp()+interval '1 hour',
            'filename '||encode(convert_to('history-'||n::text||'.bin','UTF8'),'base64')
         FROM generate_series(1,52) AS n"
    )
    .insert()
    .await?;
    db::query!(
        "INSERT INTO upload_transfers (
            user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,
            publication_key,destination_key,source_digest,verified_digest,verified_bytes,
            destination_verified_at,file_identifier
         ) VALUES (
            {owner},8,8,8,4,2,4,'completed','legacy-history','telegram:saved_messages',
            decode(repeat('cd',32),'hex'),decode(repeat('cd',32),'hex'),8,
            transaction_timestamp()+interval '2 seconds','telegram:saved_messages:legacy'
         )"
    )
    .insert()
    .await?;

    let first = app.get("/transfers/history").acting_as(&user).await;
    first
        .assert_ok()
        .assert_json_count_at("data", 50)
        .assert_json_path("data.0.name", "history-26.bin")
        .assert_json_path("data.0.size_bytes", "8");
    let cursor = first.json()["next_cursor"].as_str().unwrap().to_owned();
    assert!(first.json()["data"][0]["completed_at_unix"].as_str().is_some());
    assert!(first.json()["data"][0]["transfer_id"].as_str().is_some());
    assert!(
        first.json()["data"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["name"] != "legacy-history")
    );

    let second = app
        .get(format!("/transfers/history?before={cursor}"))
        .acting_as(&user)
        .await;
    second
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.name", "history-28.bin")
        .assert_json_path("data.1.name", "history-27.bin");
    assert!(second.json()["next_cursor"].is_null());

    app.get("/transfers/history")
        .acting_as(&other)
        .await
        .assert_ok()
        .assert_json_count_at("data", 0);
    app.get("/transfers/history?before=0")
        .acting_as(&user)
        .await
        .assert_status(400);
    assert_ne!(app.get("/transfers/history").await.status().as_u16(), 200);
    Ok(())
}
