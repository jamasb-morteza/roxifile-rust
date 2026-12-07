use laravel::{db, testing::prelude::*};
use serde_json::json;

const HASH: &str = "$2y$12$abcdefghijklmnopqrstuuabcdefghijklmnopqrstuvwxyz01234";

fn export() -> serde_json::Value {
    json!({
        "users": [
            {"id": 10, "name": "Ada", "email": "Ada@Example.test", "email_verified_at": "2026-10-01T10:00:00.123456", "password": HASH, "created_at": "2026-09-01T08:00:00"},
            {"id": 11, "name": "Bad", "email": "not-an-email", "email_verified_at": null, "password": HASH, "created_at": null},
            {"id": 12, "name": "Plain", "email": "plain@example.test", "email_verified_at": null, "password": "plaintext", "created_at": null}
        ],
        "directories": [
            {"id": 21, "user_id": 10, "parent_id": 20, "name": "child", "deleted_at": null, "created_at": null},
            {"id": 20, "user_id": 10, "parent_id": null, "name": "root", "deleted_at": null, "created_at": "2026-09-02T08:00:00"},
            {"id": 22, "user_id": 99, "parent_id": null, "name": "orphan-owner", "deleted_at": null, "created_at": null}
        ]
    })
}

#[laravel::test]
async fn legacy_import_dry_runs_then_applies_idempotently_and_rejects_unsafe_rows(
    app: Application,
) -> laravel::Result<()> {
    let path = std::env::temp_dir().join(format!("legacy-import-{}.json", std::process::id()));
    std::fs::write(&path, export().to_string())?;
    let command = format!("legacy:import {}", path.display());

    app.command(&command)
        .await
        .assert_successful()
        .assert_output_contains("DRY RUN (rolled back): users imported=1")
        .assert_output_contains("directories imported=2");
    let users = db::query!("SELECT count(*) FROM users WHERE lower(email) = 'ada@example.test'")
        .scalar::<i64>()
        .await?;
    assert_eq!(users, Some(0), "dry run must not persist");

    app.command(&format!("{command} --apply"))
        .await
        .assert_successful()
        .assert_output_contains("APPLIED: users imported=1")
        .assert_output_contains("directories imported=2");
    let hash = db::query!("SELECT password FROM users WHERE lower(email) = 'ada@example.test'")
        .scalar::<String>()
        .await?;
    assert_eq!(hash.as_deref(), Some(HASH));
    let child_parent_ok = db::query!(
        "SELECT EXISTS(SELECT 1 FROM directories c JOIN directories p ON p.id = c.parent_id
         WHERE c.name = 'child' AND p.name = 'root' AND c.user_id = p.user_id)"
    )
    .scalar::<bool>()
    .await?;
    assert_eq!(child_parent_ok, Some(true));
    let plain = db::query!("SELECT count(*) FROM users WHERE email = 'plain@example.test'")
        .scalar::<i64>()
        .await?;
    assert_eq!(plain, Some(0), "non-bcrypt hashes are rejected");

    // Re-running imports nothing new.
    app.command(&format!("{command} --apply"))
        .await
        .assert_successful()
        .assert_output_contains("APPLIED: users imported=0 existing=1")
        .assert_output_contains("directories imported=0 existing=2");
    let dirs = db::query!("SELECT count(*) FROM directories").scalar::<i64>().await?;
    assert_eq!(dirs, Some(2));

    std::fs::remove_file(path)?;
    Ok(())
}
