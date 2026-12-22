use super::super::services::passkeys as svc;
use super::administrators::record_audit_event;
use crate::models::{AccountPasskey, AccountPasskeyChallenge, AccountPasskeyPolicy, User};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use laravel::auth::{Auth, Authorizable};
use laravel::db;
use laravel::hash::Password;
use laravel::model::{create, update};
use laravel::time::{Dates, ToSpan};
use serde::Serialize;

const CHALLENGE_TTL_SECONDS: i64 = 300;
const ALLOWED_TRANSPORTS: [&str; 5] = ["usb", "nfc", "ble", "internal", "hybrid"];

#[derive(Clone, Debug, Serialize)]
pub struct PasskeySummary {
    pub id: String,
    pub label: String,
    pub credential_id: String,
    pub sign_count: i64,
    pub transports: Vec<String>,
    pub last_used_at_unix: Option<String>,
    pub created_at_unix: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PasskeyRegistrationOptions {
    pub challenge: String,
    pub rp: PasskeyRpEntity,
    pub user: PasskeyUserEntity,
    pub pub_key_cred_params: Vec<PasskeyAlgParam>,
    pub exclude_credentials: Vec<PasskeyDescriptor>,
}

#[derive(Clone, Debug, Serialize)]
pub struct PasskeyRpEntity {
    pub name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PasskeyUserEntity {
    pub id: String,
    pub name: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PasskeyAlgParam {
    #[serde(rename = "type")]
    pub kind: String,
    pub alg: i32,
}

#[derive(Clone, Debug, Serialize)]
pub struct PasskeyDescriptor {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct PasskeyAssertionOptions {
    pub challenge: String,
    pub allow_credentials: Vec<PasskeyDescriptor>,
}

pub struct RegisterPasskeyDto {
    pub label: String,
    pub challenge: String,
    pub credential_id: String,
    pub public_key_spki_b64: String,
    pub client_data_b64: String,
    pub transports: Vec<String>,
}

pub struct VerifyPasskeyDto {
    pub challenge: String,
    pub credential_id: String,
    pub client_data_b64: String,
    pub authenticator_data_b64: String,
    pub signature_b64: String,
}

fn clean_label(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 100 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid passkey label."));
    }
    Ok(trimmed.to_owned())
}

fn clean_credential_id(raw: &str) -> laravel::Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > 512 || trimmed.chars().any(char::is_control) {
        return Err(laravel::abort_with(422, "Invalid passkey credential ID."));
    }
    Ok(trimmed.to_owned())
}

fn clean_transports(items: &[String]) -> Vec<String> {
    items
        .iter()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| ALLOWED_TRANSPORTS.contains(&s.as_str()))
        .take(5)
        .collect()
}

fn map_passkey(passkey: AccountPasskey) -> PasskeySummary {
    let transports = serde_json::from_value::<Vec<String>>(passkey.transports).unwrap_or_default();
    PasskeySummary {
        id: passkey.id.to_string(),
        label: passkey.label,
        credential_id: passkey.credential_id,
        sign_count: passkey.sign_count,
        transports,
        last_used_at_unix: passkey.last_used_at.map(|ts| ts.as_second().to_string()),
        created_at_unix: passkey.created_at.as_second().to_string(),
    }
}

pub(crate) async fn list_passkeys(user: &User) -> laravel::Result<Vec<PasskeySummary>> {
    let rows = user
        .passkeys()
        .order_by(AccountPasskey::id.desc())
        .limit(25)
        .get()
        .await?;
    Ok(rows.into_iter().map(map_passkey).collect())
}

pub(crate) async fn begin_registration(
    user: &User,
    current_password: &Password,
) -> laravel::Result<PasskeyRegistrationOptions> {
    if !laravel::hash::check(current_password, &user.password).await {
        return Err(laravel::abort_with(403, "Current password does not match."));
    }
    let owner = i64::try_from(user.id)?;
    let challenge = svc::generate_challenge_b64()?;

    create!(AccountPasskeyChallenge {
        user,
        purpose: "register",
        challenge_b64: &challenge,
        expires_at: laravel::now().plus(CHALLENGE_TTL_SECONDS.seconds()),
    })
    .await?;

    let existing_ids = user.passkeys().limit(25).pluck(AccountPasskey::credential_id).await?;
    let exclude_credentials = existing_ids
        .into_iter()
        .map(|id| PasskeyDescriptor {
            kind: "public-key".to_owned(),
            id,
        })
        .collect();

    Ok(PasskeyRegistrationOptions {
        challenge,
        rp: PasskeyRpEntity {
            name: "RoxiFile".to_owned(),
        },
        user: PasskeyUserEntity {
            id: URL_SAFE_NO_PAD.encode(owner.to_string().as_bytes()),
            name: user.email.clone(),
            display_name: user.name.clone(),
        },
        pub_key_cred_params: vec![PasskeyAlgParam {
            kind: "public-key".to_owned(),
            alg: -7, // ES256 (ECDSA P-256 SHA-256)
        }],
        exclude_credentials,
    })
}

pub(crate) async fn finish_registration(user: &User, dto: RegisterPasskeyDto) -> laravel::Result<PasskeySummary> {
    let owner = i64::try_from(user.id)?;
    let label = clean_label(&dto.label)?;
    let credential_id = clean_credential_id(&dto.credential_id)?;
    let client_data_bytes = svc::decode_b64_flexible(&dto.client_data_b64)?;
    svc::verify_client_data(&client_data_bytes, "webauthn.create", dto.challenge.trim())?;

    let pub_raw = svc::decode_b64_flexible(&dto.public_key_spki_b64)?;
    if svc::extract_p256_uncompressed_point(&pub_raw).is_none() {
        return Err(laravel::abort_with(
            422,
            "Only ECDSA P-256 passkeys (ES256) are supported.",
        ));
    }
    let stored_pub_b64 = URL_SAFE_NO_PAD.encode(&pub_raw);
    let transports = clean_transports(&dto.transports);
    let transports_json = serde_json::to_value(&transports)?;
    let challenge_trimmed = dto.challenge.trim().to_owned();

    let inserted = db::transaction(async |_| {
        let consumed = update!(AccountPasskeyChallenge::query().filter(
            AccountPasskeyChallenge::challenge_b64.eq(&challenge_trimmed)
                & AccountPasskeyChallenge::user_id.eq(Some(user.id))
                & AccountPasskeyChallenge::purpose.eq("register")
                & AccountPasskeyChallenge::consumed_at.is_null()
                & AccountPasskeyChallenge::expires_at.is_future()
        ) {
            consumed_at: laravel::now(),
        })
        .await?;
        if consumed == 0 {
            return Err(laravel::abort_with(
                403,
                "Invalid or expired WebAuthn registration challenge.",
            ));
        }

        let exists = AccountPasskey::query()
            .filter(AccountPasskey::credential_id.eq(&credential_id))
            .exists()
            .await?;
        if exists {
            return Err(laravel::abort_with(409, "Passkey credential is already registered."));
        }

        let inserted = create!(AccountPasskey {
            user,
            label: &label,
            credential_id,
            public_key_spki_b64: stored_pub_b64,
            transports: transports_json,
        })
        .await?;

        record_audit_event(
            Some(owner),
            Some(owner),
            "passkey_registered",
            "Registered WebAuthn passkey",
            serde_json::json!({ "label": label }),
        )
        .await?;

        Ok(inserted)
    })
    .await?;

    Ok(map_passkey(inserted))
}

pub(crate) async fn delete_passkey(user: &User, passkey_id: i64, current_password: &Password) -> laravel::Result<()> {
    if passkey_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid passkey identifier."));
    }
    if !laravel::hash::check(current_password, &user.password).await {
        return Err(laravel::abort_with(403, "Current password does not match."));
    }
    let Some(passkey) = AccountPasskey::find(passkey_id).await? else {
        return Err(laravel::abort_with(404, "Passkey not found."));
    };
    if !user.can(AccountPasskeyPolicy::delete, &passkey).await? {
        return Err(laravel::abort_with(404, "Passkey not found."));
    }
    passkey.delete().await?;
    let owner = i64::try_from(user.id)?;
    record_audit_event(
        Some(owner),
        Some(owner),
        "passkey_removed",
        "Removed WebAuthn passkey",
        serde_json::json!({ "passkey_id": passkey_id }),
    )
    .await?;
    Ok(())
}

