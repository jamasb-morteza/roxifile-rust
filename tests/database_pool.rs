use laravel::db;

#[tokio::test]
async fn configured_postgres_pool_uses_runtime_limits_on_isolated_test_database() -> laravel::Result<()> {
    // Exercise the normal (unpinned) pool without accessing the development DB.
    // Do not register refresh_database: that intentionally pins the test pool to one connection.
    let app = app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("DB_MAX_CONNECTIONS", "10"), ("DB_TIME_PRECISION", "6")])
        .create();

    app.scope(async || {
        let connection = db::connection("postgres")?;

        assert_eq!(connection.configuration().max_connections, 10);
        assert_eq!(connection.configuration().time_precision, 6);

        let identity = db::query!(
            "SELECT current_database() AS database_name, current_user AS role_name, current_setting('TimeZone') AS timezone"
        )
        .select_one()
        .await?
        .expect("runtime PostgreSQL identity query must return one row");

        let database_name: String = identity.try_get("database_name")?;
        let role_name: String = identity.try_get("role_name")?;
        let timezone: String = identity.try_get("timezone")?;

        assert_eq!(database_name, "roxi_storage_test");
        assert_eq!(role_name, "roxifile_rust_test");
        assert_eq!(timezone, "UTC");

        Ok::<(), laravel::Error>(())
    })
    .await
}
