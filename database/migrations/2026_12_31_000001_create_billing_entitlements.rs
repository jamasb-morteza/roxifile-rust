use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("billing_catalog_offers", |table| {
            table.id();
            table.string("sku").length(80).unique();
            table.string("kind").length(32);
            table.string("plan_tier").length(32).nullable();
            table.string("billing_period").length(24);
            table.string("market").length(24);
            table.string("currency").length(8);
            table.big_integer("unit_amount_minor");
            table.big_integer("edge_storage_bytes").default(0);
            table.big_integer("ai_credits_grant").default(0);
            table.integer("seats_included").default(1);
            table.boolean("active").default(true);
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.index(["market", "active", "id"]).name("billing_catalog_offers_market_idx");
            table.check(
                "billing_catalog_offers_kind_check",
                db::raw!("kind IN ('plan_subscription', 's3_edge_pack', 'ai_credit_pack')"),
            );
            table.check(
                "billing_catalog_offers_plan_tier_check",
                db::raw!("plan_tier IS NULL OR plan_tier IN ('free', 'plus_pro', 'workspaces')"),
            );
            table.check(
                "billing_catalog_offers_period_check",
                db::raw!("billing_period IN ('monthly', 'yearly', 'one_time')"),
            );
            table.check(
                "billing_catalog_offers_market_check",
                db::raw!("market IN ('iran', 'international')"),
            );
            table.check(
                "billing_catalog_offers_currency_check",
                db::raw!("currency IN ('IRR', 'USD', 'EUR')"),
            );
            table.check("billing_catalog_offers_amount_check", db::raw!("unit_amount_minor >= 0"));
            table.check("billing_catalog_offers_edge_check", db::raw!("edge_storage_bytes >= 0"));
            table.check("billing_catalog_offers_credits_check", db::raw!("ai_credits_grant >= 0"));
            table.check(
                "billing_catalog_offers_seats_check",
                db::raw!("seats_included BETWEEN 1 AND 500"),
            );
        })
        .await?;

    tx.schema()
        .create("billing_subscriptions", |table| {
            table.id();
            table.big_integer("user_id");
            table.string("plan_tier").length(32);
            table.string("status").length(24);
            table.string("market").length(24);
            table.string("distribution_channel").length(32);
            table.string("payment_rail").length(32);
            table.string("billing_period").length(24);
            table.integer("seat_count").default(1);
            table.string("external_subscription_id").length(128).nullable();
            table
                .timestamp_tz("current_period_start")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table.timestamp_tz("current_period_end").precision(6).nullable();
            table.boolean("cancel_at_period_end").default(false);
            table.timestamp_tz("canceled_at").precision(6).nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.index(["user_id", "status"]).name("billing_subscriptions_user_status_idx");
            table
                .foreign("user_id")
                .references("users", "id")
                .name("billing_subscriptions_user_id_fkey")
                .cascade_on_delete();
            table.check(
                "billing_subscriptions_tier_check",
                db::raw!("plan_tier IN ('free', 'plus_pro', 'workspaces')"),
            );
            table.check(
                "billing_subscriptions_status_check",
                db::raw!("status IN ('active', 'trialing', 'past_due', 'grace_period', 'canceled', 'expired')"),
            );
            table.check(
                "billing_subscriptions_market_check",
                db::raw!("market IN ('iran', 'international')"),
            );
            table.check(
                "billing_subscriptions_channel_check",
                db::raw!("distribution_channel IN ('web_direct', 'android_direct_apk', 'google_play', 'apple_app_store')"),
            );
            table.check(
                "billing_subscriptions_rail_check",
                db::raw!("payment_rail IN ('zarinpal', 'idpay', 'stripe_checkout', 'paddle_web', 'google_play_billing', 'apple_app_store_iap', 'cafe_bazaar_iap', 'myket_iap', 'admin_grant')"),
            );
            table.check(
                "billing_subscriptions_period_check",
                db::raw!("billing_period IN ('monthly', 'yearly', 'one_time')"),
            );
            table.check("billing_subscriptions_seats_check", db::raw!("seat_count BETWEEN 1 AND 500"));
        })
        .await?;

    tx.query(
        "CREATE UNIQUE INDEX billing_subscriptions_one_live_per_user_uq
         ON billing_subscriptions (user_id)
         WHERE status IN ('active', 'trialing', 'past_due', 'grace_period')",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE UNIQUE INDEX billing_subscriptions_rail_ext_uq
         ON billing_subscriptions (payment_rail, external_subscription_id)
         WHERE external_subscription_id IS NOT NULL",
    )
    .statement()
    .await?;

    tx.schema()
        .create("billing_checkout_orders", |table| {
            table.id();
            table.big_integer("user_id");
            table.string("offer_sku").length(80);
            table.string("idempotency_key").length(128);
            table.string("market").length(24);
            table.string("distribution_channel").length(32);
            table.string("payment_rail").length(32);
            table.string("currency").length(8);
            table.big_integer("amount_minor");
            table.integer("seat_count").default(1);
            table.string("status").length(24);
            table.string("provider_reference").length(160).nullable();
            table.string("checkout_url").length(1024).nullable();
            table.string("receipt_sha256").length(64).nullable();
            table.jsonb("metadata_json").default(db::raw!("'{{}}'::jsonb"));
            table.timestamp_tz("completed_at").precision(6).nullable();
            table.timestamp_tz("expires_at").precision(6).nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table
                .unique(["user_id", "idempotency_key"])
                .name("billing_checkout_orders_user_idem_uq");
            table.index(["user_id", "status", "id"]).name("billing_checkout_orders_user_status_idx");
            table
                .foreign("user_id")
                .references("users", "id")
                .name("billing_checkout_orders_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("offer_sku")
                .references("billing_catalog_offers", "sku")
                .name("billing_checkout_orders_offer_sku_fkey")
                .restrict_on_delete();
            table.check(
                "billing_checkout_orders_market_check",
                db::raw!("market IN ('iran', 'international')"),
            );
            table.check(
                "billing_checkout_orders_channel_check",
                db::raw!("distribution_channel IN ('web_direct', 'android_direct_apk', 'google_play', 'apple_app_store')"),
            );
            table.check(
                "billing_checkout_orders_rail_check",
                db::raw!("payment_rail IN ('zarinpal', 'idpay', 'stripe_checkout', 'paddle_web', 'google_play_billing', 'apple_app_store_iap', 'cafe_bazaar_iap', 'myket_iap', 'admin_grant')"),
            );
            table.check(
                "billing_checkout_orders_currency_check",
                db::raw!("currency IN ('IRR', 'USD', 'EUR')"),
            );
            table.check("billing_checkout_orders_amount_check", db::raw!("amount_minor >= 0"));
            table.check("billing_checkout_orders_seats_check", db::raw!("seat_count BETWEEN 1 AND 500"));
            table.check(
                "billing_checkout_orders_status_check",
                db::raw!("status IN ('pending', 'completed', 'failed', 'expired', 'refunded')"),
            );
            table.check(
                "billing_checkout_orders_receipt_sha_check",
                db::raw!("receipt_sha256 IS NULL OR receipt_sha256 ~ '^[0-9a-f]{{64}}$'"),
            );
        })
        .await?;

    tx.query(
        "CREATE UNIQUE INDEX billing_checkout_orders_rail_ref_uq
         ON billing_checkout_orders (payment_rail, provider_reference)
         WHERE provider_reference IS NOT NULL",
    )
    .statement()
    .await?;

    tx.query(
        "CREATE UNIQUE INDEX billing_checkout_orders_rail_receipt_uq
         ON billing_checkout_orders (payment_rail, receipt_sha256)
         WHERE receipt_sha256 IS NOT NULL",
    )
    .statement()
    .await?;

    tx.schema()
        .create("billing_entitlement_addons", |table| {
            table.id();
            table.big_integer("user_id");
            table.big_integer("order_id").nullable();
            table.string("addon_sku").length(80);
            table.string("addon_kind").length(32);
            table.big_integer("edge_storage_bytes");
            table.string("status").length(24);
            table
                .timestamp_tz("starts_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table.timestamp_tz("expires_at").precision(6).nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table.index(["user_id", "status"]).name("billing_entitlement_addons_user_status_idx");
            table
                .foreign("user_id")
                .references("users", "id")
                .name("billing_entitlement_addons_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("order_id")
                .references("billing_checkout_orders", "id")
                .name("billing_entitlement_addons_order_id_fkey")
                .null_on_delete();
            table.check("billing_entitlement_addons_kind_check", db::raw!("addon_kind IN ('s3_edge_pack')"));
            table.check("billing_entitlement_addons_edge_check", db::raw!("edge_storage_bytes > 0"));
            table.check(
                "billing_entitlement_addons_status_check",
                db::raw!("status IN ('active', 'expired', 'revoked')"),
            );
        })
        .await?;

    tx.schema()
        .create("billing_ai_credit_ledger", |table| {
            table.id();
            table.big_integer("user_id");
            table.big_integer("order_id").nullable();
            table.string("entry_kind").length(24);
            table.big_integer("delta_credits");
            table.big_integer("balance_after");
            table.string("idempotency_key").length(128);
            table.string("reason").length(255);
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table
                .unique(["user_id", "idempotency_key"])
                .name("billing_ai_credit_ledger_user_idem_uq");
            table.index(["user_id", "id"]).name("billing_ai_credit_ledger_user_id_idx");
            table
                .foreign("user_id")
                .references("users", "id")
                .name("billing_ai_credit_ledger_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("order_id")
                .references("billing_checkout_orders", "id")
                .name("billing_ai_credit_ledger_order_id_fkey")
                .null_on_delete();
            table.check(
                "billing_ai_credit_ledger_kind_check",
                db::raw!("entry_kind IN ('grant', 'purchase', 'consume', 'refund', 'adjustment', 'expire')"),
            );
            table.check("billing_ai_credit_ledger_delta_check", db::raw!("delta_credits <> 0"));
            table.check("billing_ai_credit_ledger_balance_check", db::raw!("balance_after >= 0"));
        })
        .await?;

    tx.schema()
        .create("billing_webhook_events", |table| {
            table.id();
            table.string("payment_rail").length(32);
            table.string("external_event_id").length(160);
            table.string("event_type").length(64);
            table.string("payload_sha256").length(64);
            table.boolean("signature_verified").default(false);
            table
                .timestamp_tz("processed_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table
                .unique(["payment_rail", "external_event_id"])
                .name("billing_webhook_events_rail_event_uq");
            table.check(
                "billing_webhook_events_rail_check",
                db::raw!("payment_rail IN ('zarinpal', 'idpay', 'stripe_checkout', 'paddle_web')"),
            );
            table.check(
                "billing_webhook_events_payload_sha_check",
                db::raw!("payload_sha256 ~ '^[0-9a-f]{{64}}$'"),
            );
        })
        .await?;

    tx.query(
        "INSERT INTO user_plans
         (slug, name, description, is_default, max_telegram_connections, max_drives_per_connection, max_channel_drives, max_bot_connections, max_concurrent_uploads)
         VALUES
         ('workspaces', 'Workspaces', 'Team and family collaboration tier with RBAC, delegated uploads, and higher concurrency.', FALSE, 10, 30, 20, 5, 20)
         ON CONFLICT (slug) DO NOTHING",
    )
    .statement()
    .await?;

    // Placeholder launch pricing in integer minor units (IRR rials for Iran, USD cents for International).
    tx.query(
        "INSERT INTO billing_catalog_offers
         (sku, kind, plan_tier, billing_period, market, currency, unit_amount_minor, edge_storage_bytes, ai_credits_grant, seats_included, active)
         VALUES
         ('plus_pro_monthly_iran', 'plan_subscription', 'plus_pro', 'monthly', 'iran', 'IRR', 1990000, 10737418240, 0, 1, TRUE),
         ('plus_pro_yearly_iran', 'plan_subscription', 'plus_pro', 'yearly', 'iran', 'IRR', 19900000, 10737418240, 0, 1, TRUE),
         ('workspaces_monthly_iran', 'plan_subscription', 'workspaces', 'monthly', 'iran', 'IRR', 7900000, 53687091200, 0, 5, TRUE),
         ('workspaces_yearly_iran', 'plan_subscription', 'workspaces', 'yearly', 'iran', 'IRR', 79000000, 53687091200, 0, 5, TRUE),
         ('s3_edge_50gb_iran', 's3_edge_pack', NULL, 'monthly', 'iran', 'IRR', 1490000, 53687091200, 0, 1, TRUE),
         ('s3_edge_250gb_iran', 's3_edge_pack', NULL, 'monthly', 'iran', 'IRR', 4990000, 268435456000, 0, 1, TRUE),
         ('s3_edge_1tb_iran', 's3_edge_pack', NULL, 'monthly', 'iran', 'IRR', 14900000, 1099511627776, 0, 1, TRUE),
         ('ai_credits_500_iran', 'ai_credit_pack', NULL, 'one_time', 'iran', 'IRR', 990000, 0, 500, 1, TRUE),
         ('ai_credits_2500_iran', 'ai_credit_pack', NULL, 'one_time', 'iran', 'IRR', 3990000, 0, 2500, 1, TRUE),
         ('ai_credits_10000_iran', 'ai_credit_pack', NULL, 'one_time', 'iran', 'IRR', 12900000, 0, 10000, 1, TRUE),
         ('plus_pro_monthly_intl', 'plan_subscription', 'plus_pro', 'monthly', 'international', 'USD', 499, 10737418240, 0, 1, TRUE),
         ('plus_pro_yearly_intl', 'plan_subscription', 'plus_pro', 'yearly', 'international', 'USD', 4900, 10737418240, 0, 1, TRUE),
         ('workspaces_monthly_intl', 'plan_subscription', 'workspaces', 'monthly', 'international', 'USD', 1900, 53687091200, 0, 5, TRUE),
         ('workspaces_yearly_intl', 'plan_subscription', 'workspaces', 'yearly', 'international', 'USD', 19000, 53687091200, 0, 5, TRUE),
         ('s3_edge_50gb_intl', 's3_edge_pack', NULL, 'monthly', 'international', 'USD', 299, 53687091200, 0, 1, TRUE),
         ('s3_edge_250gb_intl', 's3_edge_pack', NULL, 'monthly', 'international', 'USD', 999, 268435456000, 0, 1, TRUE),
         ('s3_edge_1tb_intl', 's3_edge_pack', NULL, 'monthly', 'international', 'USD', 2900, 1099511627776, 0, 1, TRUE),
         ('ai_credits_500_intl', 'ai_credit_pack', NULL, 'one_time', 'international', 'USD', 299, 0, 500, 1, TRUE),
         ('ai_credits_2500_intl', 'ai_credit_pack', NULL, 'one_time', 'international', 'USD', 1199, 0, 2500, 1, TRUE),
         ('ai_credits_10000_intl', 'ai_credit_pack', NULL, 'one_time', 'international', 'USD', 3900, 0, 10000, 1, TRUE)
         ON CONFLICT (sku) DO NOTHING",
    )
    .statement()
    .await?;

    Ok(())
}
