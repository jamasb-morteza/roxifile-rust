use crate::domains::identity::{
    actions::administrators::{is_administrator, record_audit_event},
    dto::plans::{
        AssignUserLimitsDto, CreatePlanDto, EffectiveUserLimits, UpdatePlanDto, UserLimitOverrides, UserLimitsSummary,
        UserLimitsUsage, UserPlanItem,
    },
};
use crate::models::User;
use laravel::{db, hash::Password};
use serde_json::json;

const FALLBACK_CONNECTIONS: i32 = 10;
const FALLBACK_DRIVES: i32 = 20;
const FALLBACK_CHANNELS: i32 = 10;
const FALLBACK_BOTS: i32 = 5;
const FALLBACK_CONCURRENT_UPLOADS: i32 = 10;

fn validate_slug(raw: &str) -> laravel::Result<String> {
    let clean = raw.trim().to_ascii_lowercase();
    let valid = !clean.is_empty()
        && clean.len() <= 48
        && clean.as_bytes()[0].is_ascii_alphanumeric()
        && clean
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    if !valid {
        return Err(laravel::abort_with(
            422,
            "Plan slug must use lowercase letters, numbers, hyphens, or underscores.",
        ));
    }
    Ok(clean)
}

fn validate_name(raw: &str) -> laravel::Result<String> {
    let clean = raw.trim();
    if clean.is_empty() || clean.chars().count() > 100 || clean.chars().any(char::is_control) {
        return Err(laravel::abort_with(
            422,
            "Plan name must be between 1 and 100 characters.",
        ));
    }
    Ok(clean.to_owned())
}

fn validate_description(raw: &str) -> laravel::Result<String> {
    let clean = raw.trim();
    if clean.chars().count() > 255 || clean.chars().any(char::is_control) {
        return Err(laravel::abort_with(
            422,
            "Plan description must be at most 255 characters.",
        ));
    }
    Ok(clean.to_owned())
}

fn validate_limit_range(value: i32, min: i32, max: i32, label: &str) -> laravel::Result<i32> {
    if value < min || value > max {
        return Err(laravel::abort_with(
            422,
            format!("{label} must be between {min} and {max}."),
        ));
    }
    Ok(value)
}

