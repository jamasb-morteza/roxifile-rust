use crate::domains::sharing::actions::encrypted_grants as actions;
use crate::domains::sharing::dto::encrypted_grants::{CreateEncryptedGrantInput, WrappedKeyEnvelope};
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
pub struct WrappedKeyEnvelopePayload {
    #[validate(required)]
    version: u8,
    #[validate(required, max_length(32))]
    algorithm: String,
    #[allow(non_snake_case)]
    #[validate(required, max_length(1024))]
    wrappedKey: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct CreateEncryptedGrantPayload {
    #[validate(required, min_value(1))]
    file_id: i64,
    #[validate(required, min_value(1))]
    recipient_user_id: i64,
    #[validate(required, min_value(1))]
    recipient_device_id: i64,
    #[validate(required, max_length(64))]
    recipient_fingerprint: String,
    #[validate(required, max_length(128))]
    header_b64: String,
    #[validate(required)]
    wrapped_key_envelope: WrappedKeyEnvelopePayload,
    expires_in_seconds: Option<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ConsumeEncryptedGrantPayload {
    #[validate(required, max_length(64))]
    replay_nonce: String,
}

pub async fn index(user: Authenticated<User>) -> laravel::Result<Response> {
    let lists = actions::list_encrypted_grants(&user).await?;
    json(lists, StatusCode::OK)
}

pub async fn store(
    user: Authenticated<User>,
    Valid(input): Valid<CreateEncryptedGrantPayload>,
) -> laravel::Result<Response> {
    let grant = actions::create_encrypted_grant(
        &user,
        CreateEncryptedGrantInput {
            file_id: input.file_id,
            recipient_user_id: input.recipient_user_id,
            recipient_device_id: input.recipient_device_id,
            recipient_fingerprint: input.recipient_fingerprint,
            header_b64: input.header_b64,
            wrapped_key_envelope: WrappedKeyEnvelope {
                version: input.wrapped_key_envelope.version,
                algorithm: input.wrapped_key_envelope.algorithm,
                wrapped_key: input.wrapped_key_envelope.wrappedKey,
            },
            expires_in_seconds: input.expires_in_seconds,
        },
    )
    .await?;
    json(grant, StatusCode::CREATED)
}

pub async fn consume(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(input): Valid<ConsumeEncryptedGrantPayload>,
) -> laravel::Result<Response> {
    let res = actions::consume_encrypted_grant(&user, parse_id(&id)?, &input.replay_nonce).await?;
    json(res, StatusCode::OK)
}

pub async fn destroy(user: Authenticated<User>, Params(id): Params<String>) -> laravel::Result<Response> {
    let revoked = actions::revoke_encrypted_grant(&user, parse_id(&id)?).await?;
    json(revoked, StatusCode::OK)
}
