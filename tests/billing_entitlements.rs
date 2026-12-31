use app::domains::identity::consume_ai_credits;
use app::http::middleware::throttle::api_rate_limit_for_plan;
use app::models::User;
use laravel::{Application, db, testing::prelude::*};
use ring::hmac;
use serde_json::json;

const TEST_ZARINPAL_SECRET: &str = "test-zarinpal-webhook-secret";
const TEST_STRIPE_SECRET: &str = "test-stripe-webhook-secret";
const TEST_IAP_SECRET: &str = "test-iap-verification-secret";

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

fn configured_billing_app() -> Application {
    app::testing::configure()
        .with_envs([
            ("ROXIFILE_BILLING_ZARINPAL_MERCHANT_ID", "merchant-test-001"),
            ("ROXIFILE_BILLING_ZARINPAL_WEBHOOK_SECRET", TEST_ZARINPAL_SECRET),
            ("ROXIFILE_BILLING_STRIPE_WEBHOOK_SECRET", TEST_STRIPE_SECRET),
            ("ROXIFILE_BILLING_IAP_VERIFICATION_SECRET", TEST_IAP_SECRET),
            ("ROXIFILE_BILLING_CHECKOUT_BASE_URL", "https://checkout.roxifile.test"),
        ])
        .create()
}

async fn create_billing_token(app: &Application, user: &User, scopes: &[&str]) -> laravel::Result<String> {
    let res = app
        .post("/account/api-tokens")
        .acting_as(user)
        .json(json!({
            "name": "Mobile Billing Client",
            "scopes": scopes,
        }))
        .await;
    res.assert_created();
    Ok(res.json()["plain_text_token"].as_str().unwrap().to_owned())
}

#[laravel::test]
async fn billing_fails_closed_when_unconfigured_and_preserves_trust_14_invariants(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let token = create_billing_token(&app, &user, &["billing:read", "billing:write"]).await?;

    // Unauthenticated requests fail closed with 401.
    app.get("/api/v1/billing/entitlements").await.assert_status(401);
    app.get("/account/billing/entitlements").await.assert_status(401);

    // Free entitlements always uphold ROXI-TRUST.14 invariants.
    let ent = app
        .get("/api/v1/billing/entitlements")
        .header("authorization", format!("Bearer {token}"))
        .await;
    ent.assert_ok();
    assert_eq!(ent.json()["effective_tier"], "free");
    assert_eq!(ent.json()["capabilities"]["local_telegram_drives_unlimited"], true);
    assert_eq!(ent.json()["capabilities"]["local_roxif001_vault"], true);
    assert_eq!(ent.json()["capabilities"]["direct_lan_mesh_p2p"], true);
    assert_eq!(ent.json()["capabilities"]["on_device_music_player"], true);
    assert_eq!(ent.json()["capabilities"]["zero_privacy_penalty_guaranteed"], true);
    assert_eq!(ent.json()["capabilities"]["max_share_link_ttl_days"], 7);

    // Catalog reports awaiting_psp_credentials when secrets are empty.
    let catalog = app
        .get("/api/v1/billing/catalog?market=iran&channel=google_play")
        .header("authorization", format!("Bearer {token}"))
        .await;
    catalog.assert_ok();
    assert_eq!(catalog.json()["channel_allows_external_web_checkout"], false);
    assert_eq!(catalog.json()["allowed_rails"][0]["rail"], "google_play_billing");
    assert_eq!(catalog.json()["allowed_rails"][0]["status"], "awaiting_psp_credentials");

    // Store policy rejects disallowed rail with 422 before gateway check.
    app.post("/api/v1/billing/checkout")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "offer_sku": "plus_pro_monthly_iran",
            "market": "iran",
            "distribution_channel": "google_play",
            "payment_rail": "zarinpal",
            "idempotency_key": "disallowed-play-zarinpal",
        }))
        .await
        .assert_status(422);

    // Unconfigured gateway fails closed with 503.
    app.post("/api/v1/billing/checkout")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "offer_sku": "plus_pro_monthly_iran",
            "market": "iran",
            "distribution_channel": "web_direct",
            "payment_rail": "zarinpal",
            "idempotency_key": "unconfigured-zarinpal",
        }))
        .await
        .assert_status(503);

    // Unconfigured PSP webhook fails closed with 503.
    app.post("/api/webhooks/billing/stripe_checkout")
        .json(json!({
            "event_id": "evt_unconf",
            "event_type": "payment.succeeded",
            "order_id": 1,
            "amount_minor": 499,
            "currency": "USD"
        }))
        .await
        .assert_status(503);

    // Missing scope fails closed with 403.
    let read_only = create_billing_token(&app, &user, &["billing:read"]).await?;
    app.post("/api/v1/billing/subscription/cancel")
        .header("authorization", format!("Bearer {read_only}"))
        .await
        .assert_status(403);

    // OpenAPI lists billing endpoints.
    let spec = app.get("/api/v1/openapi.json").await;
    spec.assert_ok();
    assert!(spec.json()["paths"]["/billing/entitlements"].is_object());
    assert!(spec.json()["paths"]["/billing/checkout"].is_object());
    assert!(spec.json()["paths"]["/billing/iap/verify"].is_object());

    Ok(())
}

