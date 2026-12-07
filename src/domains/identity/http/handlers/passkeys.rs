use super::super::super::actions::passkeys::{self as actions, RegisterPasskeyDto, VerifyPasskeyDto};
use crate::models::User;
use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::prelude::*;
use serde::Serialize;

fn json_response(value: impl Serialize, status: StatusCode) -> laravel::Result<Response> {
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
pub struct PasskeyRegisterOptionsInput {
    #[validate(required, max_length(1024))]
    current_password: Password,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PasskeyRegisterInput {
    #[validate(required, max_length(100))]
    label: String,
    #[validate(required, max_length(128))]
    challenge: String,
    #[validate(required, max_length(512))]
    credential_id: String,
    #[validate(required, max_length(4096))]
    public_key_spki_b64: String,
    #[validate(required, max_length(8192))]
    client_data_b64: String,
    #[serde(default)]
    transports: Vec<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PasskeyDeleteInput {
    #[validate(required, max_length(1024))]
    current_password: Password,
}

#[laravel::input]
#[validate(anyone)]
pub struct PasskeyAuthOptionsInput {
    #[validate(max_length(255))]
    email: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct PasskeyVerifyInput {
    #[validate(required, max_length(128))]
    challenge: String,
    #[validate(required, max_length(512))]
    credential_id: String,
    #[validate(required, max_length(8192))]
    client_data_b64: String,
    #[validate(required, max_length(8192))]
    authenticator_data_b64: String,
    #[validate(required, max_length(1024))]
    signature_b64: String,
}

pub async fn list(user: Authenticated<User>) -> laravel::Result<Response> {
    let items = actions::list_passkeys(&user).await?;
    json_response(serde_json::json!({ "data": items }), StatusCode::OK)
}

pub async fn register_options(
    user: Authenticated<User>,
    Valid(form): Valid<PasskeyRegisterOptionsInput>,
) -> laravel::Result<Response> {
    let options = actions::begin_registration(&user, &form.current_password).await?;
    json_response(options, StatusCode::CREATED)
}

pub async fn register(
    user: Authenticated<User>,
    Valid(form): Valid<PasskeyRegisterInput>,
) -> laravel::Result<Response> {
    let saved = actions::finish_registration(
        &user,
        RegisterPasskeyDto {
            label: form.label,
            challenge: form.challenge,
            credential_id: form.credential_id,
            public_key_spki_b64: form.public_key_spki_b64,
            client_data_b64: form.client_data_b64,
            transports: form.transports,
        },
    )
    .await?;
    json_response(serde_json::json!({ "data": saved }), StatusCode::CREATED)
}

pub async fn destroy(
    user: Authenticated<User>,
    Params(id): Params<String>,
    Valid(form): Valid<PasskeyDeleteInput>,
) -> laravel::Result<Response> {
    let passkey_id = parse_id(&id)?;
    actions::delete_passkey(&user, passkey_id, &form.current_password).await?;
    json_response(serde_json::json!({ "deleted": true }), StatusCode::OK)
}

pub async fn auth_options(Valid(form): Valid<PasskeyAuthOptionsInput>) -> laravel::Result<Response> {
    let options = actions::begin_authentication(form.email.as_deref()).await?;
    json_response(options, StatusCode::OK)
}

pub async fn verify(auth: Auth<User>, Valid(form): Valid<PasskeyVerifyInput>) -> laravel::Result<Response> {
    let _user = actions::finish_authentication(
        auth,
        VerifyPasskeyDto {
            challenge: form.challenge,
            credential_id: form.credential_id,
            client_data_b64: form.client_data_b64,
            authenticator_data_b64: form.authenticator_data_b64,
            signature_b64: form.signature_b64,
        },
    )
    .await?;
    json_response(
        serde_json::json!({ "authenticated": true, "redirect": "/files" }),
        StatusCode::OK,
    )
}
