use app::models::{
    AccountAdministrator, AccountGoogleIdentity, AccountPasskey, AccountPasskeyChallenge, AccountPasskeyPolicy,
    AccountSecurityAuditLog, AccountTelegramBotVerification, AccountTelegramIdentity, AccountTelegramLoginCode,
    AccountTotpFactor, AiUserPreference, ApiPersonalToken, ApiPersonalTokenPolicy, Directory, DirectoryPolicy,
    DiscoveryTag, DiscoveryTagAlias, DiscoveryTagPolicy, DownloadCache, DownloadCacheState, File, FileAiSuggestion,
    FilePolicy, ManagedTelegramAccount, ManagedTelegramAccountState, ManagedTelegramChannelChallenge,
    ManagedTelegramDestinationKind, ManagedTelegramDrive, ManagedTelegramInboxReceipt, ManagedTelegramPairing,
    ManagedTelegramPairingState, ManagedTelegramUpdateCursor, ManagedTelegramUpload, MediaChat, MediaChatPolicy,
    MediaListeningEvent, MediaPlaylist, MediaPlaylistFolder, MediaPlaylistFolderPolicy, MediaPlaylistMember,
    MediaPlaylistPolicy, MediaPlaylistSnapshot, MediaPlaylistTrack, MediaTrack, MediaTrackPolicy, MeshClipboardItem,
    MeshDevice, MeshDevicePolicy, MeshIndexedEntry, MeshMobileBackupPolicy, MeshPairingToken, MeshPlatform,
    MeshQosPolicy, MeshSharedRoot, MeshSharedRootPolicy, MeshSignal, MeshTransfer, PlaylistMemberRole,
    ProtectionDevice, ProtectionDevicePolicy, ProtectionDeviceStatus, ProtectionTrustedRecipient,
    ProtectionTrustedRecipientPolicy, ProxyProbeMode, ProxyProbeOutcome, ProxyProbeResult, ProxyProbeRunState,
    ProxyProbeSource, S3ObjectReplica, S3StorageConnection, S3StorageConnectionPolicy, SavedFileSearch,
    SavedFileSearchPolicy, SharingEncryptedGrant, SharingEncryptedGrantPolicy, SharingFileRequest,
    SharingFileRequestPolicy, SharingFileRequestSubmission, SharingLink, SharingLinkPolicy, SharingSaveRequest,
    SharingWorkspace, SharingWorkspaceActivity, SharingWorkspaceComment, SharingWorkspaceInvitation,
    SharingWorkspaceItem, SharingWorkspaceMember, SharingWorkspacePolicy, StorageAuditIncident,
    StorageAuditIncidentState, StorageAuditRun, StorageObject, StorageObjectDeletionRequest, StorageObjectPolicy,
    StoragePool, StoragePoolMember, StoragePoolPolicy, StorageProviderKind, StorageProviderPreference,
    StorageProviderTransfer, StorageProviderTransferOperation, StorageProviderTransferStatus, StorageQuotaLimit,
    TelegramChatDocument, TelegramConnectionEvent, TelegramConnectionGrant, TelegramConnectionInvite,
    TelegramDestinationKind, TelegramDrive, TelegramDrivePolicy, TelegramGrantKind, TelegramProxy, TelegramProxyPolicy,
    TelegramProxyProbe, TelegramProxyProbeRun, TelegramSession, TelegramSessionKind, TelegramSessionPolicy,
    TelegramSessionProxyFallback, TelegramSessionState, TelegramUploadBinding, UploadTransfer, UploadTransferPolicy,
    User, UserLimitOverride, UserPlan, UserPolicy, WebhookDelivery, WebhookSubscription, WebhookSubscriptionPolicy,
    WorkspaceRole,
};
use laravel::db;
use laravel::model::{create, joined, update};
use laravel::prelude::*;
use serde_json::json;

fn hex64(ch: char) -> String {
    std::iter::repeat_n(ch, 64).collect()
}

async fn insert_verified_object(user: &User, name: &str, key_suffix: &str) -> laravel::Result<StorageObject> {
    let owner = i64::try_from(user.id)?;
    let pub_key = format!("pub-models-{key_suffix}");
    let file_id = format!("tg:models-{key_suffix}");
    let transfer_id = db::query!(
        "INSERT INTO upload_transfers
         (user_id, total_bytes, ingress_bytes, confirmed_bytes, part_size, part_count, window_width, state,
          publication_key, destination_key, source_digest, verified_digest, verified_bytes, destination_verified_at, file_identifier)
         VALUES ({owner}, 16, 16, 16, 16, 1, 1, 'completed',
          {pub_key}, 'saved_messages', decode(repeat('aa', 32), 'hex'), decode(repeat('aa', 32), 'hex'), 16, clock_timestamp(), {file_id})
         RETURNING id"
    )
    .scalar::<i64>()
    .await?
    .expect("completed upload_transfers row must return id");

    db::query!(
        "INSERT INTO storage_objects (id, user_id, original_name, size_bytes, sha256, verified_at)
         SELECT id, user_id, {name}, total_bytes, verified_digest, destination_verified_at
         FROM upload_transfers WHERE id = {transfer_id}"
    )
    .insert()
    .await?;

    StorageObject::find_or_fail(transfer_id).await
}