#[laravel::test(app = configured_billing_app)]
async fn dual_market_checkout_signed_webhooks_replay_tamper_and_plan_sync(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let user_id = i64::try_from(user.id)?;
    let token = create_billing_token(&app, &user, &["billing:read", "billing:write"]).await?;

    // Iran direct APK checkout via Zarinpal (idempotent).
    let order1 = app
        .post("/api/v1/billing/checkout")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "offer_sku": "plus_pro_monthly_iran",
            "market": "iran",
            "distribution_channel": "android_direct_apk",
            "payment_rail": "zarinpal",
            "idempotency_key": "idem-ir-pro-1",
        }))
        .await;
    order1.assert_created();
    let order_id: i64 = order1.json()["order_id"].as_str().unwrap().parse().unwrap();
    assert_eq!(order1.json()["formatted_amount"], "199,000 Toman");
    assert!(
        order1.json()["checkout_url"]
            .as_str()
            .unwrap()
            .starts_with("https://checkout.roxifile.test/billing/checkout/zarinpal/")
    );

    let replay_order = app
        .post("/api/v1/billing/checkout")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "offer_sku": "plus_pro_monthly_iran",
            "market": "iran",
            "distribution_channel": "android_direct_apk",
            "payment_rail": "zarinpal",
            "idempotency_key": "idem-ir-pro-1",
        }))
        .await;
    replay_order.assert_ok();
    assert_eq!(replay_order.json()["idempotent_replay"], true);
    assert_eq!(replay_order.json()["order_id"], order1.json()["order_id"]);

    // Reusing an idempotency key with different parameters fails closed with 409.
    app.post("/api/v1/billing/checkout")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "offer_sku": "workspaces_monthly_iran",
            "market": "iran",
            "distribution_channel": "android_direct_apk",
            "payment_rail": "zarinpal",
            "idempotency_key": "idem-ir-pro-1",
        }))
        .await
        .assert_status(409);

    // Bad webhook signature -> 401.
    let body = serde_json::to_vec(&json!({
        "event_id": "evt_zp_1",
        "event_type": "payment.succeeded",
        "order_id": order_id,
        "provider_reference": "ZP-REF-001",
        "amount_minor": 1990000,
        "currency": "IRR",
        "external_subscription_id": "sub_zp_1"
    }))?;
    app.post("/api/webhooks/billing/zarinpal")
        .header("content-type", "application/json")
        .header("x-roxifile-billing-signature", "deadbeef")
        .body(body.clone())
        .await
        .assert_status(401);

    // Tampered amount -> 422.
    let bad_amount = serde_json::to_vec(&json!({
        "event_id": "evt_zp_tamper",
        "event_type": "payment.succeeded",
        "order_id": order_id,
        "amount_minor": 100,
        "currency": "IRR"
    }))?;
    let bad_sig = sign_hmac_hex(TEST_ZARINPAL_SECRET, &bad_amount);
    app.post("/api/webhooks/billing/zarinpal")
        .header("content-type", "application/json")
        .header("x-roxifile-billing-signature", bad_sig)
        .body(bad_amount)
        .await
        .assert_status(422);

    // Valid signed webhook fulfills Plus/Pro and syncs users.plan_id -> 'pro'.
    let good_sig = sign_hmac_hex(TEST_ZARINPAL_SECRET, &body);
    let wh = app
        .post("/api/webhooks/billing/zarinpal")
        .header("content-type", "application/json")
        .header("x-roxifile-billing-signature", format!("sha256={good_sig}"))
        .body(body.clone())
        .await;
    wh.assert_ok();
    assert_eq!(wh.json()["already_processed"], false);
    assert_eq!(wh.json()["status"], "completed");

    // Replay returns duplicate without double-fulfilling.
    let wh_dup = app
        .post("/api/webhooks/billing/zarinpal")
        .header("content-type", "application/json")
        .header("x-roxifile-billing-signature", good_sig)
        .body(body)
        .await;
    wh_dup.assert_ok();
    assert_eq!(wh_dup.json()["already_processed"], true);

    let eff = app
        .get("/api/v1/billing/entitlements")
        .header("authorization", format!("Bearer {token}"))
        .await;
    eff.assert_ok();
    assert_eq!(eff.json()["effective_tier"], "plus_pro");
    assert_eq!(eff.json()["limits"]["plan_slug"], "pro");
    assert_eq!(eff.json()["capabilities"]["music_pro_features"], true);
    assert_eq!(eff.json()["capabilities"]["always_on_cloud_share_bridge"], true);

    // Cancel at period end preserves active status until period ends.
    let canceled = app
        .post("/api/v1/billing/subscription/cancel")
        .header("authorization", format!("Bearer {token}"))
        .await;
    canceled.assert_ok();
    assert_eq!(canceled.json()["subscription"]["cancel_at_period_end"], true);

    // International Stripe webhook for AI credits + S3 Edge pack.
    let ai_order = app
        .post("/api/v1/billing/checkout")
        .header("authorization", format!("Bearer {token}"))
        .json(json!({
            "offer_sku": "ai_credits_500_intl",
            "market": "international",
            "distribution_channel": "web_direct",
            "payment_rail": "stripe_checkout",
            "idempotency_key": "idem-intl-ai-1",
        }))
        .await;
    ai_order.assert_created();
    let ai_order_id: i64 = ai_order.json()["order_id"].as_str().unwrap().parse().unwrap();
    let ai_body = serde_json::to_vec(&json!({
        "event_id": "evt_stripe_ai_1",
        "event_type": "checkout.session.completed",
        "order_id": ai_order_id,
        "provider_reference": "cs_test_1",
        "amount_minor": 299,
        "currency": "USD"
    }))?;
    let ai_sig = sign_hmac_hex(TEST_STRIPE_SECRET, &ai_body);
    app.post("/api/webhooks/billing/stripe_checkout")
        .header("content-type", "application/json")
        .header("x-roxifile-billing-signature", ai_sig)
        .body(ai_body)
        .await
        .assert_ok();

    let bal1 = consume_ai_credits(user_id, 200, "ai-job-1", "OCR indexing").await?;
    assert_eq!(bal1, 300);
    // Idempotent credit consumption replay does not double-charge.
    let bal_replay = consume_ai_credits(user_id, 200, "ai-job-1", "OCR indexing").await?;
    assert_eq!(bal_replay, 300);
    // Over-spend fails closed with 402.
    let err = consume_ai_credits(user_id, 900, "ai-job-over", "Overspend")
        .await
        .unwrap_err();
    assert!(err.to_string().contains("Insufficient AI credits"));

    // Verify account export includes sanitized billing summary & Workspaces rate-limit mapping.
    let export = app.get("/account/data-export").acting_as(&user).await;
    export.assert_ok();
    assert_eq!(export.json()["billing"]["plan_tier"], "plus_pro");
    assert_eq!(export.json()["billing"]["ai_credits_balance"], 300);

    let ws_limits = app::domains::identity::EffectiveUserLimits {
        plan_id: None,
        plan_slug: "workspaces".to_owned(),
        plan_name: "Workspaces".to_owned(),
        max_telegram_connections: 10,
        max_drives_per_connection: 30,
        max_channel_drives: 20,
        max_bot_connections: 5,
        max_concurrent_uploads: 20,
        has_overrides: false,
    };
    assert_eq!(api_rate_limit_for_plan(&ws_limits), 240);

    // Backdating subscription expiry downgrades effective tier and clears users.plan_id while preserving credits and ROXI-TRUST.14 invariants.
    db::query!(
        "UPDATE billing_subscriptions
         SET current_period_end = clock_timestamp() - interval '1 hour'
         WHERE user_id = {user_id} AND status = 'active'"
    )
    .update()
    .await?;
    let after_exp = app
        .get("/api/v1/billing/entitlements")
        .header("authorization", format!("Bearer {token}"))
        .await;
    after_exp.assert_ok();
    assert_eq!(after_exp.json()["effective_tier"], "free");
    assert_eq!(after_exp.json()["capabilities"]["ai_credits_balance"], 300);
    assert_eq!(
        after_exp.json()["capabilities"]["zero_privacy_penalty_guaranteed"],
        true
    );
    let cleared_plan = db::query!("SELECT plan_id FROM users WHERE id = {user_id}")
        .scalar::<Option<i64>>()
        .await?
        .flatten();
    assert_eq!(cleared_plan, None);

    Ok(())
}

