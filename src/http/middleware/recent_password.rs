use crate::models::User;
use laravel::http::{Next, middleware};
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const KEY: &str = "roxifile.account.password_confirmation";
const VALID_SECONDS: i64 = 300;

#[derive(Serialize, Deserialize)]
struct Confirmation {
    user_id: u64,
    session_id: String,
    password_fingerprint: [u8; 32],
    confirmed_at: i64,
}

fn fingerprint(user: &User) -> [u8; 32] {
    Sha256::digest(user.password.as_str().as_bytes()).into()
}

pub(crate) fn confirm(request: &Request, user: &User) -> laravel::Result<()> {
    let session = request.session()?;
    session.put(
        KEY,
        Confirmation {
            user_id: user.id,
            session_id: session.id(),
            password_fingerprint: fingerprint(user),
            confirmed_at: laravel::now().timestamp().as_second(),
        },
    );
    Ok(())
}

pub fn is_recent(request: &Request, user: &User) -> laravel::Result<bool> {
    let session = request.session()?;
    let Some(confirmation) = session.get::<Confirmation>(KEY) else {
        return Ok(false);
    };
    let elapsed = laravel::now()
        .timestamp()
        .as_second()
        .checked_sub(confirmation.confirmed_at);
    Ok(confirmation.user_id == user.id
        && confirmation.session_id == session.id()
        && confirmation.password_fingerprint == fingerprint(user)
        && elapsed.is_some_and(|age| (0..VALID_SECONDS).contains(&age)))
}

#[middleware]
pub async fn require_recent_password(request: Request, next: Next) -> laravel::Result<Response> {
    let Some(user) = request.user::<User>().await? else {
        return Err(laravel::abort_with(401, "Unauthenticated."));
    };
    if !is_recent(&request, &user)? {
        return Err(laravel::abort_with(403, "Recent password confirmation required."));
    }
    Ok(next.run(request).await)
}
