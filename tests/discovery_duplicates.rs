use app::models::User;
use laravel::{db, testing::prelude::*};

async fn create_file_with_digest(
    owner: u64,
    name: &str,
    sha256_hex: &str,
    size_bytes: i64,
    seq: i64,
    deleted: bool,
) -> laravel::Result<i64> {
    let owner = i64::try_from(owner)?;
    let pub_key = format!("dup-fixture-{owner}-{seq}");
    let transfer = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
         VALUES({owner},{size_bytes},{size_bytes},{size_bytes},{size_bytes},1,1,'completed',{pub_key},'synthetic',decode({sha256_hex},'hex'),decode({sha256_hex},'hex'),{size_bytes},clock_timestamp(),'synthetic')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    db::query!(
        "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type)
         SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,'application/octet-stream'
         FROM upload_transfers WHERE id={transfer}"
    )
    .insert()
    .await?;

    let id = db::query!(
        "INSERT INTO files(user_id,object_id,directory_id,name,deleted_at)
         VALUES({owner},{transfer},NULL,{name},CASE WHEN {deleted} THEN clock_timestamp() ELSE NULL END)
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    Ok(id)
}

#[laravel::test]
async fn duplicate_detector_groups_active_files_by_sha256_and_scopes_by_owner(app: Application) -> laravel::Result<()> {
    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;

    let digest_large = "aa".repeat(32);
    let digest_small = "bb".repeat(32);
    let digest_unique = "cc".repeat(32);
    let digest_with_trash = "dd".repeat(32);

    // Three copies of a 2000-byte file => reclaimable = 4000 bytes.
    create_file_with_digest(alice.id, "video-1.bin", &digest_large, 2000, 1, false).await?;
    create_file_with_digest(alice.id, "video-copy.bin", &digest_large, 2000, 2, false).await?;
    create_file_with_digest(alice.id, "video-backup.bin", &digest_large, 2000, 3, false).await?;

    // Two copies of a 500-byte file => reclaimable = 500 bytes.
    create_file_with_digest(alice.id, "doc-a.bin", &digest_small, 500, 4, false).await?;
    create_file_with_digest(alice.id, "doc-b.bin", &digest_small, 500, 5, false).await?;

    // Single unique file => must NOT appear.
    create_file_with_digest(alice.id, "unique.bin", &digest_unique, 9000, 6, false).await?;

    // One active + one trashed file with same digest => active count is 1, must NOT appear.
    create_file_with_digest(alice.id, "kept.bin", &digest_with_trash, 4096, 7, false).await?;
    create_file_with_digest(alice.id, "trashed.bin", &digest_with_trash, 4096, 8, true).await?;

    // Bob's files with the same digest as Alice's unique file must stay isolated to Bob.
    create_file_with_digest(bob.id, "bob-1.bin", &digest_unique, 9000, 9, false).await?;
    create_file_with_digest(bob.id, "bob-2.bin", &digest_unique, 9000, 10, false).await?;

    // Unauthenticated users cannot access duplicate reports.
    app.get("/files/duplicates")
        .header("Accept", "application/json")
        .await
        .assert_status(401);

    let alice_resp = app
        .get("/files/duplicates")
        .acting_as(&alice)
        .header("Accept", "application/json")
        .await;
    alice_resp.assert_ok();
    let report = alice_resp.json();
    assert_eq!(report["total_groups"].as_u64(), Some(2));
    assert_eq!(report["total_reclaimable_bytes"].as_i64(), Some(4500));

    let groups = report["groups"].as_array().expect("groups array");
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0]["sha256"].as_str(), Some(digest_large.as_str()));
    assert_eq!(groups[0]["copy_count"].as_i64(), Some(3));
    assert_eq!(groups[0]["reclaimable_bytes"].as_i64(), Some(4000));
    assert_eq!(groups[1]["sha256"].as_str(), Some(digest_small.as_str()));
    assert_eq!(groups[1]["copy_count"].as_i64(), Some(2));
    assert_eq!(groups[1]["reclaimable_bytes"].as_i64(), Some(500));

    let bob_resp = app
        .get("/files/duplicates")
        .acting_as(&bob)
        .header("Accept", "application/json")
        .await;
    bob_resp.assert_ok();
    let bob_report = bob_resp.json();
    assert_eq!(bob_report["total_groups"].as_u64(), Some(1));
    assert_eq!(bob_report["total_reclaimable_bytes"].as_i64(), Some(9000));
    assert_eq!(bob_report["groups"][0]["sha256"].as_str(), Some(digest_unique.as_str()));

    Ok(())
}