#[laravel::test]
async fn identity_models_relationships_policies_and_secret_redaction(_app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;
    let other = User::factory().create().await?;

    let default_plan = UserPlan::query()
        .filter(UserPlan::default_plan())
        .first_or_fail()
        .await?;
    let pro_plan = create!(UserPlan {
        slug: "models-pro-tier",
        name: "Models Pro",
        max_telegram_connections: 12,
        max_drives_per_connection: 24,
        max_channel_drives: 12,
        max_bot_connections: 6,
        max_concurrent_uploads: 8,
    })
    .await?;
    assert_ne!(default_plan.id, pro_plan.id);

    update!(user { plan: &pro_plan }).await?;

    create!(UserLimitOverride {
        user: &user,
        max_concurrent_uploads: 16,
        updated_by: &other,
    })
    .await?;
    create!(AccountAdministrator { user: &user }).await?;
    create!(AccountGoogleIdentity {
        subject: "google-sub-models-1",
        user: &user,
    })
    .await?;
    create!(AccountTelegramIdentity {
        user: &user,
        telegram_user_id: 99887766,
        first_name: "Test",
    })
    .await?;
    create!(AccountTelegramLoginCode {
        user: &user,
        purpose: "login",
        code_hash: hex64('1'),
        expires_at: laravel::now().plus(10.minutes()),
    })
    .await?;
    create!(AccountTelegramBotVerification {
        user: &user,
        token_hash: hex64('2'),
        code_hash: hex64('3'),
        expires_at: laravel::now().plus(10.minutes()),
    })
    .await?;
    let totp = create!(AccountTotpFactor {
        user: &user,
        secret_base32: "JBSWY3DPEHPK3PXP",
    })
    .await?;
    let passkey = create!(AccountPasskey {
        user: &user,
        label: "Laptop Key",
        credential_id: "cred-models-1",
        public_key_spki_b64: "c3BraS1wbGFjZWhvbGRlcg==",
    })
    .await?;
    let challenge = create!(AccountPasskeyChallenge {
        user: &user,
        purpose: "register",
        challenge_b64: "Y2hhbGxlbmdl",
        expires_at: laravel::now().plus(5.minutes()),
    })
    .await?;
    let audit = create!(AccountSecurityAuditLog {
        actor: &user,
        target: &other,
        event_type: "models.test",
        summary: "Tested relationships",
    })
    .await?;
    let token = create!(ApiPersonalToken {
        user: &user,
        name: "CLI Token",
        token_prefix: "rxk_test",
        token_hash: hex64('4'),
        scopes: json!(["files:read"]),
    })
    .await?;
    let sub = create!(WebhookSubscription {
        user: &user,
        name: "Hook",
        target_url: "https://example.com/hook",
        events: json!(["file.created"]),
        signing_secret: "whsec_super_secret",
    })
    .await?;
    let delivery = create!(WebhookDelivery {
        subscription: &sub,
        user: &user,
        event_type: "file.created",
        payload: json!({ "ok": true }),
        signature: hex64('5'),
        timestamp_unix: 1_760_000_000,
    })
    .await?;

    let hydrated = User::query()
        .filter(User::active() & User::verified())
        .with((
            User::plan,
            User::limit_override,
            User::administrator,
            User::google_identity,
            User::telegram_identity,
        ))
        .with((
            User::totp_factor,
            User::passkeys,
            User::api_tokens,
            User::webhook_subscriptions.with(WebhookSubscription::deliveries),
        ))
        .find_or_fail(user.id)
        .await?;

    assert_eq!(hydrated.plan_id, Some(pro_plan.id));
    assert_eq!(hydrated.plan.as_ref().expect("plan loaded").slug, "models-pro-tier");
    assert_eq!(
        hydrated
            .limit_override
            .as_ref()
            .expect("override loaded")
            .max_concurrent_uploads,
        Some(16)
    );
    assert!(hydrated.administrator.is_some());
    assert!(hydrated.google_identity.is_some());
    assert!(hydrated.telegram_identity.is_some());
    assert!(hydrated.totp_factor.is_some());
    assert_eq!(hydrated.passkeys.len(), 1);
    assert_eq!(hydrated.api_tokens.len(), 1);
    assert_eq!(hydrated.webhook_subscriptions.len(), 1);
    assert_eq!(hydrated.webhook_subscriptions[0].deliveries.len(), 1);
    assert_eq!(hydrated.webhook_subscriptions[0].deliveries[0].id, delivery.id);

    assert!(UserPolicy::administer(&user, &other).await?);
    assert!(!UserPolicy::administer(&other, &user).await?);
    assert!(user.can(AccountPasskeyPolicy::view, &passkey).await?);
    assert!(!other.can(AccountPasskeyPolicy::delete, &passkey).await?);
    assert!(user.can(ApiPersonalTokenPolicy::view, &token).await?);
    assert!(!other.can(ApiPersonalTokenPolicy::delete, &token).await?);
    assert!(user.can(WebhookSubscriptionPolicy::update, &sub).await?);
    assert!(!other.can(WebhookSubscriptionPolicy::delete, &sub).await?);
    assert_eq!(challenge.user_id, Some(user.id));
    assert_eq!(audit.actor_user_id, Some(user.id));

    let user_json = serde_json::to_value(&user)?;
    assert!(user_json.get("password").is_none());
    assert!(user_json.get("remember_token").is_none());
    assert!(serde_json::to_value(&totp)?.get("secret_base32").is_none());
    assert!(serde_json::to_value(&totp)?.get("recovery_hashes").is_none());
    assert!(serde_json::to_value(&passkey)?.get("public_key_spki_b64").is_none());
    assert!(serde_json::to_value(&token)?.get("token_hash").is_none());
    assert!(serde_json::to_value(&sub)?.get("signing_secret").is_none());
    assert!(serde_json::to_value(&delivery)?.get("signature").is_none());

    Ok(())
}

#[laravel::test]
async fn catalog_and_storage_object_models_and_self_referential_tree(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let other = User::factory().create().await?;

    let root = create!(Directory {
        user: &user,
        name: "Root",
    })
    .await?;
    let child = create!(Directory {
        user: &user,
        parent: &root,
        name: "Nested",
    })
    .await?;
    let object = insert_verified_object(&user, "report.pdf", "cat-1").await?;
    let file = create!(File {
        user: &user,
        directory: &child,
        storage_object: &object,
        name: "report.pdf",
        favorite: true,
        custom_metadata: json!({ "team": "core" }),
    })
    .await?;

    let loaded_root = Directory::query()
        .filter(Directory::roots())
        .with(Directory::children.with(Directory::files.with(File::storage_object)))
        .find_or_fail(root.id)
        .await?;
    assert_eq!(loaded_root.children.len(), 1);
    assert_eq!(loaded_root.children[0].id, child.id);
    assert_eq!(loaded_root.children[0].files.len(), 1);
    assert_eq!(loaded_root.children[0].files[0].id, file.id);
    assert_eq!(loaded_root.children[0].files[0].storage_object.id, object.id);

    let loaded_file = File::query()
        .filter(File::favorites())
        .with((File::user, File::directory, File::storage_object))
        .find_or_fail(file.id)
        .await?;
    assert_eq!(loaded_file.user.id, user.id);
    assert_eq!(loaded_file.directory.as_ref().expect("dir loaded").name, "Nested");
    assert_eq!(loaded_file.current_version, 1);
    assert!(serde_json::to_value(&object)?.get("sha256").is_none());

    assert!(user.can(DirectoryPolicy::update, &root).await?);
    assert!(!other.can(DirectoryPolicy::delete, &root).await?);
    assert!(user.can(FilePolicy::view, &file).await?);
    assert!(!other.can(FilePolicy::update, &file).await?);
    assert!(user.can(StorageObjectPolicy::view, &object).await?);
    assert!(!other.can(StorageObjectPolicy::delete, &object).await?);

    Ok(())
}