async fn require_admin_password(actor: &User, password: &Password) -> laravel::Result<i64> {
    let owner = i64::try_from(actor.id)?;
    if !is_administrator(actor).await? || !laravel::hash::check(password, &actor.password).await {
        return Err(laravel::abort(403));
    }
    let row = db::query!(
        "SELECT u.password FROM users u
         JOIN account_administrators a ON a.user_id = u.id
         WHERE u.id = {owner} AND u.email_verified_at IS NOT NULL
         FOR SHARE OF u, a"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(403))?;
    if row.try_get::<String>("password")? != actor.password.as_str() {
        return Err(laravel::abort(403));
    }
    Ok(owner)
}

fn map_plan_row(row: &laravel::db::Row) -> laravel::Result<UserPlanItem> {
    Ok(UserPlanItem {
        id: row.try_get::<i64>("id")?.to_string(),
        slug: row.try_get("slug")?,
        name: row.try_get("name")?,
        description: row.try_get("description")?,
        is_default: row.try_get("is_default")?,
        max_telegram_connections: row.try_get("max_telegram_connections")?,
        max_drives_per_connection: row.try_get("max_drives_per_connection")?,
        max_channel_drives: row.try_get("max_channel_drives")?,
        max_bot_connections: row.try_get("max_bot_connections")?,
        max_concurrent_uploads: row.try_get("max_concurrent_uploads")?,
        users_count: row.try_get("users_count")?,
    })
}

async fn load_plan_item(plan_id: i64) -> laravel::Result<UserPlanItem> {
    let row = db::query!(
        "SELECT p.id, p.slug, p.name, p.description, p.is_default,
                p.max_telegram_connections, p.max_drives_per_connection,
                p.max_channel_drives, p.max_bot_connections, p.max_concurrent_uploads,
                (SELECT count(*)::bigint FROM users u
                 WHERE u.plan_id = p.id OR (p.is_default AND u.plan_id IS NULL)) AS users_count
         FROM user_plans p
         WHERE p.id = {plan_id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;
    map_plan_row(&row)
}

pub(crate) async fn effective_limits(user_id: i64) -> laravel::Result<EffectiveUserLimits> {
    let row = db::query!(
        "SELECT
            p.id AS plan_id,
            COALESCE(p.slug, 'standard') AS plan_slug,
            COALESCE(p.name, 'Standard') AS plan_name,
            COALESCE(o.max_telegram_connections, p.max_telegram_connections, {FALLBACK_CONNECTIONS}) AS max_telegram_connections,
            COALESCE(o.max_drives_per_connection, p.max_drives_per_connection, {FALLBACK_DRIVES}) AS max_drives_per_connection,
            COALESCE(o.max_channel_drives, p.max_channel_drives, {FALLBACK_CHANNELS}) AS max_channel_drives,
            COALESCE(o.max_bot_connections, p.max_bot_connections, {FALLBACK_BOTS}) AS max_bot_connections,
            COALESCE(o.max_concurrent_uploads, p.max_concurrent_uploads, {FALLBACK_CONCURRENT_UPLOADS}) AS max_concurrent_uploads,
            (o.max_telegram_connections IS NOT NULL
             OR o.max_drives_per_connection IS NOT NULL
             OR o.max_channel_drives IS NOT NULL
             OR o.max_bot_connections IS NOT NULL
             OR o.max_concurrent_uploads IS NOT NULL) AS has_overrides
         FROM users u
         LEFT JOIN user_plans p ON p.id = COALESCE(u.plan_id, (SELECT id FROM user_plans WHERE is_default LIMIT 1))
         LEFT JOIN user_limit_overrides o ON o.user_id = u.id
         WHERE u.id = {user_id}"
    )
    .select_one()
    .await?;

    let Some(row) = row else {
        return Ok(EffectiveUserLimits {
            plan_id: None,
            plan_slug: "standard".to_owned(),
            plan_name: "Standard".to_owned(),
            max_telegram_connections: FALLBACK_CONNECTIONS,
            max_drives_per_connection: FALLBACK_DRIVES,
            max_channel_drives: FALLBACK_CHANNELS,
            max_bot_connections: FALLBACK_BOTS,
            max_concurrent_uploads: FALLBACK_CONCURRENT_UPLOADS,
            has_overrides: false,
        });
    };

    Ok(EffectiveUserLimits {
        plan_id: row.try_get::<Option<i64>>("plan_id")?.map(|id| id.to_string()),
        plan_slug: row.try_get("plan_slug")?,
        plan_name: row.try_get("plan_name")?,
        max_telegram_connections: row.try_get("max_telegram_connections")?,
        max_drives_per_connection: row.try_get("max_drives_per_connection")?,
        max_channel_drives: row.try_get("max_channel_drives")?,
        max_bot_connections: row.try_get("max_bot_connections")?,
        max_concurrent_uploads: row.try_get("max_concurrent_uploads")?,
        has_overrides: row.try_get::<Option<bool>>("has_overrides")?.unwrap_or(false),
    })
}

pub(crate) async fn user_limits_and_usage(actor: &User) -> laravel::Result<UserLimitsSummary> {
    let owner = i64::try_from(actor.id)?;
    let limits = effective_limits(owner).await?;
    let row = db::query!(
        "SELECT
            (SELECT count(*)::bigint FROM telegram_sessions WHERE user_id={owner} AND state <> 'invalidated') AS active_telegram_connections,
            (SELECT count(*)::bigint FROM telegram_sessions WHERE user_id={owner} AND kind='bot' AND state <> 'invalidated') AS active_bot_connections,
            (
                (SELECT count(*)::bigint FROM telegram_drives WHERE user_id={owner} AND destination_kind='channel')
                + (SELECT count(*)::bigint FROM managed_telegram_drives WHERE user_id={owner} AND destination_kind='channel' AND state IN ('active','permission_lost'))
            ) AS total_channel_drives,
            (SELECT count(*)::bigint FROM upload_transfers
             WHERE user_id={owner}
               AND tus_terminated_at IS NULL
               AND (tus_expires_at IS NULL OR tus_expires_at > clock_timestamp())
               AND state IN ('queued','transferring','retry_waiting','ready_to_publish','publishing','verifying')) AS active_concurrent_uploads"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort(404))?;

    Ok(UserLimitsSummary {
        limits,
        usage: UserLimitsUsage {
            active_telegram_connections: row.try_get("active_telegram_connections")?,
            active_bot_connections: row.try_get("active_bot_connections")?,
            total_channel_drives: row.try_get("total_channel_drives")?,
            active_concurrent_uploads: row.try_get("active_concurrent_uploads")?,
        },
    })
}

pub(crate) async fn list_plans_internal() -> laravel::Result<Vec<UserPlanItem>> {
    let rows = db::query!(
        "SELECT p.id, p.slug, p.name, p.description, p.is_default,
                p.max_telegram_connections, p.max_drives_per_connection,
                p.max_channel_drives, p.max_bot_connections, p.max_concurrent_uploads,
                (SELECT count(*)::bigint FROM users u
                 WHERE u.plan_id = p.id OR (p.is_default AND u.plan_id IS NULL)) AS users_count
         FROM user_plans p
         ORDER BY p.is_default DESC, p.id ASC"
    )
    .select()
    .await?;
    rows.iter().map(map_plan_row).collect()
}

pub(in crate::domains::identity) async fn list_plans(actor: &User) -> laravel::Result<Vec<UserPlanItem>> {
    if !is_administrator(actor).await? {
        return Err(laravel::abort(403));
    }
    list_plans_internal().await
}

pub(in crate::domains::identity) async fn create_plan(
    actor: &User,
    dto: CreatePlanDto,
    password: &Password,
) -> laravel::Result<UserPlanItem> {
    let slug = validate_slug(&dto.slug)?;
    let name = validate_name(&dto.name)?;
    let description = validate_description(&dto.description)?;
    let max_conns = validate_limit_range(dto.max_telegram_connections, 0, 1000, "Max Telegram connections")?;
    let max_drives = validate_limit_range(dto.max_drives_per_connection, 0, 1000, "Max drives per connection")?;
    let max_channels = validate_limit_range(dto.max_channel_drives, 0, 1000, "Max channel drives")?;
    let max_bots = validate_limit_range(dto.max_bot_connections, 0, 1000, "Max bot connections")?;
    let max_uploads = validate_limit_range(dto.max_concurrent_uploads, 1, 1000, "Max concurrent uploads")?;

    let plan_id = db::transaction(async |_| {
        let admin_id = require_admin_password(actor, password).await?;
        let exists = db::query!("SELECT EXISTS(SELECT 1 FROM user_plans WHERE slug={slug})")
            .scalar::<bool>()
            .await?
            .unwrap_or(false);
        if exists {
            return Err(laravel::abort_with(409, "A plan with this slug already exists."));
        }
        let id = db::query!(
            "INSERT INTO user_plans
             (slug, name, description, is_default, max_telegram_connections, max_drives_per_connection, max_channel_drives, max_bot_connections, max_concurrent_uploads)
             VALUES ({slug}, {name}, {description}, FALSE, {max_conns}, {max_drives}, {max_channels}, {max_bots}, {max_uploads})
             RETURNING id"
        )
        .scalar::<i64>()
        .await?
        .ok_or_else(|| laravel::abort(500))?;
        record_audit_event(
            Some(admin_id),
            None,
            "administrator_plan_created",
            "Administrator created a user plan",
            json!({ "plan_id": id, "slug": slug }),
        )
        .await?;
        Ok(id)
    })
    .await?;

    crate::observability::cache::bump_admin_dashboard_epoch();
    load_plan_item(plan_id).await
}

pub(in crate::domains::identity) async fn update_plan(
    actor: &User,
    plan_id: i64,
    dto: UpdatePlanDto,
    password: &Password,
) -> laravel::Result<UserPlanItem> {
    if plan_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid plan identifier."));
    }
    db::transaction(async |_| {
        let admin_id = require_admin_password(actor, password).await?;
        let current = db::query!(
            "SELECT slug, name, description, max_telegram_connections, max_drives_per_connection,
                    max_channel_drives, max_bot_connections, max_concurrent_uploads
             FROM user_plans WHERE id={plan_id} FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort(404))?;
        let slug: String = current.try_get("slug")?;
        let name = match dto.name {
            Some(ref raw) => validate_name(raw)?,
            None => current.try_get("name")?,
        };
        let description = match dto.description {
            Some(ref raw) => validate_description(raw)?,
            None => current.try_get("description")?,
        };
        let max_conns = match dto.max_telegram_connections {
            Some(v) => validate_limit_range(v, 0, 1000, "Max Telegram connections")?,
            None => current.try_get("max_telegram_connections")?,
        };
        let max_drives = match dto.max_drives_per_connection {
            Some(v) => validate_limit_range(v, 0, 1000, "Max drives per connection")?,
            None => current.try_get("max_drives_per_connection")?,
        };
        let max_channels = match dto.max_channel_drives {
            Some(v) => validate_limit_range(v, 0, 1000, "Max channel drives")?,
            None => current.try_get("max_channel_drives")?,
        };
        let max_bots = match dto.max_bot_connections {
            Some(v) => validate_limit_range(v, 0, 1000, "Max bot connections")?,
            None => current.try_get("max_bot_connections")?,
        };
        let max_uploads = match dto.max_concurrent_uploads {
            Some(v) => validate_limit_range(v, 1, 1000, "Max concurrent uploads")?,
            None => current.try_get("max_concurrent_uploads")?,
        };

        db::query!(
            "UPDATE user_plans
             SET name={name}, description={description},
                 max_telegram_connections={max_conns},
                 max_drives_per_connection={max_drives},
                 max_channel_drives={max_channels},
                 max_bot_connections={max_bots},
                 max_concurrent_uploads={max_uploads},
                 updated_at=clock_timestamp()
             WHERE id={plan_id}"
        )
        .update()
        .await?;

        record_audit_event(
            Some(admin_id),
            None,
            "administrator_plan_updated",
            "Administrator updated user plan limits",
            json!({ "plan_id": plan_id, "slug": slug }),
        )
        .await?;
        Ok(())
    })
    .await?;

    crate::observability::cache::bump_admin_dashboard_epoch();
    load_plan_item(plan_id).await
}

pub(in crate::domains::identity) async fn set_default_plan(
    actor: &User,
    plan_id: i64,
    password: &Password,
) -> laravel::Result<Vec<UserPlanItem>> {
    if plan_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid plan identifier."));
    }
    db::transaction(async |_| {
        let admin_id = require_admin_password(actor, password).await?;
        let exists = db::query!("SELECT id FROM user_plans WHERE id={plan_id} FOR UPDATE")
            .scalar::<i64>()
            .await?;
        if exists.is_none() {
            return Err(laravel::abort(404));
        }
        db::query!("UPDATE user_plans SET is_default=FALSE, updated_at=clock_timestamp() WHERE is_default")
            .update()
            .await?;
        db::query!("UPDATE user_plans SET is_default=TRUE, updated_at=clock_timestamp() WHERE id={plan_id}")
            .update()
            .await?;
        record_audit_event(
            Some(admin_id),
            None,
            "administrator_default_plan_changed",
            "Administrator changed the default user plan",
            json!({ "plan_id": plan_id }),
        )
        .await?;
        Ok(())
    })
    .await?;

    crate::observability::cache::bump_admin_dashboard_epoch();
    list_plans_internal().await
}

pub(in crate::domains::identity) async fn assign_user_limits(
    actor: &User,
    target_user_id: i64,
    dto: AssignUserLimitsDto,
    password: &Password,
) -> laravel::Result<(EffectiveUserLimits, UserLimitOverrides)> {
    if target_user_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid user identifier."));
    }
    let ov_conns = dto
        .max_telegram_connections
        .map(|v| validate_limit_range(v, 0, 1000, "Max Telegram connections"))
        .transpose()?;
    let ov_drives = dto
        .max_drives_per_connection
        .map(|v| validate_limit_range(v, 0, 1000, "Max drives per connection"))
        .transpose()?;
    let ov_channels = dto
        .max_channel_drives
        .map(|v| validate_limit_range(v, 0, 1000, "Max channel drives"))
        .transpose()?;
    let ov_bots = dto
        .max_bot_connections
        .map(|v| validate_limit_range(v, 0, 1000, "Max bot connections"))
        .transpose()?;
    let ov_uploads = dto
        .max_concurrent_uploads
        .map(|v| validate_limit_range(v, 1, 1000, "Max concurrent uploads"))
        .transpose()?;

    db::transaction(async |_| {
        let admin_id = require_admin_password(actor, password).await?;
        let target_exists = db::query!("SELECT id FROM users WHERE id={target_user_id} FOR UPDATE")
            .scalar::<i64>()
            .await?;
        if target_exists.is_none() {
            return Err(laravel::abort(404));
        }
        if target_user_id != admin_id {
            let target_is_admin =
                db::query!("SELECT EXISTS(SELECT 1 FROM account_administrators WHERE user_id={target_user_id})")
                    .scalar::<bool>()
                    .await?
                    .unwrap_or(false);
            if target_is_admin {
                return Err(laravel::abort_with(
                    403,
                    "Cannot modify another administrator's plan or limits.",
                ));
            }
        }
        if let Some(plan_id) = dto.plan_id {
            if plan_id <= 0 {
                return Err(laravel::abort_with(422, "Invalid plan identifier."));
            }
            let plan_exists = db::query!("SELECT EXISTS(SELECT 1 FROM user_plans WHERE id={plan_id})")
                .scalar::<bool>()
                .await?
                .unwrap_or(false);
            if !plan_exists {
                return Err(laravel::abort_with(404, "Selected plan was not found."));
            }
        }
        let next_plan_id = dto.plan_id;
        db::query!("UPDATE users SET plan_id={next_plan_id}, updated_at=clock_timestamp() WHERE id={target_user_id}")
            .update()
            .await?;

        let all_none = ov_conns.is_none()
            && ov_drives.is_none()
            && ov_channels.is_none()
            && ov_bots.is_none()
            && ov_uploads.is_none();
        if all_none {
            db::query!("DELETE FROM user_limit_overrides WHERE user_id={target_user_id}")
                .delete()
                .await?;
        } else {
            db::query!(
                "INSERT INTO user_limit_overrides
                 (user_id, max_telegram_connections, max_drives_per_connection, max_channel_drives, max_bot_connections, max_concurrent_uploads, updated_by_user_id)
                 VALUES ({target_user_id}, {ov_conns}, {ov_drives}, {ov_channels}, {ov_bots}, {ov_uploads}, {admin_id})
                 ON CONFLICT (user_id)
                 DO UPDATE SET
                    max_telegram_connections = EXCLUDED.max_telegram_connections,
                    max_drives_per_connection = EXCLUDED.max_drives_per_connection,
                    max_channel_drives = EXCLUDED.max_channel_drives,
                    max_bot_connections = EXCLUDED.max_bot_connections,
                    max_concurrent_uploads = EXCLUDED.max_concurrent_uploads,
                    updated_by_user_id = EXCLUDED.updated_by_user_id,
                    updated_at = clock_timestamp()"
            )
            .insert()
            .await?;
        }

        record_audit_event(
            Some(admin_id),
            Some(target_user_id),
            "administrator_user_limits_updated",
            "Administrator updated user plan and resource limits",
            json!({ "plan_id": next_plan_id, "has_overrides": !all_none }),
        )
        .await?;
        Ok(())
    })
    .await?;

    crate::observability::cache::bump_admin_dashboard_epoch();
    let effective = effective_limits(target_user_id).await?;
    Ok((
        effective,
        UserLimitOverrides {
            max_telegram_connections: ov_conns,
            max_drives_per_connection: ov_drives,
            max_channel_drives: ov_channels,
            max_bot_connections: ov_bots,
            max_concurrent_uploads: ov_uploads,
        },
    ))
}
