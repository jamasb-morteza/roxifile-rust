use app::models::User;
use laravel::db;
use laravel::testing::prelude::*;

#[laravel::test]
async fn postgres_test_database_is_isolated_and_migrated(app: Application) -> laravel::Result<()> {
    let connection = db::connection_for::<db::sqlx::postgres::Postgres>("postgres")?;
    assert_eq!(connection.configuration().max_connections, 1);
    assert_eq!(connection.configuration().time_precision, 6);

    let identity = db::query!(
        "SELECT current_database() AS database_name, current_user AS role_name, current_setting('server_version_num') AS server_version, current_setting('TimeZone') AS timezone"
    )
    .select_one()
    .await?
    .expect("PostgreSQL identity query must return one row");

    let database_name: String = identity.try_get("database_name")?;
    let role_name: String = identity.try_get("role_name")?;
    let server_version: String = identity.try_get("server_version")?;
    let timezone: String = identity.try_get("timezone")?;

    assert_eq!(timezone, "UTC");
    assert!(
        database_name.starts_with("roxi_storage_test_"),
        "tests must use a numbered isolated test database, got {database_name}"
    );
    assert_eq!(role_name, "roxifile_rust_test");
    assert!(server_version.parse::<u32>().unwrap_or_default() >= 160_000);

    let migration_count = std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/database/migrations"))?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "rs"))
        .count();
    app.assert_database_count(
        "migrations",
        migration_count.try_into().expect("migration count fits u64"),
    )
    .await;

    let temporal_columns = db::query!(
        "SELECT count(*)::BIGINT AS count FROM information_schema.columns WHERE table_schema = 'public' AND data_type IN ('timestamp without time zone', 'timestamp with time zone', 'time without time zone')"
    )
    .select_one()
    .await?
    .expect("temporal column count query must return one row");
    let temporal_column_count: i64 = temporal_columns.try_get("count")?;
    assert!(temporal_column_count > 0);

    let wrong_precision = db::query!(
        "SELECT count(*)::BIGINT AS count FROM information_schema.columns WHERE table_schema = 'public' AND data_type IN ('timestamp without time zone', 'timestamp with time zone', 'time without time zone') AND datetime_precision <> 6"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or_default();
    assert_eq!(
        wrong_precision, 0,
        "all framework temporal columns must use microsecond precision"
    );

    app.assert_database_empty("users").await;
    app.assert_database_empty("jobs").await;

    Ok(())
}

#[laravel::test]
async fn postgres_user_model_supports_create_read_update_and_delete(app: Application) -> laravel::Result<()> {
    let mut user = User::factory().create().await?;

    assert!(user.id > 0);
    app.assert_model_exists(&user).await;

    let loaded = User::find_or_fail(user.id).await?;
    assert_eq!(loaded.email, user.email);
    assert_eq!(loaded.name, user.name);
    assert_eq!(loaded.created_at, user.created_at);
    assert_eq!(loaded.updated_at, user.updated_at);

    user.update_values(db::values! {
        name: "RoxiFile PostgreSQL Integration",
    })
    .await?;

    let updated = User::find_or_fail(user.id).await?;
    assert_eq!(updated.name, "RoxiFile PostgreSQL Integration");

    updated.clone().delete().await?;
    app.assert_model_missing(&updated).await;

    Ok(())
}

#[laravel::test]
async fn postgres_parameterized_queries_preserve_untrusted_values(_app: Application) -> laravel::Result<()> {
    let payload = "RoxiFile ' OR 1=1; -- {not interpolation}";
    let row = db::query!("SELECT CAST({payload} AS TEXT) AS payload, current_database() AS database_name")
        .select_one()
        .await?
        .expect("PostgreSQL query must return one row");

    let returned_payload: String = row.try_get("payload")?;
    let database_name: String = row.try_get("database_name")?;

    assert_eq!(returned_payload, payload);
    assert!(database_name.starts_with("roxi_storage_test_"));

    Ok(())
}

#[laravel::test]
async fn postgres_trigram_extension_is_migrated_and_usable(_app: Application) -> laravel::Result<()> {
    let installed = db::query!("SELECT count(*) FROM pg_extension e JOIN pg_namespace n ON n.oid = e.extnamespace WHERE e.extname = 'pg_trgm' AND n.nspname = 'public'")
        .scalar::<i64>().await?;
    assert_eq!(installed, Some(1));
    let similar = db::query!(
        "SELECT public.similarity('roxifile', 'roxifile') = 1 AND public.similarity('report.pdf', 'reports.pdf') > 0"
    )
    .scalar::<bool>()
    .await?;
    assert_eq!(similar, Some(true));
    Ok(())
}

#[laravel::test]
async fn postgres_bigint_byte_contract_roundtrips_and_rejects_invalid_offsets(
    _app: Application,
) -> laravel::Result<()> {
    use app::support::transfers::{ByteOffset, FileSize};
    db::query!("CREATE TEMP TABLE byte_contract_test (total BIGINT NOT NULL CHECK (total >= 0), ingress BIGINT NOT NULL CHECK (ingress >= 0 AND ingress <= total), confirmed BIGINT NOT NULL CHECK (confirmed >= 0 AND confirmed <= ingress)) ON COMMIT DROP").statement().await?;
    let total = FileSize::MAX.to_db();
    let ingress = ByteOffset::new(9_007_199_254_740_993).unwrap().to_db();
    db::query!("INSERT INTO byte_contract_test VALUES ({total}, {ingress}, 0)")
        .insert()
        .await?;
    let row = db::query!("SELECT total, ingress FROM byte_contract_test")
        .select_one()
        .await?
        .unwrap();
    assert_eq!(FileSize::from_db(row.try_get("total")?).unwrap(), FileSize::MAX);
    assert_eq!(
        ByteOffset::from_db(row.try_get("ingress")?).unwrap().get(),
        9_007_199_254_740_993
    );
    for (total, ingress, confirmed) in [
        (-1_i64, 0_i64, 0_i64),
        (10, -1, 0),
        (10, 11, 0),
        (10, 5, 6),
        (10, 5, -1),
    ] {
        let result = db::query!("INSERT INTO byte_contract_test VALUES ({total}, {ingress}, {confirmed})")
            .insert()
            .await;
        assert!(db::is_check_violation(&result.unwrap_err()));
    }
    Ok(())
}