#[laravel::test]
async fn discovery_and_protection_models_and_enums(_app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let recipient = User::factory().create().await?;
    let object = insert_verified_object(&user, "notes.txt", "disc-1").await?;
    let file = create!(File {
        user: &user,
        storage_object: &object,
        name: "notes.txt",
    })
    .await?;

    let parent_tag = create!(DiscoveryTag {
        user: &user,
        name: "Work",
        normalized_name: "work",
        color: Some("blue"),
    })
    .await?;
    let child_tag = create!(DiscoveryTag {
        user: &user,
        parent: &parent_tag,
        name: "Rust",
        normalized_name: "rust",
    })
    .await?;
    create!(DiscoveryTagAlias {
        user: &user,
        tag: &child_tag,
        alias: "rs",
        normalized_alias: "rs",
    })
    .await?;
    let saved = create!(SavedFileSearch {
        user: &user,
        name: "PDFs",
        kind: "search",
        definition: json!({ "op": "all", "rules": [] }),
    })
    .await?;
    create!(AiUserPreference {
        user: &user,
        enabled: true,
    })
    .await?;
    create!(FileAiSuggestion {
        user: &user,
        file: &file,
        kind: "tag",
        suggestion_value: "rust",
        confidence: 0.92,
    })
    .await?;

    let loaded_tag = DiscoveryTag::query()
        .with((DiscoveryTag::user, DiscoveryTag::children.with(DiscoveryTag::aliases)))
        .find_or_fail(parent_tag.id)
        .await?;
    assert_eq!(loaded_tag.children.len(), 1);
    assert_eq!(loaded_tag.children[0].aliases.len(), 1);
    assert_eq!(loaded_tag.children[0].aliases[0].alias, "rs");

    let loaded_user = User::query()
        .with((User::tags, User::saved_searches, User::ai_preferences))
        .find_or_fail(user.id)
        .await?;
    assert_eq!(loaded_user.tags.len(), 2);
    assert_eq!(loaded_user.saved_searches.len(), 1);
    assert!(loaded_user.ai_preferences.as_ref().expect("ai prefs loaded").enabled);

    assert!(user.can(DiscoveryTagPolicy::update, &parent_tag).await?);
    assert!(!recipient.can(DiscoveryTagPolicy::view, &parent_tag).await?);
    assert!(user.can(SavedFileSearchPolicy::delete, &saved).await?);

    let spki = "A".repeat(320);
    let device_v1 = create!(ProtectionDevice {
        user: &recipient,
        name: "Phone v1",
        fingerprint: hex64('a'),
        public_key_spki: spki.clone(),
        status: ProtectionDeviceStatus::Rotated,
    })
    .await?;
    let device_v2 = create!(ProtectionDevice {
        user: &recipient,
        name: "Phone v2",
        fingerprint: hex64('b'),
        public_key_spki: spki,
        status: ProtectionDeviceStatus::Active,
        rotated_from_device: &device_v1,
    })
    .await?;
    let trust = create!(ProtectionTrustedRecipient {
        user: &user,
        recipient_user: &recipient,
        recipient_device: &device_v2,
        verified_fingerprint: hex64('b'),
        label: Some("Recipient phone"),
    })
    .await?;

    let loaded_device = ProtectionDevice::query()
        .filter(ProtectionDevice::active())
        .with((ProtectionDevice::rotated_from_device, ProtectionDevice::trusted_by))
        .find_or_fail(device_v2.id)
        .await?;
    assert_eq!(
        loaded_device.rotated_from_device.as_ref().expect("rotated parent").id,
        device_v1.id
    );
    assert_eq!(loaded_device.trusted_by.len(), 1);
    assert!(serde_json::to_value(&loaded_device)?.get("public_key_spki").is_none());

    assert!(recipient.can(ProtectionDevicePolicy::view, &device_v2).await?);
    assert!(!user.can(ProtectionDevicePolicy::delete, &device_v2).await?);
    assert!(user.can(ProtectionTrustedRecipientPolicy::view, &trust).await?);
    assert!(!recipient.can(ProtectionTrustedRecipientPolicy::delete, &trust).await?);

    Ok(())
}

