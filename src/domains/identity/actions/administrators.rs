use crate::models::User;
use laravel::{db, hash::Password, model::create, validation::Validate};
use serde::Serialize;

#[derive(Validate)]
struct AdministratorInput {
    #[validate(required, max_length(255))]
    name: String,
    #[validate(required, email, max_length(255))]
    email: String,
    #[validate(required, password(min = 12))]
    password: Password,
}

#[derive(Validate)]
struct ExistingAccount {
    #[validate(required, email, max_length(255))]
    email: String,
}

// The OS operator is the authority for explicit local bootstrap.
fn require_local_operator() -> laravel::Result<()> {
    let context = laravel::context::Context::current().ok_or_else(|| laravel::abort(403))?;
    if context.is_request() || !matches!(laravel::config().app.env.as_str(), "local" | "testing") {
        return Err(laravel::abort_with(
            403,
            "Administrator bootstrap is restricted to local development.",
        ));
    }
    Ok(())
}

pub(in crate::domains::identity) async fn create_administrator(
    name: String,
    email: String,
    password: Password,
) -> laravel::Result<u64> {
    require_local_operator()?;
    let input = AdministratorInput {
        name: name.trim().to_owned(),
        email: email.trim().to_ascii_lowercase(),
        password,
    };
    input.validate().await?;
    if input.password.as_str().len() > 72 {
        return Err(laravel::abort_with(422, "Password exceeds the 72-byte bcrypt limit."));
    }
    let id = db::transaction(async |_| {
        let email = &input.email;
        if db::query!("SELECT EXISTS(SELECT 1 FROM users WHERE lower(email)={email})")
            .scalar::<bool>()
            .await?
            == Some(true)
        {
            return Err(laravel::abort_with(
                409,
                "Account already exists; use user:promote-admin.",
            ));
        }
        let user = create!(User {
            name: &input.name,
            email: &input.email,
            password: &input.password,
            email_verified_at: laravel::now()
        })
        .await?;
        let owner = i64::try_from(user.id)?;
        db::query!("INSERT INTO account_administrators(user_id) VALUES ({owner})")
            .insert()
            .await?;
        Ok::<_, laravel::Error>(user.id)
    })
    .await?;
    tracing::info!(
        user_id = id,
        event = "local_administrator_created",
        "Account security event"
    );
    Ok(id)
}

pub(in crate::domains::identity) async fn promote_administrator(email: String, verify: bool) -> laravel::Result<u64> {
    require_local_operator()?;
    let input = ExistingAccount {
        email: email.trim().to_ascii_lowercase(),
    };
    input.validate().await?;
    let id=db::transaction(async |_| {
        let email=&input.email;
        let rows=db::query!("SELECT id,email_verified_at IS NOT NULL AS verified FROM users WHERE lower(email)={email} FOR UPDATE").select().await?;
        let [row]=rows.as_slice() else {
            return Err(laravel::abort_with(404,"Expected exactly one existing account."));
        };
        let owner=row.try_get::<i64>("id")?;
        if !row.try_get::<bool>("verified")? {
            if !verify {return Err(laravel::abort_with(403,"Email is unverified; explicitly request --verify."));}
            db::query!("UPDATE users SET email_verified_at=clock_timestamp(),updated_at=clock_timestamp() WHERE id={owner} AND email_verified_at IS NULL").update().await?;
        }
        db::query!("INSERT INTO account_administrators(user_id) VALUES ({owner}) ON CONFLICT(user_id) DO NOTHING").insert().await?;
        Ok::<_,laravel::Error>(u64::try_from(owner)?)
    }).await?;
    tracing::info!(
        user_id = id,
        manual_verification = verify,
        event = "local_administrator_promoted",
        "Account security event"
    );
    Ok(id)
}

pub(crate) async fn is_administrator(actor: &User) -> laravel::Result<bool> {
    let id = i64::try_from(actor.id)?;
    Ok(db::query!("SELECT EXISTS(SELECT 1 FROM account_administrators a JOIN users u ON u.id=a.user_id WHERE u.id={id} AND u.email_verified_at IS NOT NULL)").scalar::<bool>().await? == Some(true))
}

#[derive(Serialize)]
pub(in crate::domains::identity) struct ManagedUser {
    id: String,
    name: String,
    email: String,
    verified: bool,
    administrator: bool,
    current: bool,
}

pub(in crate::domains::identity) async fn list_users(
    actor: &User,
    after: i64,
) -> laravel::Result<(Vec<ManagedUser>, Option<String>)> {
    if after < 0 || !is_administrator(actor).await? {
        return Err(laravel::abort(403));
    }
    let owner = i64::try_from(actor.id)?;
    let rows=db::query!("SELECT u.id,u.name,u.email,u.email_verified_at IS NOT NULL AS verified,EXISTS(SELECT 1 FROM account_administrators a WHERE a.user_id=u.id) AS administrator FROM users u WHERE u.id>{after} AND EXISTS(SELECT 1 FROM account_administrators a JOIN users x ON x.id=a.user_id WHERE x.id={owner} AND x.email_verified_at IS NOT NULL) ORDER BY u.id LIMIT 51").select().await?;
    let mut users = Vec::new();
    for row in rows {
        let id = row.try_get::<i64>("id")?;
        users.push(ManagedUser {
            id: id.to_string(),
            name: row.try_get("name")?,
            email: row.try_get("email")?,
            verified: row.try_get("verified")?,
            administrator: row.try_get("administrator")?,
            current: id == owner,
        });
    }
    let next = if users.len() > 50 {
        users.truncate(50);
        users.last().map(|u| u.id.clone())
    } else {
        None
    };
    Ok((users, next))
}

// Restrict initial web administration to other ordinary accounts, no role or password mutation.
pub(in crate::domains::identity) async fn update_user(
    actor: &User,
    target: i64,
    name: String,
    verify: bool,
    password: &Password,
) -> laravel::Result<()> {
    let owner = i64::try_from(actor.id)?;
    let name = name.trim();
    if target <= 0
        || owner == target
        || name.is_empty()
        || name.chars().count() > 255
        || !is_administrator(actor).await?
        || !laravel::hash::check(password, &actor.password).await
    {
        return Err(laravel::abort(403));
    }
    db::transaction(async |_| {
        let row=db::query!("SELECT u.password FROM users u JOIN account_administrators a ON a.user_id=u.id WHERE u.id={owner} AND u.email_verified_at IS NOT NULL FOR SHARE OF u,a").select_one().await?.ok_or_else(||laravel::abort(403))?;
        if row.try_get::<String>("password")? != actor.password.as_str() {return Err(laravel::abort(403));}
        let row=db::query!("SELECT id FROM users WHERE id={target} FOR UPDATE").select_one().await?.ok_or_else(||laravel::abort(404))?;
        let _:i64=row.try_get("id")?;
        if db::query!("SELECT EXISTS(SELECT 1 FROM account_administrators WHERE user_id={target})").scalar::<bool>().await? == Some(true) {return Err(laravel::abort(403));}
        db::query!("UPDATE users SET name={name},email_verified_at=CASE WHEN {verify} THEN COALESCE(email_verified_at,clock_timestamp()) ELSE email_verified_at END,updated_at=clock_timestamp() WHERE id={target}").update().await?;
        Ok::<_,laravel::Error>(())
    }).await?;
    tracing::info!(
        actor_id = owner,
        target_id = target,
        manual_verification = verify,
        event = "administrator_user_updated",
        "Account security event"
    );
    Ok(())
}
