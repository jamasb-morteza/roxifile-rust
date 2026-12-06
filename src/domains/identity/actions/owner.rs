use crate::models::User;

pub fn owner(user: &User) -> laravel::Result<i64> {
    i64::try_from(user.id).map_err(|_| laravel::abort_with(500, "Invalid owner."))
}