#[laravel::test]
async fn sharing_and_workspace_models_join_rows_and_policies(_app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let member = User::factory().create().await?;
    let outsider = User::factory().create().await?;

    let object = insert_verified_object(&owner, "deck.pdf", "share-1").await?;
    let file = create!(File {
        user: &owner,
        storage_object: &object,
        name: "deck.pdf",
    })
    .await?;
    let link = create!(SharingLink {
        owner: &owner,
        target_kind: "file",
        target_id: file.id,
        audience: "recipient",
        recipient: &member,
        token_hash: hex64('c'),
    })
    .await?;
    create!(SharingSaveRequest {
        share_link: &link,
        source_owner: &owner,
        source_file_id: file.id,
        recipient_user: &member,
        copied_name: "deck-copy.pdf",
        size_bytes: 16,
        expected_sha256: hex64('a'),
    })
    .await?;

    let request = create!(SharingFileRequest {
        owner: &owner,
        name: "Inbox Drop",
        token_hash: hex64('d'),
    })
    .await?;
    create!(SharingFileRequestSubmission {
        request: &request,
        receipt_hash: hex64('e'),
        filename: "clip.mp4",
        size_bytes: 1024,
        sha256: hex64('f'),
        submitted_by: &member,
    })
    .await?;

    let device = create!(ProtectionDevice {
        user: &member,
        name: "Member Key",
        fingerprint: hex64('9'),
        public_key_spki: "B".repeat(320),
        status: ProtectionDeviceStatus::Active,
    })
    .await?;
    let grant = create!(SharingEncryptedGrant {
        owner: &owner,
        file: &file,
        recipient_user: &member,
        recipient_device: &device,
        recipient_fingerprint: hex64('9'),
        header_b64: "H".repeat(88),
        wrapped_key_envelope: json!({ "alg": "RSA-OAEP-256" }),
        replay_nonce: hex64('8'),
    })
    .await?;

    let workspace = create!(SharingWorkspace {
        owner: &owner,
        name: "Core Team",
        description: "Shared docs",
    })
    .await?;
    workspace
        .members()
        .attach((
            &member,
            joined!(SharingWorkspaceMember {
                role: WorkspaceRole::Manager,
            }),
        ))
        .await?;
    workspace
        .files()
        .attach((
            &file,
            joined!(SharingWorkspaceItem {
                added_by_user_id: owner.id,
                display_name: "Deck v1",
            }),
        ))
        .await?;
    create!(SharingWorkspaceInvitation {
        workspace: &workspace,
        invited_by: &owner,
        email: "new@example.com",
        role: WorkspaceRole::Editor,
        token_hash: hex64('7'),
        expires_at: laravel::now().plus(7.days()),
    })
    .await?;
    create!(SharingWorkspaceComment {
        workspace: &workspace,
        file: &file,
        author: &member,
        body: "Looks good",
    })
    .await?;
    create!(SharingWorkspaceActivity {
        workspace: &workspace,
        actor: &owner,
        action: "file.added",
        summary: "Added Deck v1",
    })
    .await?;

    let loaded_ws = SharingWorkspace::query()
        .with((
            SharingWorkspace::owner,
            SharingWorkspace::members,
            SharingWorkspace::files,
            SharingWorkspace::invitations,
            SharingWorkspace::comments,
            SharingWorkspace::activities,
        ))
        .with_count((SharingWorkspace::members, SharingWorkspace::files))
        .find_or_fail(workspace.id)
        .await?;
    assert_eq!(loaded_ws.members.count(), 1);
    assert_eq!(loaded_ws.members[0].id, member.id);
    assert_eq!(loaded_ws.members[0].join.role, WorkspaceRole::Manager);
    assert_eq!(loaded_ws.files.count(), 1);
    assert_eq!(loaded_ws.files[0].join.display_name, "Deck v1");
    assert_eq!(loaded_ws.invitations.len(), 1);
    assert_eq!(loaded_ws.comments.len(), 1);
    assert_eq!(loaded_ws.activities.len(), 1);

    let loaded_link = SharingLink::query()
        .filter(SharingLink::active())
        .with(SharingLink::save_requests)
        .find_or_fail(link.id)
        .await?;
    assert_eq!(loaded_link.save_requests.len(), 1);
    assert!(serde_json::to_value(&loaded_link)?.get("token_hash").is_none());

    let loaded_req = SharingFileRequest::query()
        .filter(SharingFileRequest::active())
        .with(SharingFileRequest::submissions)
        .find_or_fail(request.id)
        .await?;
    assert_eq!(loaded_req.submissions.len(), 1);

    assert!(owner.can(SharingLinkPolicy::update, &link).await?);
    assert!(member.can(SharingLinkPolicy::view, &link).await?);
    assert!(!outsider.can(SharingLinkPolicy::view, &link).await?);
    assert!(owner.can(SharingFileRequestPolicy::delete, &request).await?);
    assert!(member.can(SharingEncryptedGrantPolicy::consume, &grant).await?);
    assert!(!outsider.can(SharingEncryptedGrantPolicy::view, &grant).await?);
    assert!(member.can(SharingWorkspacePolicy::view, &workspace).await?);
    assert!(member.can(SharingWorkspacePolicy::update, &workspace).await?);
    assert!(!member.can(SharingWorkspacePolicy::delete, &workspace).await?);
    assert!(!outsider.can(SharingWorkspacePolicy::view, &workspace).await?);

    Ok(())
}

