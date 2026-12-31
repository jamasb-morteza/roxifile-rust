use app::models::User;
use laravel::{Application, db, testing::prelude::*};
use ring::hmac;
use serde_json::json;

const TEST_ZARINPAL_SECRET: &str = "test-zarinpal-creator-secret";
const TEST_STRIPE_SECRET: &str = "test-stripe-creator-secret";

fn sign_hmac_hex(secret: &str, message: &[u8]) -> String {
    let key = hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes());
    let tag = hmac::sign(&key, message);
    let mut hex = String::with_capacity(64);
    for b in tag.as_ref() {
        use std::fmt::Write as _;
        let _ = write!(hex, "{b:02x}");
    }
    hex
}

fn configured_creator_app() -> Application {
    app::testing::configure()
        .with_envs([
            ("ROXIFILE_BILLING_ZARINPAL_MERCHANT_ID", "merchant-creator-001"),
            ("ROXIFILE_BILLING_ZARINPAL_WEBHOOK_SECRET", TEST_ZARINPAL_SECRET),
            ("ROXIFILE_BILLING_STRIPE_WEBHOOK_SECRET", TEST_STRIPE_SECRET),
            ("ROXIFILE_BILLING_PADDLE_WEBHOOK_SECRET", "test-paddle-creator-secret"),
            ("ROXIFILE_BILLING_CHECKOUT_BASE_URL", "https://checkout.roxifile.test"),
        ])
        .create()
}

async fn create_api_token(app: &Application, user: &User, scopes: &[&str]) -> laravel::Result<String> {
    let res = app
        .post("/account/api-tokens")
        .acting_as(user)
        .json(json!({
            "name": "Creator Test Client",
            "scopes": scopes,
        }))
        .await;
    res.assert_created();
    Ok(res.json()["plain_text_token"].as_str().unwrap().to_owned())
}

