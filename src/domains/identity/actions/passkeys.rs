use super::super::services::passkeys as svc;
use super::administrators::record_audit_event;
use crate::models::User;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use laravel::auth::Auth;
use laravel::db;
use laravel::hash::Password;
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

pub(crate) async fn list_passkeys(user: &User) -> laravel::Result<Vec<PasskeySummary>> {
    let owner = i64::try_from(user.id)?;
    let rows = db::query!(
        "SELECT id, label, credential_id, sign_count, transports::text AS transports_json,
                floor(extract(epoch FROM last_used_at))::bigint AS last_used_at_unix,
                floor(extract(epoch FROM created_at))::bigint AS created_at_unix
         FROM account_passkeys
         WHERE user_id = {owner}
         ORDER BY id DESC
         LIMIT 25"
    )
    .select()
    .await?;

    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        let transports_raw: String = row.try_get("transports_json")?;
        let transports = serde_json::from_str::<Vec<String>>(&transports_raw).unwrap_or_default();
        out.push(PasskeySummary {
            id: row.try_get::<i64>("id")?.to_string(),
            label: row.try_get("label")?,
            credential_id: row.try_get("credential_id")?,
            sign_count: row.try_get("sign_count")?,
            transports,
            last_used_at_unix: row.try_get::<Option<i64>>("last_used_at_unix")?.map(|v| v.to_string()),
            created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
        });
    }
    Ok(out)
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

    db::query!(
        "INSERT INTO account_passkey_challenges (user_id, purpose, challenge_b64, expires_at)
         VALUES ({owner}, 'register', {challenge}, clock_timestamp() + make_interval(secs => {CHALLENGE_TTL_SECONDS}::double precision))"
    )
    .insert()
    .await?;

    let existing_rows = db::query!("SELECT credential_id FROM account_passkeys WHERE user_id = {owner} LIMIT 25")
        .select()
        .await?;
    let exclude_credentials = existing_rows
        .iter()
        .map(|row| {
            Ok(PasskeyDescriptor {
                kind: "public-key".to_owned(),
                id: row.try_get("credential_id")?,
            })
        })
        .collect::<laravel::Result<Vec<_>>>()?;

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
    let transports_json = serde_json::to_string(&transports)?;
    let challenge_trimmed = dto.challenge.trim().to_owned();

    let row = db::transaction(async |_| {
        let consumed = db::query!(
            "UPDATE account_passkey_challenges
             SET consumed_at = clock_timestamp()
             WHERE challenge_b64 = {challenge_trimmed}
               AND user_id = {owner}
               AND purpose = 'register'
               AND consumed_at IS NULL
               AND expires_at > clock_timestamp()"
        )
        .update()
        .await?;
        if consumed == 0 {
            return Err(laravel::abort_with(
                403,
                "Invalid or expired WebAuthn registration challenge.",
            ));
        }

        let exists = db::query!("SELECT EXISTS(SELECT 1 FROM account_passkeys WHERE credential_id = {credential_id})")
            .scalar::<bool>()
            .await?;
        if exists == Some(true) {
            return Err(laravel::abort_with(409, "Passkey credential is already registered."));
        }

        let inserted = db::query!(
            "INSERT INTO account_passkeys (user_id, label, credential_id, public_key_spki_b64, transports)
             VALUES ({owner}, {label}, {credential_id}, {stored_pub_b64}, {transports_json}::jsonb)
             RETURNING id, label, credential_id, sign_count, transports::text AS transports_json,
                       floor(extract(epoch FROM last_used_at))::bigint AS last_used_at_unix,
                       floor(extract(epoch FROM created_at))::bigint AS created_at_unix"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to save passkey."))?;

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

    let t_json: String = row.try_get("transports_json")?;
    Ok(PasskeySummary {
        id: row.try_get::<i64>("id")?.to_string(),
        label: row.try_get("label")?,
        credential_id: row.try_get("credential_id")?,
        sign_count: row.try_get("sign_count")?,
        transports: serde_json::from_str(&t_json).unwrap_or_default(),
        last_used_at_unix: row.try_get::<Option<i64>>("last_used_at_unix")?.map(|v| v.to_string()),
        created_at_unix: row.try_get::<i64>("created_at_unix")?.to_string(),
    })
}