#[laravel::test]
async fn media_and_playlist_models_join_rows_and_social_pivots(_app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let editor = User::factory().create().await?;
    let fan = User::factory().create().await?;
    let object = insert_verified_object(&owner, "track.mp3", "media-1").await?;
    let file = create!(File {
        user: &owner,
        storage_object: &object,
        name: "track.mp3",
    })
    .await?;

    let chat = create!(MediaChat {
        user: &owner,
        peer_kind: "channel",
        external_chat_id: "-100123456",
        title: "Synthwave Archive",
    })
    .await?;
    let track = create!(MediaTrack {
        user: &owner,
        source_kind: "chat",
        chat: &chat,
        external_message_id: 42,
        track_identity: "id-track-1",
        title: "Night Drive",
        favorite: true,
    })
    .await?;
    create!(MediaTrack {
        user: &owner,
        source_kind: "storage",
        file: &file,
        track_identity: "id-track-storage-1",
        title: "Storage Track",
    })
    .await?;
    create!(MediaListeningEvent {
        owner: &owner,
        listener: &fan,
        track: &track,
        shared_playback: true,
        listened_seconds: 180,
        completed: true,
    })
    .await?;

    let root_folder = create!(MediaPlaylistFolder {
        user: &owner,
        name: "Moods",
    })
    .await?;
    let sub_folder = create!(MediaPlaylistFolder {
        user: &owner,
        parent: &root_folder,
        name: "Late Night",
    })
    .await?;
    let playlist = create!(MediaPlaylist {
        owner: &owner,
        folder: &sub_folder,
        name: "After Hours",
        visibility: "public",
        collaborative: true,
    })
    .await?;
    playlist
        .members()
        .attach((
            &editor,
            joined!(MediaPlaylistMember {
                role: PlaylistMemberRole::Editor,
            }),
        ))
        .await?;
    playlist
        .tracks()
        .attach((
            &track,
            joined!(MediaPlaylistTrack {
                position: 0,
                added_by_user_id: owner.id,
                copy_authorized: true,
            }),
        ))
        .await?;
    playlist.followers().attach(&fan).await?;
    playlist.likers().attach(&fan).await?;
    create!(MediaPlaylistSnapshot {
        playlist: &playlist,
        created_by: &owner,
        label: "v1",
        track_ids: json!([track.id]),
    })
    .await?;

    let loaded_chat = MediaChat::query()
        .with(MediaChat::tracks.with(MediaTrack::listening_events))
        .find_or_fail(chat.id)
        .await?;
    assert_eq!(loaded_chat.tracks.len(), 1);
    assert_eq!(loaded_chat.tracks[0].listening_events.len(), 1);

    let loaded_folder = MediaPlaylistFolder::query()
        .with(MediaPlaylistFolder::children.with(MediaPlaylistFolder::playlists))
        .find_or_fail(root_folder.id)
        .await?;
    assert_eq!(loaded_folder.children.len(), 1);
    assert_eq!(loaded_folder.children[0].playlists.len(), 1);

    let loaded_pl = MediaPlaylist::query()
        .with((
            MediaPlaylist::owner,
            MediaPlaylist::folder,
            MediaPlaylist::members,
            MediaPlaylist::tracks,
            MediaPlaylist::followers,
            MediaPlaylist::likers,
            MediaPlaylist::snapshots,
        ))
        .with_count((MediaPlaylist::followers, MediaPlaylist::likers))
        .find_or_fail(playlist.id)
        .await?;
    assert_eq!(loaded_pl.members.len(), 1);
    assert_eq!(loaded_pl.members[0].join.role, PlaylistMemberRole::Editor);
    assert_eq!(loaded_pl.tracks.len(), 1);
    assert!(loaded_pl.tracks[0].join.copy_authorized);
    assert_eq!(loaded_pl.followers.count(), 1);
    assert_eq!(loaded_pl.likers.count(), 1);
    assert_eq!(loaded_pl.snapshots.len(), 1);

    assert_eq!(MediaTrack::query().filter(MediaTrack::favorites()).count().await?, 1);
    assert!(owner.can(MediaChatPolicy::update, &chat).await?);
    assert!(owner.can(MediaTrackPolicy::delete, &track).await?);
    assert!(owner.can(MediaPlaylistFolderPolicy::view, &root_folder).await?);
    assert!(fan.can(MediaPlaylistPolicy::view, &playlist).await?);
    assert!(editor.can(MediaPlaylistPolicy::update, &playlist).await?);
    assert!(!fan.can(MediaPlaylistPolicy::update, &playlist).await?);
    assert!(!editor.can(MediaPlaylistPolicy::delete, &playlist).await?);

    Ok(())
}

