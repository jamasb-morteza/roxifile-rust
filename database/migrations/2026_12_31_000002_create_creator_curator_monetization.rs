use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("media_playlists", |table| {
            table.boolean("subscriber_only").default(false);
        })
        .await?;

    tx.schema()
        .create("media_curator_profiles", |table| {
            table.id();
            table.big_integer("user_id").unique();
            table.string("handle").length(48).unique();
            table.string("display_name").length(120);
            table.string("bio").length(500).default("");
            table.string("verification_status").length(24).default("unverified");
            table.big_integer("verified_by_user_id").nullable();
            table.timestamp_tz("verified_at").precision(6).nullable();
            table.boolean("accepts_fan_support").default(false);
            table.string("default_market").length(24).default("international");
            table.string("support_currency").length(8).default("USD");
            table.big_integer("suggested_tip_minor").default(0);
            table.big_integer("subscriber_monthly_minor").nullable();
            table.timestamp_tz("original_content_attested_at").precision(6).nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table
                .index(["verification_status", "accepts_fan_support", "id"])
                .name("media_curator_profiles_status_idx");
            table
                .foreign("user_id")
                .references("users", "id")
                .name("media_curator_profiles_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("verified_by_user_id")
                .references("users", "id")
                .name("media_curator_profiles_verified_by_user_id_fkey")
                .null_on_delete();
            table.check(
                "media_curator_profiles_status_check",
                db::raw!("verification_status IN ('unverified', 'pending', 'verified', 'suspended')"),
            );
            table.check(
                "media_curator_profiles_market_check",
                db::raw!("default_market IN ('iran', 'international')"),
            );
            table.check(
                "media_curator_profiles_currency_check",
                db::raw!("support_currency IN ('IRR', 'USD', 'EUR')"),
            );
            table.check(
                "media_curator_profiles_suggested_tip_check",
                db::raw!("suggested_tip_minor >= 0"),
            );
            table.check(
                "media_curator_profiles_sub_price_check",
                db::raw!("subscriber_monthly_minor IS NULL OR subscriber_monthly_minor >= 0"),
            );
        })
        .await?;

    tx.schema()
        .create("media_curator_supports", |table| {
            table.id();
            table.big_integer("curator_profile_id");
            table.big_integer("supporter_user_id");
            table.string("support_kind").length(24);
            table.string("status").length(24);
            table.string("market").length(24);
            table.string("payment_rail").length(32);
            table.string("currency").length(8);
            table.big_integer("gross_amount_minor");
            table.integer("platform_fee_bps");
            table.big_integer("platform_fee_minor");
            table.big_integer("creator_net_minor");
            table.string("idempotency_key").length(128);
            table.string("message").length(280).default("");
            table.string("provider_reference").length(128).nullable();
            table.timestamp_tz("expires_at").precision(6).nullable();
            table.timestamp_tz("completed_at").precision(6).nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table
                .unique(["supporter_user_id", "idempotency_key"])
                .name("media_curator_supports_supporter_idem_uq");
            table
                .index(["curator_profile_id", "status", "id"])
                .name("media_curator_supports_curator_status_idx");
            table
                .index(["supporter_user_id", "curator_profile_id", "status"])
                .name("media_curator_supports_supporter_curator_idx");
            table
                .foreign("curator_profile_id")
                .references("media_curator_profiles", "id")
                .name("media_curator_supports_curator_profile_id_fkey")
                .cascade_on_delete();
            table
                .foreign("supporter_user_id")
                .references("users", "id")
                .name("media_curator_supports_supporter_user_id_fkey")
                .cascade_on_delete();
            table.check(
                "media_curator_supports_kind_check",
                db::raw!("support_kind IN ('tip', 'monthly_subscription')"),
            );
            table.check(
                "media_curator_supports_status_check",
                db::raw!("status IN ('pending', 'completed', 'active', 'canceled', 'refunded')"),
            );
            table.check(
                "media_curator_supports_market_check",
                db::raw!("market IN ('iran', 'international')"),
            );
            table.check(
                "media_curator_supports_rail_check",
                db::raw!("payment_rail IN ('zarinpal', 'idpay', 'stripe_checkout', 'paddle_web', 'google_play_billing', 'apple_app_store_iap', 'cafe_bazaar_iap', 'myket_iap', 'admin_grant')"),
            );
            table.check(
                "media_curator_supports_currency_check",
                db::raw!("currency IN ('IRR', 'USD', 'EUR')"),
            );
            table.check(
                "media_curator_supports_gross_check",
                db::raw!("gross_amount_minor >= 0"),
            );
            table.check(
                "media_curator_supports_fee_bps_check",
                db::raw!("platform_fee_bps BETWEEN 0 AND 5000"),
            );
            table.check(
                "media_curator_supports_fee_check",
                db::raw!("platform_fee_minor >= 0"),
            );
            table.check(
                "media_curator_supports_net_check",
                db::raw!("creator_net_minor >= 0"),
            );
        })
        .await?;

    tx.schema()
        .create("sharing_creator_offers", |table| {
            table.id();
            table.big_integer("owner_id");
            table.big_integer("share_link_id").unique();
            table.string("offer_kind").length(24);
            table.string("slug").length(80).unique();
            table.string("title").length(160);
            table.string("description").length(1000).default("");
            table.string("market").length(24);
            table.string("currency").length(8);
            table.big_integer("price_minor");
            table.integer("platform_fee_bps");
            table.boolean("original_content_attested").default(true);
            table.timestamp_tz("original_content_attested_at").precision(6);
            table.boolean("active").default(true);
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table
                .index(["owner_id", "active", "id"])
                .name("sharing_creator_offers_owner_active_idx");
            table
                .foreign("owner_id")
                .references("users", "id")
                .name("sharing_creator_offers_owner_id_fkey")
                .cascade_on_delete();
            table
                .foreign("share_link_id")
                .references("sharing_links", "id")
                .name("sharing_creator_offers_share_link_id_fkey")
                .cascade_on_delete();
            table.check(
                "sharing_creator_offers_kind_check",
                db::raw!("offer_kind IN ('paywalled_share', 'creator_file_pack')"),
            );
            table.check(
                "sharing_creator_offers_market_check",
                db::raw!("market IN ('iran', 'international')"),
            );
            table.check(
                "sharing_creator_offers_currency_check",
                db::raw!("currency IN ('IRR', 'USD', 'EUR')"),
            );
            table.check("sharing_creator_offers_price_check", db::raw!("price_minor > 0"));
            table.check(
                "sharing_creator_offers_fee_bps_check",
                db::raw!("platform_fee_bps BETWEEN 0 AND 5000"),
            );
            table.check(
                "sharing_creator_offers_attested_check",
                db::raw!("original_content_attested = true"),
            );
        })
        .await?;

    tx.schema()
        .create("sharing_creator_purchases", |table| {
            table.id();
            table.big_integer("offer_id");
            table.big_integer("buyer_user_id");
            table.string("status").length(24);
            table.string("market").length(24);
            table.string("payment_rail").length(32);
            table.string("currency").length(8);
            table.big_integer("gross_amount_minor");
            table.integer("platform_fee_bps");
            table.big_integer("platform_fee_minor");
            table.big_integer("creator_net_minor");
            table.string("idempotency_key").length(128);
            table.string("provider_reference").length(128).nullable();
            table.timestamp_tz("completed_at").precision(6).nullable();
            table
                .timestamp_tz("created_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .precision(6)
                .default(db::raw!("clock_timestamp()"));

            table
                .unique(["buyer_user_id", "idempotency_key"])
                .name("sharing_creator_purchases_buyer_idem_uq");
            table
                .index(["offer_id", "status", "id"])
                .name("sharing_creator_purchases_offer_status_idx");
            table
                .index(["buyer_user_id", "status", "id"])
                .name("sharing_creator_purchases_buyer_status_idx");
            table
                .foreign("offer_id")
                .references("sharing_creator_offers", "id")
                .name("sharing_creator_purchases_offer_id_fkey")
                .cascade_on_delete();
            table
                .foreign("buyer_user_id")
                .references("users", "id")
                .name("sharing_creator_purchases_buyer_user_id_fkey")
                .cascade_on_delete();
            table.check(
                "sharing_creator_purchases_status_check",
                db::raw!("status IN ('pending', 'completed', 'refunded')"),
            );
            table.check(
                "sharing_creator_purchases_market_check",
                db::raw!("market IN ('iran', 'international')"),
            );
            table.check(
                "sharing_creator_purchases_rail_check",
                db::raw!("payment_rail IN ('zarinpal', 'idpay', 'stripe_checkout', 'paddle_web', 'google_play_billing', 'apple_app_store_iap', 'cafe_bazaar_iap', 'myket_iap', 'admin_grant')"),
            );
            table.check(
                "sharing_creator_purchases_currency_check",
                db::raw!("currency IN ('IRR', 'USD', 'EUR')"),
            );
            table.check(
                "sharing_creator_purchases_gross_check",
                db::raw!("gross_amount_minor >= 0"),
            );
            table.check(
                "sharing_creator_purchases_fee_bps_check",
                db::raw!("platform_fee_bps BETWEEN 0 AND 5000"),
            );
            table.check(
                "sharing_creator_purchases_fee_check",
                db::raw!("platform_fee_minor >= 0"),
            );
            table.check(
                "sharing_creator_purchases_net_check",
                db::raw!("creator_net_minor >= 0"),
            );
        })
        .await?;

    tx.query(
        "CREATE UNIQUE INDEX sharing_creator_purchases_offer_buyer_completed_uidx
         ON sharing_creator_purchases (offer_id, buyer_user_id)
         WHERE status = 'completed'",
    )
    .statement()
    .await?;

    Ok(())
}
