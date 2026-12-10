use laravel::config::database::Database;
use laravel::config::{self, Env};
use thiserror::Error;
use url::Url;

#[derive(Debug, PartialEq, Eq, Error)]
enum DatabaseIsolationError {
    #[error("RoxiFile requires the postgres connection")]
    WrongConnection,
    #[error("DATABASE_URL must be an explicit PostgreSQL URL")]
    InvalidUrl,
    #[error("database name must match the dedicated RoxiFile Rust environment")]
    WrongDatabase,
    #[error("database login must match the dedicated RoxiFile Rust environment")]
    WrongRole,
    #[error("read/write connection overrides are not enabled")]
    AlternateEndpoint,
    #[error("RoxiFile requires DB_TIME_PRECISION=6 (microseconds)")]
    WrongTimePrecision,
    #[error("DB_MAX_CONNECTIONS must be greater than zero")]
    InvalidPoolSize,
}

fn validate_runtime_settings(time_precision: u8, max_connections: u32) -> Result<(), DatabaseIsolationError> {
    if time_precision != 6 {
        return Err(DatabaseIsolationError::WrongTimePrecision);
    }
    if max_connections == 0 {
        return Err(DatabaseIsolationError::InvalidPoolSize);
    }
    Ok(())
}

fn validate_database(
    environment: &str,
    connection: &str,
    url: &str,
    alternate_endpoint: bool,
) -> Result<(), DatabaseIsolationError> {
    if connection != "postgres" {
        return Err(DatabaseIsolationError::WrongConnection);
    }
    if alternate_endpoint {
        return Err(DatabaseIsolationError::AlternateEndpoint);
    }
    if !url.starts_with("postgres://") && !url.starts_with("postgresql://") {
        return Err(DatabaseIsolationError::InvalidUrl);
    }
    let parsed = Url::parse(url).map_err(|_| DatabaseIsolationError::InvalidUrl)?;
    if parsed.host_str().is_none_or(str::is_empty) {
        return Err(DatabaseIsolationError::InvalidUrl);
    }
    let (expected_database, expected_role) = if environment == "testing" {
        ("roxi_storage_test", "roxifile_rust_test")
    } else {
        ("roxi_storage", "roxifile_rust")
    };
    let database_name = parsed.path().trim_start_matches('/');
    if database_name != expected_database {
        return Err(DatabaseIsolationError::WrongDatabase);
    }
    if parsed.username() != expected_role {
        return Err(DatabaseIsolationError::WrongRole);
    }
    Ok(())
}

#[config::section]
fn database(env: &Env) -> Database {
    let environment: String = env.get("APP_ENV").unwrap_or_else(|| "production".into());
    let connection: String = env.get("DB_CONNECTION").unwrap_or_else(|| "postgres".into());
    let url: String = env.get("DATABASE_URL").unwrap_or_default();
    let alternate_endpoint = ["DB_READ_HOSTS", "DB_WRITE_URL"]
        .iter()
        .any(|key| env.get::<String>(key).is_some_and(|value| !value.trim().is_empty()));

    if let Err(error) = validate_database(&environment, &connection, &url, alternate_endpoint) {
        panic!("Database isolation check failed: {error}");
    }

    let time_precision = env.get("DB_TIME_PRECISION").unwrap_or(6);
    let max_connections = env.get("DB_MAX_CONNECTIONS").unwrap_or(10);
    if let Err(error) = validate_runtime_settings(time_precision, max_connections) {
        panic!("Database runtime settings check failed: {error}");
    }

    // Keep every physical PostgreSQL connection on UTC. SQLx also defaults to UTC;
    // this explicit session policy makes the application contract visible and defensive.
    let mut database = Database::from_env(env);
    let default = database.default.clone();
    let connection = database
        .connections
        .remove(&default)
        .unwrap_or_else(|| panic!("Database connection {default} is not configured"));

    database.add_connection(default, connection.initialize("SET TIME ZONE 'UTC'"));
    database
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dedicated_database_and_role_are_accepted() {
        for (env, database, role) in [
            ("local", "roxi_storage", "roxifile_rust"),
            ("production", "roxi_storage", "roxifile_rust"),
            ("testing", "roxi_storage_test", "roxifile_rust_test"),
        ] {
            let url = format!("postgres://{role}@localhost/{database}");
            assert_eq!(validate_database(env, "postgres", &url, false), Ok(()));
        }
    }

    #[test]
    fn rejects_legacy_database_and_superuser_configuration() {
        for url in [
            "postgres://roxifile_rust@localhost/roxifile",
            "postgres://roxifile_rust@localhost/roxifile_madeline",
            "postgres://roxifile_rust@localhost/roxi_storage_test",
        ] {
            assert_eq!(
                validate_database("local", "postgres", url, false),
                Err(DatabaseIsolationError::WrongDatabase)
            );
        }
        assert_eq!(
            validate_database("local", "postgres", "postgres://postgres@localhost/roxi_storage", false),
            Err(DatabaseIsolationError::WrongRole)
        );
    }

    #[test]
    fn testing_cannot_fall_back_to_development() {
        assert_eq!(
            validate_database(
                "testing",
                "postgres",
                "postgres://roxifile_rust@localhost/roxi_storage",
                false
            ),
            Err(DatabaseIsolationError::WrongDatabase)
        );
    }

    #[test]
    fn requires_microsecond_precision_and_a_nonzero_pool() {
        assert_eq!(validate_runtime_settings(6, 1), Ok(()));
        assert_eq!(
            validate_runtime_settings(3, 10),
            Err(DatabaseIsolationError::WrongTimePrecision)
        );
        assert_eq!(
            validate_runtime_settings(6, 0),
            Err(DatabaseIsolationError::InvalidPoolSize)
        );
    }

    #[test]
    fn rejects_missing_invalid_and_alternate_connections() {
        for url in [
            "",
            "mysql://local/roxifile_rust",
            "sqlite::memory:",
            "postgres://[invalid",
        ] {
            assert_eq!(
                validate_database("local", "postgres", url, false),
                Err(DatabaseIsolationError::InvalidUrl)
            );
        }
        let url = "postgres://roxifile_rust@localhost/roxi_storage";
        assert_eq!(
            validate_database("local", "legacy", url, false),
            Err(DatabaseIsolationError::WrongConnection)
        );
        assert_eq!(
            validate_database("local", "postgres", url, true),
            Err(DatabaseIsolationError::AlternateEndpoint)
        );
    }
}