#[laravel::test]
async fn networking_telegram_and_transfers_models_and_secret_redaction(_app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let grantee = User::factory().create().await?;

    let proxy = create!(TelegramProxy {
        user: &owner,
        name: "EU Socks",
        encrypted_route: "enc-socks-payload",
    })
    .await?;
    let fallback_proxy = create!(TelegramProxy {
        user: &owner,
        name: "US Fallback Socks",
        encrypted_route: "enc-socks-fallback",
    })
    .await?;
    let probe_run = create!(TelegramProxyProbeRun {
        proxy: &proxy,
        user: &owner,
        revision: 1,
        source: ProxyProbeSource::Manual,
        mode: ProxyProbeMode::Basic,
        state: ProxyProbeRunState::Completed,
        result: ProxyProbeResult::Reachable,
        started_at: laravel::now(),
        deadline_at: laravel::now().plus(30.seconds()),
        finished_at: laravel::now(),
        duration_ms: 42,
    })
    .await?;
    create!(TelegramProxyProbe {
        proxy: &proxy,
        user: &owner,
        revision: 1,
        probe_token: probe_run.token,
        started_at: laravel::now(),
        duration_ms: 42,
        layer: "tcp",
        outcome: ProxyProbeOutcome::Ok,
    })
    .await?;

    let loaded_proxy = TelegramProxy::query()
        .with((TelegramProxy::user, TelegramProxy::probe_runs, TelegramProxy::probes))
        .find_or_fail(proxy.id)
        .await?;
    assert_eq!(loaded_proxy.probe_runs.len(), 1);
    assert_eq!(loaded_proxy.probes.len(), 1);
    assert!(serde_json::to_value(&loaded_proxy)?.get("encrypted_route").is_none());
    assert!(owner.can(TelegramProxyPolicy::update, &loaded_proxy).await?);
    assert!(!grantee.can(TelegramProxyPolicy::view, &loaded_proxy).await?);

    let session = create!(TelegramSession {
        user: &owner,
        proxy: &proxy,
        kind: TelegramSessionKind::Personal,
        state: TelegramSessionState::Authorized,
        telegram_account_id: 424242,
        encrypted_snapshot: "enc-session-snap",
        owner_token: laravel::str::Uuid::from_bytes([1u8; 16]),
        fence: 1,
        acquired_at: laravel::now(),
        owner_guard_identity: hex64('1'),
        last_heartbeat_at: laravel::now(),
        verified_home_dc: 4,
        verified_phone_tag: "a".repeat(43),
        label: "Primary TG",
        account_display_name: "Test User",
        account_username: "testuser",
        masked_phone: "+98***1234",
        first_connected_at: laravel::now(),
        last_authorized_at: laravel::now(),
    })
    .await?;
    let drive = create!(TelegramDrive {
        session: &session,
        user: &owner,
        label: "Saved",
        destination_kind: TelegramDestinationKind::SavedMessages,
        is_default: true,
    })
    .await?;
    session
        .fallback_proxies()
        .attach((
            &fallback_proxy,
            joined!(TelegramSessionProxyFallback {
                user_id: owner.id,
                position: 1,
            }),
        ))
        .await?;
    create!(TelegramConnectionEvent {
        session: &session,
        user: &owner,
        event_kind: "authorized",
        summary: "Signed in",
    })
    .await?;
    create!(TelegramConnectionGrant {
        session: &session,
        owner: &owner,
        grantee: &grantee,
        grant_kind: TelegramGrantKind::Shared,
    })
    .await?;
    let invite = create!(TelegramConnectionInvite {
        session: &session,
        owner: &owner,
        invited_email: "invitee@example.com",
        token_hash: hex64('4'),
        expires_at: laravel::now().plus(7.days()),
    })
    .await?;
    let chat_doc = create!(TelegramChatDocument {
        user: &owner,
        session: &session,
        peer_kind: "channel",
        external_chat_id: "-100999",
        message_id: 101,
        document_id: 202,
        access_hash: 303,
        file_reference: vec![1, 2, 3],
        filename: "song.mp3",
    })
    .await?;

    let managed = create!(ManagedTelegramAccount {
        session: &session,
        owner: &owner,
        telegram_account_id: 424242,
        state: ManagedTelegramAccountState::Pairing,
    })
    .await?;
    create!(ManagedTelegramUpdateCursor {
        managed_account: &managed,
        service_session_id: session.id,
        pts: 10,
        date: 1_760_000_000,
    })
    .await?;
    let pairing = create!(ManagedTelegramPairing {
        managed_account: &managed,
        service_session_id: session.id,
        user: &grantee,
        code_digest: hex64('5'),
        state: ManagedTelegramPairingState::Paired,
        peer_id: 777,
        expires_at: laravel::now().plus(1.hours()),
        confirmed_at: laravel::now(),
    })
    .await?;
    let managed_drive = create!(ManagedTelegramDrive {
        managed_account: &managed,
        service_session_id: session.id,
        user: &grantee,
        peer_id: 777,
        pairing: &pairing,
        label: "Quick Drive",
        quota_bytes: 1_048_576,
        max_file_bytes: 1_048_576,
        effective_target_id: 777,
    })
    .await?;
    let challenge = create!(ManagedTelegramChannelChallenge {
        pairing: &pairing,
        managed_account: &managed,
        service_session_id: session.id,
        user: &grantee,
        peer_id: 777,
        label: "Private Ch",
        code_digest: hex64('6'),
        expires_at: laravel::now().plus(1.hours()),
    })
    .await?;
    create!(ManagedTelegramInboxReceipt {
        managed_account: &managed,
        service_session_id: session.id,
        drive: &managed_drive,
        drive_generation: 1,
        user: &grantee,
        peer_kind: ManagedTelegramDestinationKind::DirectUser,
        peer_id: 777,
        message_id: 1,
        filename: "inbox.bin",
        size_bytes: 16,
    })
    .await?;

    let object = insert_verified_object(&owner, "video.mp4", "tg-tx-1").await?;
    let transfer = UploadTransfer::find_or_fail(object.id).await?;
    let binding = create!(TelegramUploadBinding {
        transfer: &transfer,
        user: &owner,
        session: &session,
        account_id: 424242,
        dc_id: 4,
        destination: "saved_messages",
        drive_id: drive.id,
    })
    .await?;
    let managed_object = insert_verified_object(&grantee, "managed.mp4", "tg-tx-2").await?;
    let managed_transfer = UploadTransfer::find_or_fail(managed_object.id).await?;
    let managed_upload = create!(ManagedTelegramUpload {
        transfer: &managed_transfer,
        user: &grantee,
        drive: &managed_drive,
        generation: 1,
        managed_account: &managed,
        session: &session,
        telegram_account_id: 424242,
        peer_id: 777,
        dc_id: 4,
        effective_target_id: 777,
    })
    .await?;
    create!(DownloadCache {
        storage_object: &object,
        user: &owner,
        total_bytes: 16,
    })
    .await?;

    let loaded_session = TelegramSession::query()
        .with(TelegramSession::fallback_proxies)
        .with((
            TelegramSession::user,
            TelegramSession::proxy,
            TelegramSession::drives,
            TelegramSession::events,
            TelegramSession::grants,
            TelegramSession::invites,
            TelegramSession::chat_documents,
            TelegramSession::upload_bindings,
        ))
        .with(TelegramSession::managed_account.with((
            ManagedTelegramAccount::pairings,
            ManagedTelegramAccount::drives.with((ManagedTelegramDrive::inbox_receipts, ManagedTelegramDrive::uploads)),
            ManagedTelegramAccount::update_cursor,
        )))
        .find_or_fail(session.id)
        .await?;
    assert_eq!(loaded_session.drives.len(), 1);
    assert_eq!(loaded_session.fallback_proxies.len(), 1);
    assert_eq!(loaded_session.fallback_proxies[0].id, fallback_proxy.id);
    assert_eq!(loaded_session.fallback_proxies[0].join.position, 1);
    assert_eq!(loaded_session.events.len(), 1);
    assert_eq!(loaded_session.grants.len(), 1);
    assert_eq!(loaded_session.invites.len(), 1);
    assert_eq!(loaded_session.chat_documents.len(), 1);
    assert_eq!(loaded_session.upload_bindings.len(), 1);
    let loaded_managed = loaded_session.managed_account.as_ref().expect("managed loaded");
    assert_eq!(loaded_managed.pairings.len(), 1);
    assert_eq!(loaded_managed.drives[0].inbox_receipts.len(), 1);
    assert_eq!(loaded_managed.drives[0].uploads.len(), 1);
    assert!(loaded_managed.update_cursor.is_some());

    let loaded_transfer = UploadTransfer::query()
        .with((
            UploadTransfer::user,
            UploadTransfer::storage_object,
            UploadTransfer::telegram_binding,
        ))
        .find_or_fail(transfer.id)
        .await?;
    assert_eq!(loaded_transfer.storage_object.as_ref().expect("obj").id, object.id);
    assert_eq!(
        loaded_transfer.telegram_binding.as_ref().expect("binding").transfer_id,
        binding.transfer_id
    );
    let loaded_managed_transfer = UploadTransfer::query()
        .with(UploadTransfer::managed_upload)
        .find_or_fail(managed_transfer.id)
        .await?;
    assert_eq!(
        loaded_managed_transfer
            .managed_upload
            .as_ref()
            .expect("managed upload")
            .transfer_id,
        managed_upload.transfer_id
    );
    assert_eq!(DownloadCache::find_or_fail(object.id).await?.total_bytes, 16);

    let session_json = serde_json::to_value(&loaded_session)?;
    assert!(session_json.get("encrypted_snapshot").is_none());
    assert!(session_json.get("owner_token").is_none());
    assert!(session_json.get("owner_guard_identity").is_none());
    assert!(session_json.get("verified_phone_tag").is_none());
    assert!(serde_json::to_value(&invite)?.get("token_hash").is_none());
    assert!(serde_json::to_value(&chat_doc)?.get("file_reference").is_none());
    assert!(serde_json::to_value(&chat_doc)?.get("access_hash").is_none());
    assert!(serde_json::to_value(&pairing)?.get("code_digest").is_none());
    assert!(serde_json::to_value(&challenge)?.get("code_digest").is_none());
    assert!(serde_json::to_value(&loaded_transfer)?.get("source_digest").is_none());
    assert!(serde_json::to_value(&loaded_transfer)?.get("verified_digest").is_none());

    assert!(owner.can(TelegramSessionPolicy::update, &session).await?);
    assert!(!grantee.can(TelegramSessionPolicy::delete, &session).await?);
    assert!(owner.can(TelegramDrivePolicy::view, &drive).await?);
    assert!(owner.can(UploadTransferPolicy::view, &transfer).await?);
    assert!(!grantee.can(UploadTransferPolicy::delete, &transfer).await?);

    Ok(())
}

