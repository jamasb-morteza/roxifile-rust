use super::super::super::actions::administrators;
use crate::models::User;
use laravel::{
    hash::Password,
    inertia::{self, Page, props},
    prelude::*,
};

#[laravel::query]
pub struct Filters {
    after: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateUser {
    #[validate(required, max_length(255))]
    name: String,
    #[serde(default)]
    verify: bool,
    #[validate(required)]
    password: Password,
}

pub async fn index(actor: Authenticated<User>, Query(filters): Query<Filters>) -> laravel::Result<Page> {
    let after = filters
        .after
        .as_deref()
        .unwrap_or("0")
        .parse()
        .map_err(|_| laravel::abort(422))?;
    let (users, next) = administrators::list_users(&actor, after).await?;
    Ok(inertia::render("Admin/Users", props! {"users"=>users,"next"=>next}))
}

pub async fn update(
    actor: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<UpdateUser>,
) -> laravel::Result<Redirect> {
    let target = id.parse().map_err(|_| laravel::abort(422))?;
    administrators::update_user(&actor, target, form.name, form.verify, &form.password).await?;
    Ok(Redirect::back().with("status", "User updated."))
}
