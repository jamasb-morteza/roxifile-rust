use crate::domains::identity::{
    actions::administrators::{is_administrator, record_audit_event},
    dto::plans::{
        AssignUserLimitsDto, CreatePlanDto, EffectiveUserLimits, UpdatePlanDto, UserLimitOverrides, UserLimitsSummary,
        UserLimitsUsage, UserPlanItem,
    },
};
use crate::models::{
    AccountAdministrator, ManagedTelegramDrive, TelegramDrive, TelegramSession, UploadTransfer, User,
    UserLimitOverride, UserPlan,
};
use laravel::{
    db,
    hash::Password,
    model::{create, row, update},
};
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

fn map_plan_item(plan: UserPlan, users_count: i64) -> UserPlanItem {
    UserPlanItem {
        id: plan.id.to_string(),
        slug: plan.slug,
        name: plan.name,
        description: plan.description,
        is_default: plan.is_default,
        max_telegram_connections: plan.max_telegram_connections,
        max_drives_per_connection: plan.max_drives_per_connection,
        max_channel_drives: plan.max_channel_drives,
        max_bot_connections: plan.max_bot_connections,
        max_concurrent_uploads: plan.max_concurrent_uploads,
        users_count,
    }
}

async fn load_plan_item(plan_id: i64) -> laravel::Result<UserPlanItem> {
    let plan = UserPlan::query()
        .with_count(UserPlan::users)
        .find(plan_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let mut users_count = i64::try_from(plan.users.count())?;
    if plan.is_default {
        users_count += i64::try_from(User::query().filter(User::plan_id.is_null()).count().await?)?;
    }
    Ok(map_plan_item(plan, users_count))
}

pub(crate) async fn effective_limits(user_id: i64) -> laravel::Result<EffectiveUserLimits> {
    let uid = match u64::try_from(user_id) {
        Ok(id) => id,
        Err(_) => {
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
        }
    };
    let Some(user) = User::query().with((User::plan, User::limit_override)).find(uid).await? else {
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

    let plan = match user.plan.as_ref() {
        Some(p) => Some(p.clone()),
        None => UserPlan::query().filter(UserPlan::default_plan()).first().await?,
    };
    let ov = user.limit_override.as_ref();
    let has_overrides = ov.is_some_and(|o| {
        o.max_telegram_connections.is_some()
            || o.max_drives_per_connection.is_some()
            || o.max_channel_drives.is_some()
            || o.max_bot_connections.is_some()
            || o.max_concurrent_uploads.is_some()
    });

    Ok(EffectiveUserLimits {
        plan_id: plan.as_ref().map(|p| p.id.to_string()),
        plan_slug: plan.as_ref().map_or_else(|| "standard".to_owned(), |p| p.slug.clone()),
        plan_name: plan.as_ref().map_or_else(|| "Standard".to_owned(), |p| p.name.clone()),
        max_telegram_connections: ov
            .and_then(|o| o.max_telegram_connections)
            .or_else(|| plan.as_ref().map(|p| p.max_telegram_connections))
            .unwrap_or(FALLBACK_CONNECTIONS),
        max_drives_per_connection: ov
            .and_then(|o| o.max_drives_per_connection)
            .or_else(|| plan.as_ref().map(|p| p.max_drives_per_connection))
            .unwrap_or(FALLBACK_DRIVES),
        max_channel_drives: ov
            .and_then(|o| o.max_channel_drives)
            .or_else(|| plan.as_ref().map(|p| p.max_channel_drives))
            .unwrap_or(FALLBACK_CHANNELS),
        max_bot_connections: ov
            .and_then(|o| o.max_bot_connections)
            .or_else(|| plan.as_ref().map(|p| p.max_bot_connections))
            .unwrap_or(FALLBACK_BOTS),
        max_concurrent_uploads: ov
            .and_then(|o| o.max_concurrent_uploads)
            .or_else(|| plan.as_ref().map(|p| p.max_concurrent_uploads))
            .unwrap_or(FALLBACK_CONCURRENT_UPLOADS),
        has_overrides,
    })
}

pub(crate) async fn user_limits_and_usage(actor: &User) -> laravel::Result<UserLimitsSummary> {
    let owner = i64::try_from(actor.id)?;
    let limits = effective_limits(owner).await?;
    let active_telegram_connections = i64::try_from(
        actor
            .telegram_sessions()
            .filter(TelegramSession::state.ne("invalidated"))
            .count()
            .await?,
    )?;
    let active_bot_connections = i64::try_from(
        actor
            .telegram_sessions()
            .filter(TelegramSession::kind.eq("bot") & TelegramSession::state.ne("invalidated"))
            .count()
            .await?,
    )?;
    let personal_channel_drives = i64::try_from(
        actor
            .telegram_drives()
            .filter(TelegramDrive::destination_kind.eq("channel"))
            .count()
            .await?,
    )?;
    let managed_channel_drives = i64::try_from(
        ManagedTelegramDrive::query()
            .filter(
                ManagedTelegramDrive::user_id.eq(actor.id)
                    & ManagedTelegramDrive::destination_kind.eq("channel")
                    & ManagedTelegramDrive::state.is_in(["active", "permission_lost"]),
            )
            .count()
            .await?,
    )?;
    let active_concurrent_uploads = i64::try_from(
        actor
            .upload_transfers()
            .filter(
                UploadTransfer::tus_terminated_at.is_null()
                    & (UploadTransfer::tus_expires_at.is_null() | UploadTransfer::tus_expires_at.is_future())
                    & UploadTransfer::state.is_in([
                        "queued",
                        "transferring",
                        "retry_waiting",
                        "ready_to_publish",
                        "publishing",
                        "verifying",
                    ]),
            )
            .count()
            .await?,
    )?;

    Ok(UserLimitsSummary {
        limits,
        usage: UserLimitsUsage {
            active_telegram_connections,
            active_bot_connections,
            total_channel_drives: personal_channel_drives + managed_channel_drives,
            active_concurrent_uploads,
        },
    })
}

pub(crate) async fn list_plans_internal() -> laravel::Result<Vec<UserPlanItem>> {
    let plans = UserPlan::query()
        .with_count(UserPlan::users)
        .order_by(UserPlan::is_default.desc())
        .order_by(UserPlan::id)
        .get()
        .await?;
    let unassigned = i64::try_from(User::query().filter(User::plan_id.is_null()).count().await?)?;
    plans
        .into_iter()
        .map(|plan| {
            let mut count = i64::try_from(plan.users.count())?;
            if plan.is_default {
                count += unassigned;
            }
            Ok(map_plan_item(plan, count))
        })
        .collect()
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
        let exists = UserPlan::query().filter(UserPlan::slug.eq(&slug)).exists().await?;
        if exists {
            return Err(laravel::abort_with(409, "A plan with this slug already exists."));
        }
        let created = create!(UserPlan {
            slug: &slug,
            name,
            description,
            is_default: false,
            max_telegram_connections: max_conns,
            max_drives_per_connection: max_drives,
            max_channel_drives: max_channels,
            max_bot_connections: max_bots,
            max_concurrent_uploads: max_uploads,
        })
        .await?;
        record_audit_event(
            Some(admin_id),
            None,
            "administrator_plan_created",
            "Administrator created a user plan",
            json!({ "plan_id": created.id, "slug": slug }),
        )
        .await?;
        Ok(created.id)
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
        let mut plan = UserPlan::query()
            .filter(UserPlan::id.eq(plan_id))
            .lock_for_update()
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        let slug = plan.slug.clone();
        let name = match dto.name {
            Some(ref raw) => validate_name(raw)?,
            None => plan.name.clone(),
        };
        let description = match dto.description {
            Some(ref raw) => validate_description(raw)?,
            None => plan.description.clone(),
        };
        let max_conns = match dto.max_telegram_connections {
            Some(v) => validate_limit_range(v, 0, 1000, "Max Telegram connections")?,
            None => plan.max_telegram_connections,
        };
        let max_drives = match dto.max_drives_per_connection {
            Some(v) => validate_limit_range(v, 0, 1000, "Max drives per connection")?,
            None => plan.max_drives_per_connection,
        };
        let max_channels = match dto.max_channel_drives {
            Some(v) => validate_limit_range(v, 0, 1000, "Max channel drives")?,
            None => plan.max_channel_drives,
        };
        let max_bots = match dto.max_bot_connections {
            Some(v) => validate_limit_range(v, 0, 1000, "Max bot connections")?,
            None => plan.max_bot_connections,
        };
        let max_uploads = match dto.max_concurrent_uploads {
            Some(v) => validate_limit_range(v, 1, 1000, "Max concurrent uploads")?,
            None => plan.max_concurrent_uploads,
        };

        update!(plan {
            name,
            description,
            max_telegram_connections: max_conns,
            max_drives_per_connection: max_drives,
            max_channel_drives: max_channels,
            max_bot_connections: max_bots,
            max_concurrent_uploads: max_uploads,
        })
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
        let mut plan = UserPlan::query()
            .filter(UserPlan::id.eq(plan_id))
            .lock_for_update()
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        update!(UserPlan::query().filter(UserPlan::default_plan()) {
            is_default: false,
        })
        .await?;
        update!(plan { is_default: true }).await?;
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

    let target_uid = u64::try_from(target_user_id)?;
    db::transaction(async |_| {
        let admin_id = require_admin_password(actor, password).await?;
        let mut target_user = User::query()
            .filter(User::id.eq(target_uid))
            .lock_for_update()
            .first()
            .await?
            .ok_or_else(|| laravel::abort(404))?;
        if target_user_id != admin_id && AccountAdministrator::find(target_uid).await?.is_some() {
            return Err(laravel::abort_with(
                403,
                "Cannot modify another administrator's plan or limits.",
            ));
        }
        if let Some(plan_id) = dto.plan_id {
            if plan_id <= 0 {
                return Err(laravel::abort_with(422, "Invalid plan identifier."));
            }
            if UserPlan::find(plan_id).await?.is_none() {
                return Err(laravel::abort_with(404, "Selected plan was not found."));
            }
        }
        let next_plan_id = dto.plan_id;
        update!(target_user { plan_id: next_plan_id }).await?;

        let all_none = ov_conns.is_none()
            && ov_drives.is_none()
            && ov_channels.is_none()
            && ov_bots.is_none()
            && ov_uploads.is_none();
        if all_none {
            UserLimitOverride::query()
                .filter(UserLimitOverride::user_id.eq(target_uid))
                .delete()
                .await?;
        } else {
            UserLimitOverride::upsert(
                row!([UserLimitOverride {
                    user_id: target_uid,
                    max_telegram_connections: ov_conns,
                    max_drives_per_connection: ov_drives,
                    max_channel_drives: ov_channels,
                    max_bot_connections: ov_bots,
                    max_concurrent_uploads: ov_uploads,
                    updated_by_user_id: Some(actor.id),
                }]),
                [UserLimitOverride::user_id],
                (
                    UserLimitOverride::max_telegram_connections,
                    UserLimitOverride::max_drives_per_connection,
                    UserLimitOverride::max_channel_drives,
                    UserLimitOverride::max_bot_connections,
                    UserLimitOverride::max_concurrent_uploads,
                    UserLimitOverride::updated_by_user_id,
                ),
            )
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