#[laravel::test]
async fn storage_s3_mesh_pool_and_audit_models(_app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;
    let other = User::factory().create().await?;
    let object = insert_verified_object(&owner, "archive.tar", "stor-1").await?;
    let file = create!(File {
        user: &owner,
        storage_object: &object,
        name: "archive.tar",
    })
    .await?;

    create!(StorageQuotaLimit {
        user: &owner,
        limit_bytes: 1_000_000_000,
    })
    .await?;
    create!(StorageProviderPreference { user: &owner }).await?;
    let run = create!(StorageAuditRun {
        user: &owner,
        transfer_id: object.id,
        source: "catalog",
    })
    .await?;
    create!(StorageAuditIncident {
        user: &owner,
        transfer_id: object.id,
        check_kind: "catalog",
        code: "mismatch",
        state: StorageAuditIncidentState::Open,
        occurrences: 1,
        first_run_id: run.id,
        run: &run,
    })
    .await?;
    let prov_tx = create!(StorageProviderTransfer {
        user: &owner,
        request_id: laravel::str::Uuid::from_bytes([7u8; 16]),
        operation: StorageProviderTransferOperation::Copy,
        source_kind: StorageProviderKind::Telegram,
        source_ref: "telegram:1",
        destination_kind: StorageProviderKind::S3,
        destination_ref: "s3:1",
        destination_file: &file,
        status: StorageProviderTransferStatus::Pending,
    })
    .await?;
    let s3 = create!(S3StorageConnection {
        user: &owner,
        label: "R2 Backup",
        endpoint_url: "https://s3.example.com",
        bucket: "roxi-test",
        access_key_id: "AKIASECRETKEY",
        secret_access_key: "super-secret-value",
    })
    .await?;
    create!(S3ObjectReplica {
        user: &owner,
        connection: &s3,
        file: &file,
        object_key: "archive.tar",
        size_bytes: 16,
        sha256: vec![0u8; 32],
    })
    .await?;
    let pool = create!(StoragePool {
        user: &owner,
        name: "Primary Pool",
    })
    .await?;
    create!(StoragePoolMember {
        pool: &pool,
        user: &owner,
        provider_kind: StorageProviderKind::S3,
        s3_connection_id: s3.id,
    })
    .await?;

    let device = create!(MeshDevice {
        user: &owner,
        name: "Linux Box",
        platform: MeshPlatform::Linux,
        auth_token_hash: hex64('a'),
        lan_public_key: hex64('e'),
        control_session_required: true,
        control_session_hash: hex64('d'),
        control_session_expires_at: laravel::now().plus(1.hours()),
    })
    .await?;
    let pairing_tok = create!(MeshPairingToken {
        user: &owner,
        label: "Box Pairing",
        platform: MeshPlatform::Linux,
        code_hash: hex64('b'),
        expires_at: laravel::now().plus(15.minutes()),
    })
    .await?;
    let root = create!(MeshSharedRoot {
        device: &device,
        user: &owner,
        label: "Data",
        relative_label_path: "data",
    })
    .await?;
    let mesh_tx = create!(MeshTransfer {
        user: &owner,
        source_device: &device,
        source_root_id: root.id,
        source_path: "a.bin",
        destination_device: &device,
        dest_root_id: root.id,
        dest_path: "b.bin",
        ticket_secret: "secret-ticket",
        ticket_hash: hex64('c'),
        expires_at: laravel::now().plus(1.hours()),
    })
    .await?;
    create!(MeshSignal {
        user: &owner,
        from_device: &device,
        to_device: &device,
        signal_kind: "webrtc_offer",
        payload: json!({ "sdp": "v=0" }),
        expires_at: laravel::now().plus(5.minutes()),
    })
    .await?;
    let clip = create!(MeshClipboardItem {
        user: &owner,
        source_device: &device,
        body: "private clipboard text",
        expires_at: laravel::now().plus(10.minutes()),
    })
    .await?;
    create!(MeshIndexedEntry {
        user: &owner,
        device: &device,
        root: &root,
        relative_path: "docs/a.txt",
        file_name: "a.txt",
        size_bytes: 12,
        modified_at_unix: 1_760_000_000,
    })
    .await?;
    create!(MeshMobileBackupPolicy {
        user: &owner,
        device: &device,
        source_root_id: root.id,
        destination_kind: "telegram",
    })
    .await?;
    assert!(MeshQosPolicy::query().count().await? >= 1);

    let loaded_user = User::query()
        .with((
            User::quota_limit,
            User::storage_provider_preference,
            User::s3_connections.with(S3StorageConnection::replicas),
            User::storage_pools.with(StoragePool::members),
            User::mesh_devices.with((
                MeshDevice::shared_roots,
                MeshDevice::signals,
                MeshDevice::indexed_entries,
                MeshDevice::mobile_backup_policies,
            )),
        ))
        .find_or_fail(owner.id)
        .await?;
    assert_eq!(
        loaded_user.quota_limit.as_ref().expect("quota").limit_bytes,
        1_000_000_000
    );
    assert!(loaded_user.storage_provider_preference.is_some());
    assert_eq!(loaded_user.s3_connections[0].replicas.len(), 1);
    assert_eq!(loaded_user.storage_pools[0].members.len(), 1);
    assert_eq!(loaded_user.mesh_devices[0].shared_roots.len(), 1);
    assert_eq!(loaded_user.mesh_devices[0].signals.len(), 1);
    assert_eq!(loaded_user.mesh_devices[0].indexed_entries.len(), 1);
    assert_eq!(loaded_user.mesh_devices[0].mobile_backup_policies.len(), 1);

    let loaded_run = StorageAuditRun::query()
        .with(StorageAuditRun::incidents)
        .find_or_fail(run.id)
        .await?;
    assert_eq!(loaded_run.incidents.len(), 1);
    assert_eq!(prov_tx.destination_file_id, Some(file.id));
    assert!(StorageObjectDeletionRequest::find(object.id).await?.is_none());

    assert!(serde_json::to_value(&s3)?.get("access_key_id").is_none());
    assert!(serde_json::to_value(&s3)?.get("secret_access_key").is_none());
    assert!(serde_json::to_value(&device)?.get("auth_token_hash").is_none());
    assert!(serde_json::to_value(&device)?.get("lan_public_key").is_none());
    assert!(serde_json::to_value(&device)?.get("control_session_hash").is_none());
    assert!(serde_json::to_value(&pairing_tok)?.get("code_hash").is_none());
    assert!(serde_json::to_value(&mesh_tx)?.get("ticket_secret").is_none());
    assert!(serde_json::to_value(&mesh_tx)?.get("ticket_hash").is_none());
    assert!(serde_json::to_value(&clip)?.get("body").is_none());

    assert!(owner.can(StoragePoolPolicy::update, &pool).await?);
    assert!(!other.can(StoragePoolPolicy::view, &pool).await?);
    assert!(owner.can(S3StorageConnectionPolicy::delete, &s3).await?);
    assert!(owner.can(MeshDevicePolicy::view, &device).await?);
    assert!(!other.can(MeshDevicePolicy::delete, &device).await?);
    assert!(owner.can(MeshSharedRootPolicy::update, &root).await?);

    Ok(())
}