async fn create_file_fixture(
    owner: i64,
    name: &str,
    size_bytes: i64,
    seq: i64,
    protected: bool,
) -> laravel::Result<i64> {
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

    let pub_key = format!("creator-fixture-{owner}-{seq}");
    let mime = if protected {
        "application/x-roxifile-encrypted"
    } else {
        "application/zip"
    };

    let transfer = db::query!(
        "INSERT INTO upload_transfers(user_id,total_bytes,ingress_bytes,confirmed_bytes,part_size,part_count,window_width,state,publication_key,destination_key,source_digest,verified_digest,verified_bytes,destination_verified_at,file_identifier)
         VALUES({owner},{size_bytes},{size_bytes},{size_bytes},{size_bytes},1,1,'completed',{pub_key},'synthetic',decode(repeat('33',32),'hex'),decode(repeat('33',32),'hex'),{size_bytes},clock_timestamp(),'synthetic')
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
         SELECT id,user_id,{name},total_bytes,verified_digest,destination_verified_at,{mime}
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

#[laravel::test(app = configured_creator_app)]
async fn curator_profile_analytics_verification_fan_support_and_subscriber_playlists(
    app: Application,
) -> laravel::Result<()> {
    let curator = User::factory().create().await?;
    let fan = User::factory().create().await?;
    let admin = User::factory().create().await?;
    let curator_id = i64::try_from(curator.id)?;
    let fan_id = i64::try_from(fan.id)?;
    let admin_id = i64::try_from(admin.id)?;

    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;
    db::query!(
        "UPDATE users SET email_verified_at = clock_timestamp() WHERE id IN ({curator_id}, {fan_id}, {admin_id})"
    )
    .update()
    .await?;

    // Reserved handle rejected.
    app.put("/media/curator/profile")
        .acting_as(&curator)
        .json(json!({
            "handle": "admin",
            "display_name": "Bad",
            "default_market": "iran",
            "support_currency": "IRR",
            "original_content_attested": true,
            "accepts_fan_support": true,
        }))
        .await
        .assert_status(422);

    // Market-currency mismatch rejected.
    app.put("/media/curator/profile")
        .acting_as(&curator)
        .json(json!({
            "handle": "nima_beats",
            "display_name": "Nima Beats",
            "default_market": "iran",
            "support_currency": "USD",
            "original_content_attested": true,
            "accepts_fan_support": true,
        }))
        .await
        .assert_status(422);

    // Fan support without original content attestation rejected.
    app.put("/media/curator/profile")
        .acting_as(&curator)
        .json(json!({
            "handle": "nima_beats",
            "display_name": "Nima Beats",
            "default_market": "iran",
            "support_currency": "IRR",
            "original_content_attested": false,
            "accepts_fan_support": true,
        }))
        .await
        .assert_status(422);

    // Save attested curator profile (starts as pending).
    let saved = app
        .put("/media/curator/profile")
        .acting_as(&curator)
        .json(json!({
            "handle": "Nima_Beats",
            "display_name": "Nima Beats",
            "bio": "Original ambient mixes",
            "default_market": "iran",
            "support_currency": "IRR",
            "suggested_tip_minor": 500000,
            "subscriber_monthly_minor": 1000000,
            "original_content_attested": true,
            "accepts_fan_support": true,
        }))
        .await;
    saved.assert_ok();
    let profile_id: i64 = saved.json()["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(saved.json()["handle"], "nima_beats");
    assert_eq!(saved.json()["verification_status"], "pending");

    // Seed 1 public + 1 ROXIF001 track and listening events; ROXI-16H analytics must exclude protected track.
    let pub_track_id = db::query!(
        "INSERT INTO media_tracks (user_id, source_kind, track_identity, title, artist, album, genre, duration_seconds, size_bytes, mime_type)
         VALUES ({curator_id}, 'copied', 'cur-pub-1', 'Dawn Echo', 'Nima', 'LP', 'Ambient', 240, 2048, 'audio/mpeg')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;
    let prot_track_id = db::query!(
        "INSERT INTO media_tracks (user_id, source_kind, track_identity, title, artist, album, genre, duration_seconds, size_bytes, mime_type)
         VALUES ({curator_id}, 'copied', 'cur-prot-1', 'VaultSecret.roxif', 'Hidden', 'Vault', 'Private', 180, 1024, 'application/x-roxifile-encrypted')
         RETURNING id"
    )
    .insert_returning()
    .await?
    .unwrap()
    .try_get::<i64>("id")?;
    db::query!(
        "INSERT INTO media_listening_events (owner_user_id, listener_user_id, track_id, listened_seconds, completed, skipped)
         VALUES ({curator_id}, {fan_id}, {pub_track_id}, 240, true, false),
                ({curator_id}, {fan_id}, {prot_track_id}, 180, true, false)"
    )
    .insert()
    .await?;

    let studio = app.get("/media/curator/profile").acting_as(&curator).await;
    studio.assert_ok();
    assert_eq!(studio.json()["analytics"]["total_plays"], 1);
    assert_eq!(studio.json()["analytics"]["completed_plays"], 1);

    // Non-admin verify rejected with 403.
    app.post(format!("/admin/curators/{profile_id}/verify"))
        .acting_as(&fan)
        .json(json!({
            "verification_status": "verified",
            "reason": "unauthorized attempt",
            "password": "password",
        }))
        .await
        .assert_status(403);

    // Admin verifies curator.
    let verified = app
        .post(format!("/admin/curators/{profile_id}/verify"))
        .acting_as(&admin)
        .json(json!({
            "verification_status": "verified",
            "reason": "Original artist verified",
            "password": "password",
        }))
        .await;
    verified.assert_ok();
    assert_eq!(verified.json()["verification_status"], "verified");

    // Public curator page renders without exposing email.
    let curator_page = app.get("/c/nima_beats").await;
    curator_page.assert_ok();
    assert!(!curator_page.text().contains(&curator.email));
    curator_page
        .assert_inertia()
        .component("Public/Curator")
        .equals("curator.profile.handle", "nima_beats")
        .equals("curator.profile.verification_status", "verified");

    // Create subscriber-only public playlist with 1 public track.
    let pl_res = app
        .post("/media/playlists")
        .acting_as(&curator)
        .json(json!({
            "name": "Members Only Mix",
            "kind": "manual",
            "visibility": "public",
            "subscriber_only": true,
        }))
        .await;
    pl_res.assert_created();
    let pl_id: i64 = pl_res.json()["id"].as_str().unwrap().parse().unwrap();
    db::query!(
        "INSERT INTO media_playlist_tracks (playlist_id, track_id, position, added_by_user_id, copy_authorized)
         VALUES ({pl_id}, {pub_track_id}, 1, {curator_id}, true)"
    )
    .insert()
    .await?;

    // Non-subscriber sees locked preview on /p/{id} and 402 on API / web show endpoints.
    let locked_page = app.get(format!("/p/{pl_id}")).acting_as(&fan).await;
    locked_page.assert_ok();
    locked_page
        .assert_inertia()
        .component("Public/Playlist")
        .equals("playlist.subscriber_only", true)
        .equals("playlist.subscriber_locked", true)
        .equals("playlist.curator_handle", "nima_beats")
        .satisfies("playlist.tracks", |tracks: Vec<serde_json::Value>| tracks.is_empty());

    app.get(format!("/media/playlists/{pl_id}"))
        .acting_as(&fan)
        .await
        .assert_status(402);

    let fan_media_token = create_api_token(&app, &fan, &["media:read", "billing:write"]).await?;
    app.get(format!("/api/v1/media/playlists/{pl_id}"))
        .header("authorization", format!("Bearer {fan_media_token}"))
        .await
        .assert_status(402);

    // Self-support rejected (422).
    app.post("/media/curators/nima_beats/support")
        .acting_as(&curator)
        .json(json!({
            "support_kind": "tip",
            "market": "iran",
            "payment_rail": "zarinpal",
            "amount_minor": 500000,
            "idempotency_key": "self-tip-1",
        }))
        .await
        .assert_status(422);

    // Mismatched market rejected (422).
    app.post("/media/curators/nima_beats/support")
        .acting_as(&fan)
        .json(json!({
            "support_kind": "monthly_subscription",
            "market": "international",
            "payment_rail": "stripe_checkout",
            "idempotency_key": "wrong-market-1",
        }))
        .await
        .assert_status(422);

    // Fan creates monthly subscription order (12% fee = 120,000 IRR on 1,000,000 IRR).
    let sub_order = app
        .post("/api/v1/media/curators/nima_beats/support")
        .header("authorization", format!("Bearer {fan_media_token}"))
        .json(json!({
            "support_kind": "monthly_subscription",
            "market": "iran",
            "distribution_channel": "web_direct",
            "payment_rail": "zarinpal",
            "idempotency_key": "fan-sub-idem-1",
        }))
        .await;
    sub_order.assert_created();
    let order_id: i64 = sub_order.json()["order_id"].as_str().unwrap().parse().unwrap();
    assert_eq!(sub_order.json()["fee_breakdown"]["fee_bps"], 1200);
    assert_eq!(sub_order.json()["fee_breakdown"]["platform_fee_minor"], 120_000);
    assert_eq!(sub_order.json()["fee_breakdown"]["creator_net_minor"], 880_000);

    // Idempotency parameter mismatch rejected with 409.
    app.post("/api/v1/media/curators/nima_beats/support")
        .header("authorization", format!("Bearer {fan_media_token}"))
        .json(json!({
            "support_kind": "tip",
            "market": "iran",
            "distribution_channel": "web_direct",
            "payment_rail": "zarinpal",
            "amount_minor": 500000,
            "idempotency_key": "fan-sub-idem-1",
        }))
        .await
        .assert_status(409);

    // Bad HMAC signature rejected (401).
    let wh_body = serde_json::to_vec(&json!({
        "event_id": "evt_cur_sub_1",
        "event_type": "curator_support.paid",
        "order_id": order_id,
        "provider_reference": "zp-ref-1",
        "amount_minor": 1_000_000,
        "currency": "IRR",
    }))?;
    app.post("/api/webhooks/creator/zarinpal")
        .header("content-type", "application/json")
        .header("x-roxifile-billing-signature", "00".repeat(32))
        .body(wh_body.clone())
        .await
        .assert_status(401);

    // Tampered amount rejected (422).
    let bad_amount_body = serde_json::to_vec(&json!({
        "event_id": "evt_cur_bad_amt",
        "event_type": "curator_support.paid",
        "order_id": order_id,
        "amount_minor": 500_000,
        "currency": "IRR",
    }))?;
    app.post("/api/webhooks/creator/zarinpal")
        .header("content-type", "application/json")
        .header(
            "x-roxifile-billing-signature",
            sign_hmac_hex(TEST_ZARINPAL_SECRET, &bad_amount_body),
        )
        .body(bad_amount_body)
        .await
        .assert_status(422);

    // Valid signed webhook settles subscription and deduplicates on replay.
    let sig = sign_hmac_hex(TEST_ZARINPAL_SECRET, &wh_body);
    let settled = app
        .post("/api/webhooks/creator/zarinpal")
        .header("content-type", "application/json")
        .header("x-roxifile-billing-signature", sig.clone())
        .body(wh_body.clone())
        .await;
    settled.assert_ok();
    assert_eq!(settled.json()["status"], "active");
    assert_eq!(settled.json()["already_processed"], false);

    let replay = app
        .post("/api/webhooks/creator/zarinpal")
        .header("content-type", "application/json")
        .header("x-roxifile-billing-signature", sig)
        .body(wh_body)
        .await;
    replay.assert_ok();
    assert_eq!(replay.json()["already_processed"], true);

    // Fan now unlocks subscriber-only playlist on /p/{id} and /media/playlists/{id}.
    let unlocked_page = app.get(format!("/p/{pl_id}")).acting_as(&fan).await;
    unlocked_page.assert_ok();
    unlocked_page
        .assert_inertia()
        .equals("playlist.subscriber_locked", false)
        .satisfies("playlist.tracks", |tracks: Vec<serde_json::Value>| tracks.len() == 1);

    app.get(format!("/media/playlists/{pl_id}"))
        .acting_as(&fan)
        .await
        .assert_ok();

    let studio_after = app.get("/media/curator/profile").acting_as(&curator).await;
    studio_after.assert_ok();
    assert_eq!(studio_after.json()["analytics"]["active_subscribers"], 1);
    assert_eq!(
        studio_after.json()["analytics"]["earnings_by_currency"][0]["creator_net_minor"],
        880_000
    );

    Ok(())
}

#[laravel::test(app = configured_creator_app)]
async fn paywalled_share_links_creator_packs_enforce_402_attestation_and_roxif001_exclusion(
    app: Application,
) -> laravel::Result<()> {
    let seller = User::factory().create().await?;
    let buyer = User::factory().create().await?;
    let seller_id = i64::try_from(seller.id)?;
    let _buyer_id = i64::try_from(buyer.id)?;
    db::query!("UPDATE users SET email_verified_at = clock_timestamp() WHERE id IN ({seller_id}, {_buyer_id})")
        .update()
        .await?;

    let regular_file = create_file_fixture(seller_id, "sample-pack-original.zip", 4096, 1, false).await?;
    let protected_file = create_file_fixture(seller_id, "vault-secret.roxif", 2048, 2, true).await?;

    let reg_link = app
        .post("/sharing/links")
        .acting_as(&seller)
        .json(json!({
            "target_kind": "file",
            "target_id": regular_file,
            "audience": "public",
            "expires_in_seconds": 3600,
        }))
        .await;
    reg_link.assert_created();
    let reg_link_id: i64 = reg_link.json()["link"]["id"].as_str().unwrap().parse().unwrap();
    let reg_token = reg_link.json()["token"].as_str().unwrap().to_owned();

    let prot_link = app
        .post("/sharing/links")
        .acting_as(&seller)
        .json(json!({
            "target_kind": "file",
            "target_id": protected_file,
            "audience": "public",
            "expires_in_seconds": 3600,
        }))
        .await;
    prot_link.assert_created();
    let prot_link_id: i64 = prot_link.json()["link"]["id"].as_str().unwrap().parse().unwrap();

    // Unattested offer rejected (422).
    app.post("/sharing/creator-offers")
        .acting_as(&seller)
        .json(json!({
            "share_link_id": reg_link_id,
            "offer_kind": "creator_file_pack",
            "slug": "synth-kit-v1",
            "title": "Synth Kit v1",
            "market": "international",
            "currency": "USD",
            "price_minor": 1000,
            "original_content_attested": false,
        }))
        .await
        .assert_status(422);

    // ROXIF001 encrypted file rejected (422).
    app.post("/sharing/creator-offers")
        .acting_as(&seller)
        .json(json!({
            "share_link_id": prot_link_id,
            "offer_kind": "creator_file_pack",
            "slug": "secret-pack",
            "title": "Secret Pack",
            "market": "international",
            "currency": "USD",
            "price_minor": 1000,
            "original_content_attested": true,
        }))
        .await
        .assert_status(422);

    // Market-currency mismatch rejected (422).
    app.post("/sharing/creator-offers")
        .acting_as(&seller)
        .json(json!({
            "share_link_id": reg_link_id,
            "offer_kind": "creator_file_pack",
            "slug": "synth-kit-bad",
            "title": "Synth Kit",
            "market": "international",
            "currency": "IRR",
            "price_minor": 500_000,
            "original_content_attested": true,
        }))
        .await
        .assert_status(422);

    // Create valid attested creator pack (7.5% = 750 bps fee).
    let offer_res = app
        .post("/sharing/creator-offers")
        .acting_as(&seller)
        .json(json!({
            "share_link_id": reg_link_id,
            "offer_kind": "creator_file_pack",
            "slug": "synth-kit-v1",
            "title": "Synth Kit v1",
            "description": "Original royalty-free synth patches",
            "market": "international",
            "currency": "USD",
            "price_minor": 1000,
            "original_content_attested": true,
        }))
        .await;
    offer_res.assert_created();
    let offer_id: i64 = offer_res.json()["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(offer_res.json()["platform_fee_bps"], 750);

    // Unpurchased guest sees payment_required with redacted target metadata on /s/{token}.
    let paywalled_page = app.get(format!("/s/{reg_token}")).await;
    paywalled_page.assert_ok();
    let pw_inertia = paywalled_page.assert_inertia();
    pw_inertia
        .component("Public/ShareLink")
        .equals("preview.status", "payment_required")
        .equals("preview.paywall.slug", "synth-kit-v1");
    assert!(pw_inertia.prop("preview.display_name").is_none_or(|v| v.is_null()));
    assert!(pw_inertia.prop("preview.size_bytes").is_none_or(|v| v.is_null()));
    assert!(pw_inertia.prop("preview.mime_type").is_none_or(|v| v.is_null()));
    assert!(pw_inertia.prop("preview.share_id").is_none_or(|v| v.is_null()));

    // Public pack page hides seller email and raw filename.
    let pack_page = app.get("/packs/synth-kit-v1").await;
    pack_page.assert_ok();
    let pack_text = pack_page.text();
    assert!(!pack_text.contains(&seller.email));
    assert!(!pack_text.contains("sample-pack-original.zip"));

    // Unpurchased buyer gets 402 on /access and /save.
    app.post(format!("/sharing/public/links/{reg_token}/access"))
        .acting_as(&buyer)
        .json(json!({ "consume_download": false }))
        .await
        .assert_status(402);

    app.post(format!("/sharing/links/{reg_link_id}/save"))
        .acting_as(&buyer)
        .json(json!({ "copied_name": "stolen.zip" }))
        .await
        .assert_status(402);

    // Self-purchase rejected (422).
    app.post(format!("/sharing/creator-offers/{offer_id}/checkout"))
        .acting_as(&seller)
        .json(json!({
            "market": "international",
            "payment_rail": "stripe_checkout",
            "idempotency_key": "self-buy-1",
        }))
        .await
        .assert_status(422);

    // Buyer creates purchase order via Bearer API (scope check first).
    let wrong_scope_tok = create_api_token(&app, &buyer, &["sharing:read"]).await?;
    app.post(format!("/api/v1/sharing/creator-offers/{offer_id}/checkout"))
        .header("authorization", format!("Bearer {wrong_scope_tok}"))
        .json(json!({
            "market": "international",
            "payment_rail": "stripe_checkout",
            "idempotency_key": "buyer-pack-1",
        }))
        .await
        .assert_status(403);

    let buyer_tok = create_api_token(&app, &buyer, &["sharing:read", "billing:write"]).await?;
    let order = app
        .post(format!("/api/v1/sharing/creator-offers/{offer_id}/checkout"))
        .header("authorization", format!("Bearer {buyer_tok}"))
        .json(json!({
            "market": "international",
            "distribution_channel": "web_direct",
            "payment_rail": "stripe_checkout",
            "idempotency_key": "buyer-pack-1",
        }))
        .await;
    order.assert_created();
    let order_id: i64 = order.json()["order_id"].as_str().unwrap().parse().unwrap();
    assert_eq!(order.json()["fee_breakdown"]["fee_bps"], 750);
    assert_eq!(order.json()["fee_breakdown"]["platform_fee_minor"], 75);
    assert_eq!(order.json()["fee_breakdown"]["creator_net_minor"], 925);

    // Idempotency mismatch returns 409.
    app.post(format!("/api/v1/sharing/creator-offers/{offer_id}/checkout"))
        .header("authorization", format!("Bearer {buyer_tok}"))
        .json(json!({
            "market": "international",
            "distribution_channel": "web_direct",
            "payment_rail": "paddle_web",
            "idempotency_key": "buyer-pack-1",
        }))
        .await
        .assert_status(409);

    // Signed webhook settles purchase and deduplicates on replay.
    let wh_body = serde_json::to_vec(&json!({
        "event_id": "evt_pack_paid_1",
        "event_type": "creator_offer.paid",
        "order_id": order_id,
        "provider_reference": "cs_test_123",
        "amount_minor": 1000,
        "currency": "USD",
    }))?;
    let sig = sign_hmac_hex(TEST_STRIPE_SECRET, &wh_body);
    let settled = app
        .post("/api/webhooks/creator/stripe_checkout")
        .header("content-type", "application/json")
        .header("x-roxifile-billing-signature", sig.clone())
        .body(wh_body.clone())
        .await;
    settled.assert_ok();
    assert_eq!(settled.json()["status"], "completed");

    let replay = app
        .post("/api/webhooks/creator/stripe_checkout")
        .header("content-type", "application/json")
        .header("x-roxifile-billing-signature", sig)
        .body(wh_body)
        .await;
    replay.assert_ok();
    assert_eq!(replay.json()["already_processed"], true);

    // Buyer now sees ready preview, succeeds on /access & /save, and repeat checkout replays completed purchase.
    let unlocked = app.get(format!("/s/{reg_token}")).acting_as(&buyer).await;
    unlocked.assert_ok();
    unlocked
        .assert_inertia()
        .equals("preview.status", "ready")
        .equals("preview.display_name", "sample-pack-original.zip");

    app.post(format!("/sharing/public/links/{reg_token}/access"))
        .acting_as(&buyer)
        .json(json!({ "consume_download": false }))
        .await
        .assert_ok();

    app.post(format!("/sharing/links/{reg_link_id}/save"))
        .acting_as(&buyer)
        .json(json!({ "copied_name": "owned-synth-kit.zip" }))
        .await
        .assert_created();

    let repeat_buy = app
        .post(format!("/api/v1/sharing/creator-offers/{offer_id}/checkout"))
        .header("authorization", format!("Bearer {buyer_tok}"))
        .json(json!({
            "market": "international",
            "distribution_channel": "web_direct",
            "payment_rail": "stripe_checkout",
            "idempotency_key": "buyer-pack-2",
        }))
        .await;
    repeat_buy.assert_ok();
    assert_eq!(repeat_buy.json()["status"], "completed");
    assert_eq!(repeat_buy.json()["idempotent_replay"], true);

    // GDPR export includes creator_monetization summary.
    let export = app.get("/account/data-export").acting_as(&seller).await;
    export.assert_ok();
    assert_eq!(export.json()["creator_monetization"]["creator_offers_count"], 1);

    // Hard delete cleans up seller's creator offers (and cascades purchases).
    let del_res = app
        .delete("/account")
        .acting_as(&seller)
        .header("accept", "application/json")
        .json(json!({ "password": "password", "confirmation": "DELETE" }))
        .await;
    del_res.assert_ok();
    let remaining_offers =
        db::query!("SELECT count(*)::bigint FROM sharing_creator_offers WHERE owner_id = {seller_id}")
            .scalar::<i64>()
            .await?
            .unwrap_or(0);
    assert_eq!(remaining_offers, 0);

    Ok(())
}
