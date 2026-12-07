use crate::domains::protection::actions::devices as actions;
use crate::domains::protection::dto::devices::{RegisterDeviceInput, TrustRecipientInput};
use crate::models::User;
use laravel::prelude::*;
use serde::Serialize;

fn json(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
    Ok(Response::new(serde_json::to_string(&value)?)
        .with_status(status)
        .with_header("Content-Type", "application/json")
        .with_header("Cache-Control", "private, no-store"))
}

fn parse_id(raw: &str) -> laravel::Result<i64> {
    let id = raw
        .parse::<i64>()
        .map_err(|_| laravel::abort_with(422, "Invalid identifier."))?;
    if id <= 0 {
        return Err(laravel::abort_with(422, "Invalid identifier."));
    }
    Ok(id)
}

#[laravel::input]
#[validate(authenticated)]
pub struct RegisterDevicePayload {
    #[validate(required, max_length(80))]
    name: String,
    #[validate(required, max_length(64))]
    fingerprint: String,
    #[validate(required, max_length(2048))]
    public_key_spki: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct VerifyDevicePayload {
    #[validate(required, max_length(64))]
    proof_digest: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct TrustRecipientPayload {
    #[validate(required, min_value(1))]
    recipient_user_id: i64,
    #[validate(required, min_value(1))]
    recipient_device_id: i64,
    #[validate(required, max_length(64))]
    verified_fingerprint: String,
    #[validate(max_length(80))]
    label: Option<String>,
}

pub async fn index_devices(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_devices(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn store_device(
    user: Authenticated<User>,
    Valid(input): Valid<RegisterDevicePayload>,
) -> laravel::Result<Response> {
    let created = actions::register_device(
        &user,
        RegisterDeviceInput {
            name: input.name,
            fingerprint: input.fingerprint,
            public_key_spki: input.public_key_spki,
        },
    )
    .await?;
    json(created, StatusCode::CREATED)
}

pub async fn verify_device(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<VerifyDevicePayload>,
) -> laravel::Result<Response> {
    let verified = actions::verify_device_proof(&user, parse_id(&id)?, &input.proof_digest).await?;
    json(verified, StatusCode::OK)
}

pub async fn rotate_device(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<RegisterDevicePayload>,
) -> laravel::Result<Response> {
    let rotated = actions::rotate_device(
        &user,
        parse_id(&id)?,
        RegisterDeviceInput {
            name: input.name,
            fingerprint: input.fingerprint,
            public_key_spki: input.public_key_spki,
        },
    )
    .await?;
    json(rotated, StatusCode::CREATED)
}

pub async fn destroy_device(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let revoked = actions::revoke_device(&user, parse_id(&id)?).await?;
    json(revoked, StatusCode::OK)
}

pub async fn index_trusted_recipients(user: Authenticated<User>) -> laravel::Result<Response> {
    let data = actions::list_trusted_recipients(&user).await?;
    json(serde_json::json!({ "data": data }), StatusCode::OK)
}

pub async fn store_trusted_recipient(
    user: Authenticated<User>,
    Valid(input): Valid<TrustRecipientPayload>,
) -> laravel::Result<Response> {
    let created = actions::trust_recipient_device(
        &user,
        TrustRecipientInput {
            recipient_user_id: input.recipient_user_id,
            recipient_device_id: input.recipient_device_id,
            verified_fingerprint: input.verified_fingerprint,
            label: input.label,
        },
    )
    .await?;
    json(created, StatusCode::CREATED)
}

pub async fn destroy_trusted_recipient(
    user: Authenticated<User>,
    Params(id): Params<String>,
) -> laravel::Result<Response> {
    actions::revoke_trusted_recipient(&user, parse_id(&id)?).await?;
    json(serde_json::json!({ "revoked": true }), StatusCode::OK)
}
