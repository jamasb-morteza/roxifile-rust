use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("managed_telegram_outbox_events", |table| {
            table.id();
            table.text("event_key");
            table.text("event_type");
            table.big_integer("user_id");
            table.big_integer("managed_account_id").nullable();
            table.big_integer("drive_id").nullable();
            table.big_integer("resource_id");
            table.text("payload_json");
            table.text("state").default("pending");
            table.small_integer("attempts").default(0);
            table
                .timestamp_tz("available_at")
                .default(db::raw!("clock_timestamp()"));
            table.timestamp_tz("processed_at").nullable();
            table.text("last_error").nullable();
            table.boolean("audit_done").default(false);
            table.boolean("cache_done").default(false);
            table.boolean("broadcast_done").default(false);
            table.boolean("webhooks_done").default(false);
            table
                .timestamp_tz("created_at")
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .default(db::raw!("clock_timestamp()"));

            table
                .unique("event_key")
                .name("managed_telegram_outbox_events_event_key_unique");
            table.check(
                "managed_telegram_outbox_events_type_check",
                db::raw!(
                    "event_type IN ('pairing_observed','drive_activated','access_revoked','inbox_imported','transfer_verified')"
                ),
            );
            table.check(
                "managed_telegram_outbox_events_payload_check",
                db::raw!("octet_length(payload_json) <= 2048"),
            );
            table.check(
                "managed_telegram_outbox_events_state_check",
                db::raw!("state IN ('pending','processed','failed')"),
            );
            table.check(
                "managed_telegram_outbox_events_attempts_check",
                db::raw!("attempts >= 0"),
            );
            table
                .foreign("user_id")
                .references("users", "id")
                .name("managed_telegram_outbox_events_user_id_fkey")
                .cascade_on_delete();
            table
                .foreign("managed_account_id")
                .references("managed_telegram_accounts", "id")
                .name("managed_telegram_outbox_events_account_id_fkey")
                .null_on_delete();
            table
                .foreign("drive_id")
                .references("managed_telegram_drives", "id")
                .name("managed_telegram_outbox_events_drive_id_fkey")
                .null_on_delete();
        })
        .await?;

    tx.query(
        "CREATE INDEX managed_telegram_outbox_due_idx
         ON managed_telegram_outbox_events (available_at, id)
         WHERE state = 'pending'",
    )
    .statement()
    .await?;

    tx.schema()
        .create("managed_telegram_reconciliation_runs", |table| {
            table.id();
            table.big_integer("triggered_by_user_id").nullable();
            table.integer("accounts_checked").default(0);
            table.integer("drives_checked").default(0);
            table.integer("stale_workspace_grants_revoked").default(0);
            table.integer("expired_challenges_swept").default(0);
            table.integer("permission_lost_drives").default(0);
            table.integer("quota_drift_accounts").default(0);
            table.integer("alerts_raised").default(0);
            table.text("summary_json");
            table
                .timestamp_tz("created_at")
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "managed_telegram_reconciliation_runs_summary_check",
                db::raw!("octet_length(summary_json) <= 16384"),
            );
            table
                .foreign("triggered_by_user_id")
                .references("users", "id")
                .name("managed_telegram_reconciliation_runs_user_id_fkey")
                .null_on_delete();
            table
                .index("created_at")
                .name("managed_telegram_reconciliation_runs_created_idx");
        })
        .await?;

    tx.schema()
        .create("managed_telegram_operational_alerts", |table| {
            table.id();
            table.big_integer("managed_account_id");
            table.big_integer("owner_user_id");
            table.text("alert_key");
            table.text("severity");
            table.text("category");
            table.text("message");
            table.text("state").default("open");
            table.timestamp_tz("notified_at").nullable();
            table.timestamp_tz("acknowledged_at").nullable();
            table.timestamp_tz("resolved_at").nullable();
            table
                .timestamp_tz("created_at")
                .default(db::raw!("clock_timestamp()"));
            table
                .timestamp_tz("updated_at")
                .default(db::raw!("clock_timestamp()"));

            table.check(
                "managed_telegram_alerts_severity_check",
                db::raw!("severity IN ('info','warning','critical')"),
            );
            table.check(
                "managed_telegram_alerts_category_check",
                db::raw!("category IN ('capacity','health','permissions','reconciliation','hooks')"),
            );
            table.check(
                "managed_telegram_alerts_message_check",
                db::raw!("char_length(message) BETWEEN 1 AND 255"),
            );
            table.check(
                "managed_telegram_alerts_state_check",
                db::raw!("state IN ('open','acknowledged','resolved')"),
            );
            table
                .foreign("managed_account_id")
                .references("managed_telegram_accounts", "id")
                .name("managed_telegram_alerts_account_id_fkey")
                .cascade_on_delete();
            table
                .foreign("owner_user_id")
                .references("users", "id")
                .name("managed_telegram_alerts_owner_id_fkey")
                .cascade_on_delete();
            table
                .index(["owner_user_id", "state"])
                .name("managed_telegram_alerts_owner_state_idx");
        })
        .await?;

    tx.query(
        "CREATE UNIQUE INDEX managed_telegram_alerts_open_key_idx
         ON managed_telegram_operational_alerts (alert_key)
         WHERE state IN ('open','acknowledged')",
    )
    .statement()
    .await?;

    Ok(())
}
