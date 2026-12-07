use app::models::User;
use laravel::{db, testing::prelude::*};
use serde_json::{Value, json};

async fn create_ordinary_verified_file(owner: i64, name: &str) -> laravel::Result<i64> {
    let session = db::query!(
        "INSERT INTO telegram_sessions(user_id,kind,state,telegram_account_id,encrypted_snapshot)
         VALUES({owner},'personal','authorized',{owner},'synthetic')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    let pub_key = format!("ordinary-pub-{owner}");
    let transfer = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
         VALUES({owner},12,12,12,12,1,1,'completed',{pub_key},'synthetic',decode(repeat('00',32),'hex'),decode(repeat('00',32),'hex'),12,clock_timestamp(),'synthetic')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    db::query!(
        "INSERT INTO telegram_upload_bindings(transfer_id,user_id,session_id,account_id,dc_id)
         VALUES({transfer},{owner},{session},{owner},2)"
    )
    .insert()
    .await?;

    db::query!(
        "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type)
         SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,'text/plain'
         FROM upload_transfers WHERE id={transfer}"
    )
    .insert()
    .await?;

    let file_id = db::query!(
        "INSERT INTO files(user_id,object_id,directory_id,name)
         VALUES({owner},{transfer},NULL,{name})
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    Ok(file_id)
}

async fn create_protected_transfer(owner: i64) -> laravel::Result<i64> {
    let envelope = json!({
        "version": 1,
        "salt": "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
        "iv": "BBBBBBBBBBBBBBBB",
        "ciphertext": "Q2xhc3NpZmllZCBzZWNyZXQ="
    });
    let envelope_text = envelope.to_string();

    let id = db::query!(
        "INSERT INTO upload_transfers(
            user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,
            state,tus_enabled,tus_expires_at,tus_metadata,
            protected_header,expected_ciphertext_sha256,protected_filename,protected_metadata,protected_plaintext_mime
        )
        VALUES(
            {owner},1024,0,0,524288,1,1,
            'queued',true,clock_timestamp() + interval '1 day','',
            decode('524f584946303031' || repeat('07',56),'hex'),
            decode(repeat('ab',32),'hex'),
            'secret_passport_01',
            CAST({envelope_text} AS jsonb),
            NULL
        )
        RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;

    Ok(id)
}

fn search_url(spec: Value) -> String {
    let mut query = url::form_urlencoded::Serializer::new(String::new());
    query.append_pair("spec", &spec.to_string());
    format!("/search/results?{}", query.finish())
}

#[laravel::test]
async fn protected_uploads_never_leak_into_server_search_or_tags(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let owner = i64::try_from(user.id)?;

    let ordinary_id = create_ordinary_verified_file(owner, "public-notes.txt").await?;
    let protected_id = create_protected_transfer(owner).await?;

    // Database invariant: protected transfers are fenced from entering storage_objects.
    let promote_attempt = db::query!(
        "INSERT INTO storage_objects(id,user_id,original_name,size_bytes,sha256,verified_at,mime_type)
         VALUES({protected_id},{owner},'secret_passport_01',1024,decode(repeat('ab',32),'hex'),clock_timestamp(),'text/plain')"
    )
    .insert()
    .await;
    assert!(
        promote_attempt.is_err(),
        "protected upload transfer must be blocked from entering ordinary storage_objects"
    );

    // Server search must never surface protected filenames, envelopes, or ciphertexts.
    for spec in [
        json!({ "q": "secret" }),
        json!({ "q": "secret_passport_01", "mode": "exact" }),
        json!({ "q": "Classified", "mode": "fulltext" }),
        json!({ "q": "Q2xhc3NpZmllZCBzZWNyZXQ" }),
        json!({ "metadata_key": "ciphertext", "metadata_value": "Q2xhc3NpZmllZCBzZWNyZXQ=" }),
        json!({ "description": "secret" }),
        json!({ "tags": ["classified"], "tag_mode": "any" }),
        json!({ "conditions": { "op": "tag", "value": "classified" } }),
    ] {
        app.get(search_url(spec))
            .acting_as(&user)
            .await
            .assert_ok()
            .assert_json_count_at("data", 0);
    }

    // Ordinary verified catalog files remain discoverable.
    app.get(search_url(json!({ "q": "public-notes" })))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", ordinary_id.to_string());

    app.get(search_url(json!({ "encryption": "not_managed" })))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", ordinary_id.to_string());

    // Requesting server-side indexing/filtering of encrypted items fails closed without silent downgrade.
    app.get(search_url(json!({ "encryption": "encrypted" })))
        .acting_as(&user)
        .await
        .assert_status(422);

    Ok(())
}
