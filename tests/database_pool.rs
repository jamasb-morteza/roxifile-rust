use laravel::db;

#[tokio::test]
async fn configured_postgres_pool_uses_development_limits() -> laravel::Result<()> {
    // This is a normal configured application, not Laravel's test-pinned pool.
    // It reads the local .env and must never execute write queries against the development DB.
    let app = app::configure().create();

    app.scope(async || {
        let connection = db::connection_for::<db::sqlx::postgres::Postgres>("postgres")?;

        assert_eq!(connection.configuration().max_connections, 10);
        assert_eq!(connection.configuration().time_precision, 6);

        let pool = connection.native_pool().await?;
        assert_eq!(pool.options().get_max_connections(), 10);

        let identity = db::query!(
            "SELECT current_database() AS database_name, current_user AS role_name, current_setting('TimeZone') AS timezone"
        )
        .select_one()
        .await?
        .expect("runtime PostgreSQL identity query must return one row");

        let database_name: String = identity.try_get("database_name")?;
        let role_name: String = identity.try_get("role_name")?;
        let timezone: String = identity.try_get("timezone")?;

        assert_eq!(database_name, "roxi_storage");
        assert_eq!(role_name, "roxifile_rust");
        assert_eq!(timezone, "UTC");

        Ok::<(), laravel::Error>(())
    })
    .await
}