pub(crate) async fn delete_passkey(user: &User, passkey_id: i64, current_password: &Password) -> laravel::Result<()> {
    if passkey_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid passkey identifier."));
    }
    if !laravel::hash::check(current_password, &user.password).await {
        return Err(laravel::abort_with(403, "Current password does not match."));
    }
    let owner = i64::try_from(user.id)?;
    let deleted = db::query!("DELETE FROM account_passkeys WHERE id = {passkey_id} AND user_id = {owner}")
        .delete()
        .await?;
    if deleted == 0 {
        return Err(laravel::abort_with(404, "Passkey not found."));
    }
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
        let uid = db::query!("SELECT id FROM users WHERE lower(email) = {addr} AND suspended_at IS NULL LIMIT 1")
            .scalar::<i64>()
            .await?;
        let mut creds = Vec::new();
        if let Some(id) = uid {
            let rows = db::query!("SELECT credential_id FROM account_passkeys WHERE user_id = {id} LIMIT 25")
                .select()
                .await?;
            for r in rows {
                creds.push(PasskeyDescriptor {
                    kind: "public-key".to_owned(),
                    id: r.try_get("credential_id")?,
                });
            }
        }
        (uid, creds)
    } else {
        (None, Vec::new())
    };

    db::query!(
        "INSERT INTO account_passkey_challenges (user_id, purpose, challenge_b64, expires_at)
         VALUES ({target_uid}, 'authenticate', {challenge}, clock_timestamp() + make_interval(secs => {CHALLENGE_TTL_SECONDS}::double precision))"
    )
    .insert()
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

    let user_id = db::transaction(async |_| {
        let Some(challenge_row) = db::query!(
            "UPDATE account_passkey_challenges
             SET consumed_at = clock_timestamp()
             WHERE challenge_b64 = {challenge_trimmed}
               AND purpose = 'authenticate'
               AND consumed_at IS NULL
               AND expires_at > clock_timestamp()
             RETURNING user_id"
        )
        .select_one()
        .await?
        else {
            return Err(laravel::abort_with(
                403,
                "Invalid or expired WebAuthn sign-in challenge.",
            ));
        };
        let scoped_user_id: Option<i64> = challenge_row.try_get("user_id")?;

        let Some(cred_row) = db::query!(
            "SELECT p.id, p.user_id, p.public_key_spki_b64, p.sign_count,
                    u.suspended_at IS NOT NULL AS suspended
             FROM account_passkeys p
             JOIN users u ON u.id = p.user_id
             WHERE p.credential_id = {credential_id}
             LIMIT 1
             FOR UPDATE OF p"
        )
        .select_one()
        .await?
        else {
            return Err(laravel::abort_with(403, "Unknown passkey credential."));
        };

        let passkey_id: i64 = cred_row.try_get("id")?;
        let owner_id: i64 = cred_row.try_get("user_id")?;
        if let Some(expected_uid) = scoped_user_id
            && expected_uid != owner_id
        {
            return Err(laravel::abort_with(403, "Passkey does not match challenged account."));
        }
        if cred_row.try_get::<bool>("suspended")? {
            return Err(laravel::abort_with(403, "Account is suspended."));
        }

        let stored_pub_b64: String = cred_row.try_get("public_key_spki_b64")?;
        let stored_pub_bytes = svc::decode_b64_flexible(&stored_pub_b64)?;
        let stored_sign_count: i64 = cred_row.try_get("sign_count")?;
        let next_count = i64::from(new_sign_count);
        if stored_sign_count > 0 && next_count <= stored_sign_count {
            return Err(laravel::abort_with(403, "Passkey signature counter rollback rejected."));
        }

        svc::verify_assertion_signature(&stored_pub_bytes, &auth_data_bytes, &client_data_bytes, &sig_bytes)?;

        db::query!(
            "UPDATE account_passkeys
             SET sign_count = {next_count}, last_used_at = clock_timestamp()
             WHERE id = {passkey_id}"
        )
        .update()
        .await?;

        record_audit_event(
            Some(owner_id),
            Some(owner_id),
            "passkey_authenticated",
            "Authenticated via WebAuthn passkey",
            serde_json::json!({ "passkey_id": passkey_id }),
        )
        .await?;

        Ok(owner_id)
    })
    .await?;

    let user = User::find_or_fail(u64::try_from(user_id)?).await?;
    auth.login(&user).await?;
    Ok(user)
}
