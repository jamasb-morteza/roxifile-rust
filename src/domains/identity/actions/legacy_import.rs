//! Idempotent import of legacy accounts. Bcrypt hashes are carried over unchanged; two-factor
//! secrets, Google ids, super-admin flags and sessions are deliberately not imported.
use crate::domains::catalog::{
    actions::legacy_import::import_directories,
    dto::legacy_import::{DirectoryImportReport, LegacyDirectory},
};
use crate::domains::identity::dto::legacy_import::{ImportReport, LegacyUser, is_bcrypt_hash, utc_timestamp};
use laravel::db;

async fn import_users(users: &[LegacyUser]) -> laravel::Result<ImportReport> {
    let mut report = ImportReport::default();
    {
        for user in users {
            let legacy_id = user.id;
            let email = user.email.trim().to_ascii_lowercase();
            let name = user.name.trim().to_owned();
            if !email.contains('@') || email.len() > 255 || name.is_empty() || name.len() > 255 {
                report.invalid.push(format!("user {legacy_id}: invalid name or email"));
                continue;
            }
            if !is_bcrypt_hash(&user.password) {
                report
                    .invalid
                    .push(format!("user {legacy_id}: unsupported password hash"));
                continue;
            }
            if db::query!(
                "SELECT EXISTS(SELECT 1 FROM legacy_import_map WHERE entity = 'user' AND legacy_id = {legacy_id})"
            )
            .scalar::<bool>()
            .await?
                == Some(true)
            {
                report.skipped_existing += 1;
                continue;
            }
            if db::query!("SELECT EXISTS(SELECT 1 FROM users WHERE lower(email) = {email})")
                .scalar::<bool>()
                .await?
                == Some(true)
            {
                report
                    .conflicts
                    .push(format!("user {legacy_id}: email already registered"));
                continue;
            }
            let verified = utc_timestamp(&user.email_verified_at);
            let created = utc_timestamp(&user.created_at);
            let password = &user.password;
            let new_id = db::query!(
                "INSERT INTO users(name, email, email_verified_at, password, created_at, updated_at)
                 VALUES({name}, {email}, CAST({verified} AS timestamptz), {password},
                        COALESCE(CAST({created} AS timestamptz), clock_timestamp()), clock_timestamp())
                 RETURNING id"
            )
            .insert_returning()
            .await?
            .ok_or_else(|| laravel::abort_with(500, "User insert failed."))?
            .try_get::<i64>("id")?;
            db::query!(
                "INSERT INTO legacy_import_map(entity, legacy_id, new_id) VALUES('user', {legacy_id}, {new_id})"
            )
            .insert()
            .await?;
            report.imported += 1;
        }
    }
    Ok(report)
}

pub(in crate::domains::identity) async fn import_legacy(
    users: &[LegacyUser],
    directories: &[LegacyDirectory],
    apply: bool,
) -> laravel::Result<(ImportReport, DirectoryImportReport)> {
    let mut reports = None;
    let mut rolled_back = false;
    let outcome = db::transaction(async |_| {
        let users = import_users(users).await?;
        let directories = import_directories(directories).await?;
        reports = Some((users, directories));
        if apply {
            Ok::<_, laravel::Error>(())
        } else {
            rolled_back = true;
            Err(laravel::abort_with(409, "Dry run rolled back."))
        }
    })
    .await;
    match outcome {
        Err(error) if !rolled_back => Err(error),
        _ => reports.ok_or_else(|| laravel::abort_with(500, "Import produced no report.")),
    }
}
