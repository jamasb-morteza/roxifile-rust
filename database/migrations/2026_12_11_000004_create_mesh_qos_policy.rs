use laravel::db::{self, Transaction};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("mesh_qos_policy", |table| {
            table.small_integer("id").primary();
            table.big_integer("revision").default(1);
            table.big_integer("global_limit").default(16);
            table.big_integer("account_limit").default(4);
            table.big_integer("direction_limit").default(1);
            table.big_integer("peer_limit").default(1);
            table.big_integer("free_reserve_mib").default(64);
            table.check("mesh_qos_policy_id_check", db::raw!("id = 1"));
            table.check("mesh_qos_policy_revision_check", db::raw!("revision > 0"));
            table.check(
                "mesh_qos_policy_global_limit_check",
                db::raw!("global_limit BETWEEN 1 AND 256"),
            );
            table.check(
                "mesh_qos_policy_account_limit_check",
                db::raw!("account_limit BETWEEN 1 AND global_limit"),
            );
            table.check(
                "mesh_qos_policy_direction_limit_check",
                db::raw!("direction_limit BETWEEN 1 AND account_limit"),
            );
            table.check(
                "mesh_qos_policy_peer_limit_check",
                db::raw!("peer_limit BETWEEN 1 AND account_limit"),
            );
            table.check(
                "mesh_qos_policy_free_reserve_mib_check",
                db::raw!("free_reserve_mib BETWEEN 64 AND 1048576"),
            );
        })
        .await?;

    tx.query("INSERT INTO mesh_qos_policy (id) VALUES (1)")
        .statement()
        .await?;

    Ok(())
}