pub(crate) async fn begin_authentication(email: Option<&str>) -> laravel::Result<PasskeyAssertionOptions> {
    let challenge = svc::generate_challenge_b64()?;
    let clean_email = email
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);

    let (target_uid, allow_credentials) = if let Some(addr) = clean_email {
        let user = User::query()
            .filter(User::active() & db::raw!("lower(email) = {addr}"))
            .first()
            .await?;
        let mut creds = Vec::new();
        let uid = if let Some(u) = user {
            let ids = u.passkeys().limit(25).pluck(AccountPasskey::credential_id).await?;
            for id in ids {
                creds.push(PasskeyDescriptor {
                    kind: "public-key".to_owned(),
                    id,
                });
            }
            Some(u.id)
        } else {
            None
        };
        (uid, creds)
    } else {
        (None, Vec::new())
    };

    AccountPasskeyChallenge::create()
        .user_id(target_uid)
        .purpose("authenticate")
        .challenge_b64(&challenge)
        .expires_at(laravel::now().plus(CHALLENGE_TTL_SECONDS.seconds()))
        .await?;

    Ok(PasskeyAssertionOptions {
        challenge,
        allow_credentials,
    })
}

pub(crate) async fn finish_authentication(auth: Auth<User>, dto: VerifyPasskeyDto) -> laravel::Result<User> {
    let credential_id = clean_credential_id(&dto.credential_id)?;
    let challenge_trimmed = dto.challenge.trim().to_owned();
    let client_data_bytes = svc::decode_b64_flexible(&dto.client_data_b64)?;
    svc::verify_client_data(&client_data_bytes, "webauthn.get", &challenge_trimmed)?;

    let auth_data_bytes = svc::decode_b64_flexible(&dto.authenticator_data_b64)?;
    let (_, new_sign_count) = svc::parse_authenticator_data(&auth_data_bytes)?;
    let sig_bytes = svc::decode_b64_flexible(&dto.signature_b64)?;

    let user = db::transaction(async |_| {
        let Some(mut challenge) = AccountPasskeyChallenge::query()
            .filter(
                AccountPasskeyChallenge::challenge_b64.eq(&challenge_trimmed)
                    & AccountPasskeyChallenge::purpose.eq("authenticate")
                    & AccountPasskeyChallenge::consumed_at.is_null()
                    & AccountPasskeyChallenge::expires_at.is_future(),
            )
            .lock_for_update()
            .first()
            .await?
        else {
            return Err(laravel::abort_with(
                403,
                "Invalid or expired WebAuthn sign-in challenge.",
            ));
        };
        let scoped_user_id = challenge.user_id;
        update!(challenge {
            consumed_at: laravel::now(),
        })
        .await?;

        let Some(mut passkey) = AccountPasskey::query()
            .filter(AccountPasskey::credential_id.eq(&credential_id))
            .lock_for_update()
            .with(AccountPasskey::user)
            .first()
            .await?
        else {
            return Err(laravel::abort_with(403, "Unknown passkey credential."));
        };

        let passkey_id = passkey.id;
        let owner_uid = passkey.user_id;
        if let Some(expected_uid) = scoped_user_id
            && expected_uid != owner_uid
        {
            return Err(laravel::abort_with(403, "Passkey does not match challenged account."));
        }
        if passkey.user.suspended_at.is_some() {
            return Err(laravel::abort_with(403, "Account is suspended."));
        }

        let stored_pub_bytes = svc::decode_b64_flexible(&passkey.public_key_spki_b64)?;
        let next_count = i64::from(new_sign_count);
        if passkey.sign_count > 0 && next_count <= passkey.sign_count {
            return Err(laravel::abort_with(403, "Passkey signature counter rollback rejected."));
        }

        svc::verify_assertion_signature(&stored_pub_bytes, &auth_data_bytes, &client_data_bytes, &sig_bytes)?;

        let owner_user = (*passkey.user).clone();
        update!(passkey {
            sign_count: next_count,
            last_used_at: laravel::now(),
        })
        .await?;

        let owner_i64 = i64::try_from(owner_uid)?;
        record_audit_event(
            Some(owner_i64),
            Some(owner_i64),
            "passkey_authenticated",
            "Authenticated via WebAuthn passkey",
            serde_json::json!({ "passkey_id": passkey_id }),
        )
        .await?;

        Ok(owner_user)
    })
    .await?;

    auth.login(&user).await?;
    Ok(user)
}
