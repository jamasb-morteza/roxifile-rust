use app::domains::protection::dto::devices::{compute_device_proof_digest, encode_hex};
use app::models::User;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use laravel::{db, testing::prelude::*};
use serde_json::json;
use sha2::{Digest, Sha256};

async fn create_verified_file(owner: i64, name: &str, seq: i64) -> laravel::Result<i64> {
    let session = match db::query!(
        "SELECT id FROM telegram_sessions WHERE user_id = {owner} AND telegram_account_id = {owner} LIMIT 1"
    )
    .scalar::<i64>()
    .await?
    {
        Some(id) => id,
        None => db::query!(
            "INSERT INTO telegram_sessions(user_id,kind,state,telegram_account_id,encrypted_snapshot)
             VALUES({owner},'personal','authorized',{owner},'synthetic')
             RETURNING id"
        )
        .insert_returning()
        .await?
        .unwrap()
        .try_get::<i64>("id")?,
    };

    let pub_key = format!("ws-fixture-{owner}-{seq}");
    let transfer = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
         VALUES({owner},64,64,64,64,1,1,'completed',{pub_key},'synthetic',decode(repeat('22',32),'hex'),decode(repeat('22',32),'hex'),64,clock_timestamp(),'synthetic')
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

async fn register_and_verify_device(app: &Application, user: &User, seed: u8) -> laravel::Result<()> {
    let mut spki = vec![0x30u8; 390];
    spki[1] = seed;
    let spki_b64 = STANDARD.encode(&spki);
    let fp = encode_hex(&Sha256::digest(&spki));
    let reg = app
        .post("/protection/devices")
        .acting_as(user)
        .json(json!({ "name": "Workspace Device", "fingerprint": fp, "public_key_spki": spki_b64 }))
        .await;
    reg.assert_created();
    let dev_id = reg.json()["id"].as_str().unwrap().to_owned();
    let nonce = reg.json()["challenge_nonce"].as_str().unwrap().to_owned();
    let digest = compute_device_proof_digest(i64::try_from(user.id)?, &fp, &nonce);
    app.post(format!("/protection/devices/{dev_id}/verify"))
        .acting_as(user)
        .json(json!({ "proof_digest": digest }))
        .await
        .assert_ok();
    Ok(())
}

#[laravel::test]
async fn workspace_invitations_role_hierarchy_and_member_management(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let manager = User::factory().create().await?;
    let member = User::factory().create().await?;
    let stranger = User::factory().create().await?;

    let ws = app
        .post("/workspaces")
        .acting_as(&owner)
        .json(json!({ "name": "Design Team", "description": "Shared specs" }))
        .await;
    ws.assert_created();
    let ws_id = ws.json()["id"].as_str().unwrap().to_owned();

    // Owner invites manager and member; manager accepts.
    let inv_mgr = app
        .post(format!("/workspaces/{ws_id}/invitations"))
        .acting_as(&owner)
        .json(json!({ "email": manager.email, "role": "manager" }))
        .await;
    inv_mgr.assert_created();
    let mgr_token = inv_mgr.json()["token"].as_str().unwrap().to_owned();

    // Wrong account cannot accept manager invitation -> 403.
    app.post(format!("/workspaces/invitations/{mgr_token}/accept"))
        .acting_as(&stranger)
        .await
        .assert_status(403);

    // Correct verified invitee accepts -> joins as manager.
    app.post(format!("/workspaces/invitations/{mgr_token}/accept"))
        .acting_as(&manager)
        .await
        .assert_ok()
        .assert_json_path("role", "manager");

    // Manager invites member as viewer; manager cannot invite as manager (403).
    app.post(format!("/workspaces/{ws_id}/invitations"))
        .acting_as(&manager)
        .json(json!({ "email": member.email, "role": "manager" }))
        .await
        .assert_status(403);

    let inv_mem = app
        .post(format!("/workspaces/{ws_id}/invitations"))
        .acting_as(&manager)
        .json(json!({ "email": member.email, "role": "viewer" }))
        .await;
    inv_mem.assert_created();
    let mem_token = inv_mem.json()["token"].as_str().unwrap().to_owned();

    app.post(format!("/workspaces/invitations/{mem_token}/accept"))
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_json_path("role", "viewer");

    // Manager promotes viewer to editor, cannot promote to manager or demote owner.
    app.patch(format!("/workspaces/{ws_id}/members/{}", member.id))
        .acting_as(&manager)
        .json(json!({ "role": "editor" }))
        .await
        .assert_ok();
    app.patch(format!("/workspaces/{ws_id}/members/{}", owner.id))
        .acting_as(&manager)
        .json(json!({ "role": "viewer" }))
        .await
        .assert_status(403);

    // Pending invitation revocation works; stranger cannot access workspace (404).
    let inv_extra = app
        .post(format!("/workspaces/{ws_id}/invitations"))
        .acting_as(&owner)
        .json(json!({ "email": stranger.email, "role": "viewer" }))
        .await;
    inv_extra.assert_created();
    let extra_inv_id = inv_extra.json()["invitation"]["id"].as_str().unwrap().to_owned();
    let extra_token = inv_extra.json()["token"].as_str().unwrap().to_owned();

    app.delete(format!("/workspaces/{ws_id}/invitations/{extra_inv_id}"))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.post(format!("/workspaces/invitations/{extra_token}/accept"))
        .acting_as(&stranger)
        .await
        .assert_status(410);
    app.get(format!("/workspaces/{ws_id}"))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    // Owner removes member.
    app.delete(format!("/workspaces/{ws_id}/members/{}", member.id))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.get(format!("/workspaces/{ws_id}"))
        .acting_as(&member)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn workspace_delegated_files_editing_comments_activity_and_unread_indicators(
    app: Application,
) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let editor = User::factory().create().await?;
    let viewer = User::factory().create().await?;
    let editor_id = i64::try_from(editor.id)?;

    let ws = app
        .post("/workspaces")
        .acting_as(&owner)
        .json(json!({ "name": "Engineering Hub" }))
        .await;
    ws.assert_created();
    let ws_id = ws.json()["id"].as_str().unwrap().to_owned();

    for (u, role) in [(&editor, "editor"), (&viewer, "viewer")] {
        let inv = app
            .post(format!("/workspaces/{ws_id}/invitations"))
            .acting_as(&owner)
            .json(json!({ "email": u.email, "role": role }))
            .await;
        inv.assert_created();
        let tok = inv.json()["token"].as_str().unwrap().to_owned();
        app.post(format!("/workspaces/invitations/{tok}/accept"))
            .acting_as(u)
            .await
            .assert_ok();
    }

    // Editor owns a verified file and attaches it cleanly; viewer cannot attach files (403).
    let file_id = create_verified_file(editor_id, "roadmap-draft.md", 1).await?;
    let owner_file_id = create_verified_file(i64::try_from(owner.id)?, "owner-brief.md", 2).await?;

    app.post(format!("/workspaces/{ws_id}/files"))
        .acting_as(&viewer)
        .json(json!({ "file_id": owner_file_id }))
        .await
        .assert_status(403);

    app.post(format!("/workspaces/{ws_id}/files"))
        .acting_as(&editor)
        .json(json!({ "file_id": file_id }))
        .await
        .assert_created();

    // Viewer cannot rename file (403); editor can rename file (200) and viewer can comment.
    app.patch(format!("/workspaces/{ws_id}/files/{file_id}"))
        .acting_as(&viewer)
        .json(json!({ "display_name": "hacked.md" }))
        .await
        .assert_status(403);
    app.patch(format!("/workspaces/{ws_id}/files/{file_id}"))
        .acting_as(&editor)
        .json(json!({ "display_name": "roadmap-v2.md" }))
        .await
        .assert_ok()
        .assert_json_path("display_name", "roadmap-v2.md");
    app.post(format!("/workspaces/{ws_id}/comments"))
        .acting_as(&viewer)
        .json(json!({ "file_id": file_id, "body": "Looks solid!" }))
        .await
        .assert_created();

    // Owner has unread notifications from editor + viewer actions until marking read.
    let detail_before = app.get(format!("/workspaces/{ws_id}")).acting_as(&owner).await;
    detail_before.assert_ok();
    assert!(detail_before.json()["unread_count"].as_i64().unwrap() >= 3);
    assert_eq!(detail_before.json()["comments"][0]["body"], "Looks solid!");

    app.post(format!("/workspaces/{ws_id}/read"))
        .acting_as(&owner)
        .await
        .assert_ok();
    app.get(format!("/workspaces/{ws_id}"))
        .acting_as(&owner)
        .await
        .assert_ok()
        .assert_json_path("unread_count", 0);

    Ok(())
}

#[laravel::test]
async fn encrypted_workspace_requires_verified_device_identity(app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let uploader = User::factory().create().await?;
    let uploader_id = i64::try_from(uploader.id)?;

    // Creating an encrypted workspace without an active device fails closed.
    app.post("/workspaces")
        .acting_as(&owner)
        .json(json!({ "name": "Zero-Trust Vault", "encrypted": true }))
        .await
        .assert_status(422);

    // After owner registers & verifies device, encrypted workspace creation succeeds.
    register_and_verify_device(&app, &owner, 88).await?;
    let ws = app
        .post("/workspaces")
        .acting_as(&owner)
        .json(json!({ "name": "Zero-Trust Vault", "encrypted": true }))
        .await;
    ws.assert_created();
    let ws_id = ws.json()["id"].as_str().unwrap().to_owned();

    let inv = app
        .post(format!("/workspaces/{ws_id}/invitations"))
        .acting_as(&owner)
        .json(json!({ "email": uploader.email, "role": "uploader" }))
        .await;
    inv.assert_created();
    let tok = inv.json()["token"].as_str().unwrap().to_owned();
    app.post(format!("/workspaces/invitations/{tok}/accept"))
        .acting_as(&uploader)
        .await
        .assert_ok();

    let file_id = create_verified_file(uploader_id, "cipher.dat", 3).await?;

    // Uploader without verified device cannot attach to encrypted workspace -> 403.
    app.post(format!("/workspaces/{ws_id}/files"))
        .acting_as(&uploader)
        .json(json!({ "file_id": file_id }))
        .await
        .assert_status(403);

    // Once uploader verifies a device, attachment succeeds.
    register_and_verify_device(&app, &uploader, 89).await?;
    app.post(format!("/workspaces/{ws_id}/files"))
        .acting_as(&uploader)
        .json(json!({ "file_id": file_id }))
        .await
        .assert_created();

    Ok(())
}

#[laravel::test]
async fn workspaces_page_requires_auth_and_renders_inertia(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.get("/sharing/workspaces").await.assert_status(401);
    app.get("/sharing/workspaces")
        .header("accept", "text/html")
        .await
        .assert_redirect_to("/login");

    app.get("/sharing/workspaces")
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_inertia()
        .component("Workspaces/Index");

    Ok(())
}

fn broadcasting_app() -> laravel::Application {
    app::testing::configure()
        .with_envs([
            ("BROADCAST_CONNECTION", "reverb"),
            ("REVERB_APP_ID", "roxi-test-app"),
            ("REVERB_APP_KEY", "roxi-test-key"),
            ("REVERB_APP_SECRET", "roxi-test-secret"),
        ])
        .create()
}

#[laravel::test(app = broadcasting_app)]
async fn broadcast_channels_authorize_users_transfers_and_workspace_presence(app: Application) -> laravel::Result<()> {
    use app::models::UploadTransfer;

    let _broadcasts = laravel::broadcast::fake();

    let owner = User::factory().create().await?;
    let member = User::factory().create().await?;
    let stranger = User::factory().create().await?;

    let transfer = UploadTransfer::factory()
        .for_(UploadTransfer::user, &owner)
        .create()
        .await?;

    let ws_res = app
        .post("/workspaces")
        .acting_as(&owner)
        .json(json!({ "name": "Realtime Team", "description": "Presence test" }))
        .await;
    ws_res.assert_created();
    let ws_id: i64 = ws_res.json()["id"].as_str().unwrap().parse().unwrap();

    let invite = app
        .post(format!("/workspaces/{ws_id}/invitations"))
        .acting_as(&owner)
        .json(json!({ "email": member.email, "role": "viewer" }))
        .await;
    invite.assert_created();
    let invite_token = invite.json()["token"].as_str().unwrap().to_owned();
    app.post(format!("/workspaces/invitations/{invite_token}/accept"))
        .acting_as(&member)
        .await
        .assert_ok();

    let socket_id = "12345.67890";

    // Retired starter channel is denied.
    app.post("/broadcasting/auth")
        .acting_as(&owner)
        .json(json!({ "socket_id": socket_id, "channel_name": "private-example-channel" }))
        .await
        .assert_status(403);

    // Guest cannot subscribe to any private or presence channel.
    app.post("/broadcasting/auth")
        .json(json!({ "socket_id": socket_id, "channel_name": format!("private-users.{}", owner.id) }))
        .await
        .assert_status(403);

    // Private user channel: owner allowed, stranger denied.
    let user_auth = app
        .post("/broadcasting/auth")
        .acting_as(&owner)
        .json(json!({ "socket_id": socket_id, "channel_name": format!("private-users.{}", owner.id) }))
        .await;
    user_auth.assert_ok();
    assert!(user_auth.json()["auth"].as_str().unwrap().starts_with("roxi-test-key:"));

    app.post("/broadcasting/auth")
        .acting_as(&stranger)
        .json(json!({ "socket_id": socket_id, "channel_name": format!("private-users.{}", owner.id) }))
        .await
        .assert_status(403);

    // Private transfer channel: owner allowed, stranger and nonexistent transfer denied.
    let transfer_auth = app
        .post("/broadcasting/auth")
        .acting_as(&owner)
        .json(json!({ "socket_id": socket_id, "channel_name": format!("private-transfers.{}", transfer.id) }))
        .await;
    transfer_auth.assert_ok();
    assert!(
        transfer_auth.json()["auth"]
            .as_str()
            .unwrap()
            .starts_with("roxi-test-key:")
    );

    app.post("/broadcasting/auth")
        .acting_as(&stranger)
        .json(json!({ "socket_id": socket_id, "channel_name": format!("private-transfers.{}", transfer.id) }))
        .await
        .assert_status(403);

    app.post("/broadcasting/auth")
        .acting_as(&owner)
        .json(json!({ "socket_id": socket_id, "channel_name": "private-transfers.999999999" }))
        .await
        .assert_status(403);

    // Presence workspace channel: owner & member allowed with signed channel_data; stranger denied.
    let member_presence = app
        .post("/broadcasting/auth")
        .acting_as(&member)
        .json(json!({ "socket_id": socket_id, "channel_name": format!("presence-workspaces.{ws_id}") }))
        .await;
    member_presence.assert_ok();
    let channel_data: serde_json::Value =
        serde_json::from_str(member_presence.json()["channel_data"].as_str().unwrap())?;
    assert_eq!(channel_data["user_id"].as_str(), Some(member.id.to_string().as_str()));
    assert_eq!(channel_data["user_info"]["name"].as_str(), Some(member.name.as_str()));

    app.post("/broadcasting/auth")
        .acting_as(&stranger)
        .json(json!({ "socket_id": socket_id, "channel_name": format!("presence-workspaces.{ws_id}") }))
        .await
        .assert_status(403);

    Ok(())
}