#[laravel::test]
async fn wave_1b_enums_scopes_and_factories(_app: Application) -> laravel::Result<()> {
    let owner = User::factory().create().await?;

    let active_dir = Directory::factory().for_(Directory::user, &owner).create().await?;
    let _trashed_dir = Directory::factory()
        .for_(Directory::user, &owner)
        .trashed()
        .create()
        .await?;
    assert_eq!(owner.directories().filter(Directory::active()).count().await?, 1);
    assert_eq!(owner.directories().filter(Directory::trashed()).count().await?, 1);
    assert_eq!(active_dir.user_id, owner.id);

    let _enabled_proxy = TelegramProxy::factory()
        .for_(TelegramProxy::user, &owner)
        .create()
        .await?;
    let _disabled_proxy = TelegramProxy::factory()
        .for_(TelegramProxy::user, &owner)
        .disabled()
        .create()
        .await?;
    assert_eq!(owner.proxies().filter(TelegramProxy::active()).count().await?, 1);

    let auth_session = TelegramSession::factory()
        .for_(TelegramSession::user, &owner)
        .authorized()
        .create()
        .await?;
    let _bot_session = TelegramSession::factory()
        .for_(TelegramSession::user, &owner)
        .bot()
        .create()
        .await?;
    assert_eq!(
        owner
            .telegram_sessions()
            .filter(TelegramSession::authorized())
            .count()
            .await?,
        1
    );
    assert_eq!(
        owner.telegram_sessions().filter(TelegramSession::bot()).count().await?,
        1
    );
    assert_eq!(
        owner
            .telegram_sessions()
            .filter(TelegramSession::active())
            .count()
            .await?,
        2
    );

    let drive = TelegramDrive::factory()
        .for_(TelegramDrive::session, &auth_session)
        .for_(TelegramDrive::user, &owner)
        .create()
        .await?;
    assert_eq!(drive.destination_kind, TelegramDestinationKind::SavedMessages);

    let _enabled_s3 = S3StorageConnection::factory()
        .for_(S3StorageConnection::user, &owner)
        .create()
        .await?;
    let _disabled_s3 = S3StorageConnection::factory()
        .for_(S3StorageConnection::user, &owner)
        .disabled()
        .create()
        .await?;
    assert_eq!(
        owner
            .s3_connections()
            .filter(S3StorageConnection::active())
            .count()
            .await?,
        1
    );

    let _active_device = MeshDevice::factory().for_(MeshDevice::user, &owner).create().await?;
    let _revoked_device = MeshDevice::factory()
        .for_(MeshDevice::user, &owner)
        .revoked()
        .create()
        .await?;
    assert_eq!(owner.mesh_devices().filter(MeshDevice::active()).count().await?, 1);

    let pool = StoragePool::factory().for_(StoragePool::user, &owner).create().await?;
    assert_eq!(pool.user_id, owner.id);

    let _queued_tx = UploadTransfer::factory()
        .for_(UploadTransfer::user, &owner)
        .create()
        .await?;
    let completed_tx = UploadTransfer::factory()
        .for_(UploadTransfer::user, &owner)
        .completed()
        .create()
        .await?;
    assert_eq!(
        owner
            .upload_transfers()
            .filter(UploadTransfer::in_flight())
            .count()
            .await?,
        1
    );
    assert_eq!(
        owner
            .upload_transfers()
            .filter(UploadTransfer::completed())
            .count()
            .await?,
        1
    );
    assert_eq!(completed_tx.user_id, owner.id);

    let obj = insert_verified_object(&owner, "ready.bin", "scope-ready").await?;
    create!(DownloadCache {
        storage_object: &obj,
        user: &owner,
        total_bytes: 16,
        confirmed_bytes: 16,
        state: DownloadCacheState::Ready,
    })
    .await?;
    assert_eq!(
        DownloadCache::query()
            .filter(DownloadCache::user_id.eq(owner.id) & DownloadCache::ready())
            .count()
            .await?,
        1
    );

    Ok(())
}