#[laravel::test(app = configured_billing_app)]
async fn store_iap_receipt_replay_protection_admin_grants_and_account_delete(app: Application) -> laravel::Result<()> {
    let admin = User::factory().create().await?;
    let peer_admin = User::factory().create().await?;
    let alice = User::factory().create().await?;
    let bob = User::factory().create().await?;
    let admin_id = i64::try_from(admin.id)?;
    let peer_id = i64::try_from(peer_admin.id)?;
    let alice_id = i64::try_from(alice.id)?;

    db::query!("INSERT INTO account_administrators (user_id) VALUES ({admin_id}), ({peer_id}) ON CONFLICT DO NOTHING")
        .insert()
        .await?;

    let alice_token = create_billing_token(&app, &alice, &["billing:read", "billing:write"]).await?;
    let bob_token = create_billing_token(&app, &bob, &["billing:read", "billing:write"]).await?;

    let sig_payload = "google_play_billing|workspaces_monthly_intl|gp-tx-100|gp-tok-xyz";
    let valid_sig = sign_hmac_hex(TEST_IAP_SECRET, sig_payload.as_bytes());

    // Invalid IAP signature -> 401.
    app.post("/api/v1/billing/iap/verify")
        .header("authorization", format!("Bearer {alice_token}"))
        .json(json!({
            "offer_sku": "workspaces_monthly_intl",
            "market": "international",
            "distribution_channel": "google_play",
            "payment_rail": "google_play_billing",
            "transaction_id": "gp-tx-100",
            "purchase_token": "gp-tok-xyz",
            "signature_hex": "001122",
            "seat_count": 8
        }))
        .await
        .assert_status(401);

    // Valid IAP receipt activates Workspaces with 8 seats.
    let verified = app
        .post("/api/v1/billing/iap/verify")
        .header("authorization", format!("Bearer {alice_token}"))
        .json(json!({
            "offer_sku": "workspaces_monthly_intl",
            "market": "international",
            "distribution_channel": "google_play",
            "payment_rail": "google_play_billing",
            "transaction_id": "gp-tx-100",
            "purchase_token": "gp-tok-xyz",
            "signature_hex": valid_sig,
            "seat_count": 8
        }))
        .await;
    verified.assert_created();
    assert_eq!(verified.json()["entitlements"]["effective_tier"], "workspaces");
    assert_eq!(verified.json()["entitlements"]["limits"]["plan_slug"], "workspaces");
    assert_eq!(
        verified.json()["entitlements"]["capabilities"]["workspace_seat_limit"],
        8
    );

    // Same user replay -> 200 idempotent.
    let replay = app
        .post("/api/v1/billing/iap/verify")
        .header("authorization", format!("Bearer {alice_token}"))
        .json(json!({
            "offer_sku": "workspaces_monthly_intl",
            "market": "international",
            "distribution_channel": "google_play",
            "payment_rail": "google_play_billing",
            "transaction_id": "gp-tx-100",
            "purchase_token": "gp-tok-xyz",
            "signature_hex": valid_sig,
            "seat_count": 8
        }))
        .await;
    replay.assert_ok();
    assert_eq!(replay.json()["idempotent_replay"], true);

    // Different user replay -> 409 conflict.
    app.post("/api/v1/billing/iap/verify")
        .header("authorization", format!("Bearer {bob_token}"))
        .json(json!({
            "offer_sku": "workspaces_monthly_intl",
            "market": "international",
            "distribution_channel": "google_play",
            "payment_rail": "google_play_billing",
            "transaction_id": "gp-tx-100",
            "purchase_token": "gp-tok-xyz",
            "signature_hex": valid_sig,
            "seat_count": 8
        }))
        .await
        .assert_status(409);

    // Admin grant enforces password and peer-admin protection.
    app.post(format!("/admin/users/{peer_id}/entitlements"))
        .acting_as(&admin)
        .json(json!({
            "ai_credits_delta": 100,
            "reason": "peer test",
            "password": "password"
        }))
        .await
        .assert_status(403);

    app.post(format!("/admin/users/{alice_id}/entitlements"))
        .acting_as(&admin)
        .json(json!({
            "edge_storage_bytes": 53687091200_i64,
            "ai_credits_delta": 250,
            "reason": "beta partner grant",
            "password": "wrong-password"
        }))
        .await
        .assert_status(403);

    let granted = app
        .post(format!("/admin/users/{alice_id}/entitlements"))
        .acting_as(&admin)
        .json(json!({
            "edge_storage_bytes": 53687091200_i64,
            "ai_credits_delta": 250,
            "reason": "beta partner grant",
            "password": "password"
        }))
        .await;
    granted.assert_ok();
    assert_eq!(granted.json()["capabilities"]["ai_credits_balance"], 250);
    assert_eq!(
        granted.json()["capabilities"]["s3_edge_storage_bytes"],
        107374182400_i64
    );

    // Hard delete cleans all billing tables cleanly.
    app.delete("/account")
        .acting_as(&alice)
        .json(json!({ "password": "password", "confirmation": "DELETE" }))
        .await
        .assert_ok();

    let remaining = db::query!(
        "SELECT (SELECT count(*) FROM billing_subscriptions WHERE user_id = {alice_id})
              + (SELECT count(*) FROM billing_checkout_orders WHERE user_id = {alice_id})
              + (SELECT count(*) FROM billing_entitlement_addons WHERE user_id = {alice_id})
              + (SELECT count(*) FROM billing_ai_credit_ledger WHERE user_id = {alice_id})"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(-1);
    assert_eq!(remaining, 0);

    Ok(())
}
