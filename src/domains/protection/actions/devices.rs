//! Owner-scoped device identity registration, proof-of-possession, key rotation, revocation, and trusted recipients.
use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::domains::protection::dto::devices::{
    DeviceSummary, RegisterDeviceInput, TrustRecipientInput, TrustedRecipientSummary, compute_device_proof_digest,
    constant_time_eq, validate_device_name, validate_device_proof_digest, validate_fingerprint,
    validate_optional_label, validate_public_key_and_fingerprint,
};
use crate::domains::{catalog, identity};
use crate::models::User;
use laravel::db;

fn generate_challenge_nonce() -> laravel::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| std::io::Error::other("randomness unavailable"))?;
    Ok(STANDARD.encode(bytes))
}

fn map_device_row(row: &laravel::db::AnyRow) -> laravel::Result<DeviceSummary> {
    Ok(DeviceSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        name: row.try_get("name")?,
        fingerprint: row.try_get("fingerprint")?,
        public_key_spki: row.try_get("public_key_spki")?,
        algorithm: row.try_get("algorithm")?,
        status: row.try_get("status")?,
        challenge_nonce: row.try_get("challenge_nonce")?,
        verified_at_unix: row.try_get("verified_at_unix")?,
        revoked_at_unix: row.try_get("revoked_at_unix")?,
        rotated_from_device_id: row
            .try_get::<Option<i64>>("rotated_from_device_id")?
            .map(|v| v.to_string()),
    })
}

async fn load_device(owner: i64, id: i64) -> laravel::Result<DeviceSummary> {
    let row = db::query!(
        "SELECT id, name, trim(fingerprint) AS fingerprint, public_key_spki, algorithm, status, challenge_nonce,
            floor(extract(epoch FROM verified_at))::bigint::text AS verified_at_unix,
            floor(extract(epoch FROM revoked_at))::bigint::text AS revoked_at_unix,
            rotated_from_device_id
         FROM protection_devices
         WHERE user_id = {owner} AND id = {id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Protection device not found."))?;
    map_device_row(&row)
}

pub async fn list_devices(user: &User) -> laravel::Result<Vec<DeviceSummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT id, name, trim(fingerprint) AS fingerprint, public_key_spki, algorithm, status, challenge_nonce,
            floor(extract(epoch FROM verified_at))::bigint::text AS verified_at_unix,
            floor(extract(epoch FROM revoked_at))::bigint::text AS revoked_at_unix,
            rotated_from_device_id
         FROM protection_devices
         WHERE user_id = {owner}
         ORDER BY id DESC"
    )
    .select()
    .await?;
    rows.iter().map(map_device_row).collect()
}

pub async fn register_device(user: &User, input: RegisterDeviceInput) -> laravel::Result<DeviceSummary> {
    let owner = identity::owner(user)?;
    let name = validate_device_name(&input.name)?;
    let (spki, fingerprint) = validate_public_key_and_fingerprint(&input.public_key_spki, &input.fingerprint)?;
    let nonce = generate_challenge_nonce()?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let exists = db::query!(
            "SELECT 1 FROM protection_devices WHERE user_id = {owner} AND fingerprint = {fingerprint} LIMIT 1"
        )
        .scalar::<i32>()
        .await?;
        if exists.is_some() {
            return Err(laravel::abort_with(409, "Device key fingerprint is already registered."));
        }

        let id = db::query!(
            "INSERT INTO protection_devices (user_id, name, fingerprint, public_key_spki, algorithm, status, challenge_nonce, challenge_expires_at)
             VALUES ({owner}, {name}, {fingerprint}, {spki}, 'RSA-OAEP-256', 'pending_proof', {nonce}, clock_timestamp() + interval '10 minutes')
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "Failed to register protection device."))?
        .try_get::<i64>("id")?;

        load_device(owner, id).await
    })
    .await
}

pub async fn verify_device_proof(user: &User, device_id: i64, proof_digest: &str) -> laravel::Result<DeviceSummary> {
    let owner = identity::owner(user)?;
    if device_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid device identifier."));
    }
    let clean_proof = validate_device_proof_digest(proof_digest)?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let row = db::query!(
            "SELECT trim(fingerprint) AS fingerprint, status, challenge_nonce,
                (challenge_expires_at IS NOT NULL AND challenge_expires_at > clock_timestamp()) AS unexpired
             FROM protection_devices
             WHERE user_id = {owner} AND id = {device_id}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Protection device not found."))?;

        let status: String = row.try_get("status")?;
        if status != "pending_proof" {
            return Err(laravel::abort_with(409, "Device challenge is no longer pending verification."));
        }
        let unexpired: bool = row.try_get("unexpired")?;
        let nonce: Option<String> = row.try_get("challenge_nonce")?;
        let Some(nonce) = nonce.filter(|_| unexpired) else {
            return Err(laravel::abort_with(422, "Device verification challenge has expired."));
        };

        let fingerprint: String = row.try_get("fingerprint")?;
        let expected = compute_device_proof_digest(owner, &fingerprint, &nonce);
        if !constant_time_eq(expected.as_bytes(), clean_proof.as_bytes()) {
            return Err(laravel::abort_with(422, "Device proof-of-possession digest mismatch."));
        }

        db::query!(
            "UPDATE protection_devices
             SET status = 'active', challenge_nonce = NULL, challenge_expires_at = NULL, verified_at = clock_timestamp(), updated_at = clock_timestamp()
             WHERE user_id = {owner} AND id = {device_id}"
        )
        .update()
        .await?;

        load_device(owner, device_id).await
    })
    .await
}

pub async fn rotate_device(
    user: &User,
    old_device_id: i64,
    input: RegisterDeviceInput,
) -> laravel::Result<DeviceSummary> {
    let owner = identity::owner(user)?;
    if old_device_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid device identifier."));
    }
    let name = validate_device_name(&input.name)?;
    let (spki, fingerprint) = validate_public_key_and_fingerprint(&input.public_key_spki, &input.fingerprint)?;
    let nonce = generate_challenge_nonce()?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let old_status = db::query!(
            "SELECT status FROM protection_devices WHERE user_id = {owner} AND id = {old_device_id} FOR UPDATE"
        )
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Source device not found."))?;
        if old_status != "active" {
            return Err(laravel::abort_with(409, "Only active verified devices can be rotated."));
        }

        let exists = db::query!(
            "SELECT 1 FROM protection_devices WHERE user_id = {owner} AND fingerprint = {fingerprint} LIMIT 1"
        )
        .scalar::<i32>()
        .await?;
        if exists.is_some() {
            return Err(laravel::abort_with(409, "Replacement device fingerprint is already registered."));
        }

        db::query!(
            "UPDATE protection_devices
             SET status = 'rotated', updated_at = clock_timestamp()
             WHERE user_id = {owner} AND id = {old_device_id}"
        )
        .update()
        .await?;

        let new_id = db::query!(
            "INSERT INTO protection_devices (user_id, name, fingerprint, public_key_spki, algorithm, status, challenge_nonce, challenge_expires_at, rotated_from_device_id)
             VALUES ({owner}, {name}, {fingerprint}, {spki}, 'RSA-OAEP-256', 'pending_proof', {nonce}, clock_timestamp() + interval '10 minutes', {old_device_id})
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "Failed to insert replacement device."))?
        .try_get::<i64>("id")?;

        load_device(owner, new_id).await
    })
    .await
}

pub async fn revoke_device(user: &User, device_id: i64) -> laravel::Result<DeviceSummary> {
    let owner = identity::owner(user)?;
    if device_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid device identifier."));
    }

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let status = db::query!(
            "SELECT status FROM protection_devices WHERE user_id = {owner} AND id = {device_id} FOR UPDATE"
        )
        .scalar::<String>()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Protection device not found."))?;

        if status != "revoked" {
            db::query!(
                "UPDATE protection_devices
                 SET status = 'revoked', challenge_nonce = NULL, challenge_expires_at = NULL, revoked_at = clock_timestamp(), updated_at = clock_timestamp()
                 WHERE user_id = {owner} AND id = {device_id}"
            )
            .update()
            .await?;

            db::query!(
                "UPDATE protection_trusted_recipients
                 SET revoked_at = clock_timestamp()
                 WHERE recipient_device_id = {device_id} AND revoked_at IS NULL"
            )
            .update()
            .await?;
        }

        load_device(owner, device_id).await
    })
    .await
}

pub async fn list_trusted_recipients(user: &User) -> laravel::Result<Vec<TrustedRecipientSummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT r.id, r.recipient_user_id, r.recipient_device_id, trim(r.verified_fingerprint) AS verified_fingerprint, r.label, d.status AS device_status
         FROM protection_trusted_recipients r
         JOIN protection_devices d ON d.id = r.recipient_device_id
         WHERE r.user_id = {owner} AND r.revoked_at IS NULL AND d.status = 'active'
         ORDER BY r.id DESC"
    )
    .select()
    .await?;

    rows.iter()
        .map(|row| {
            Ok(TrustedRecipientSummary {
                id: row.try_get::<i64>("id")?.to_string(),
                recipient_user_id: row.try_get::<i64>("recipient_user_id")?.to_string(),
                recipient_device_id: row.try_get::<i64>("recipient_device_id")?.to_string(),
                verified_fingerprint: row.try_get("verified_fingerprint")?,
                label: row.try_get("label")?,
                device_status: row.try_get("device_status")?,
            })
        })
        .collect()
}

pub async fn trust_recipient_device(
    user: &User,
    input: TrustRecipientInput,
) -> laravel::Result<TrustedRecipientSummary> {
    let owner = identity::owner(user)?;
    if input.recipient_user_id <= 0 || input.recipient_device_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid recipient or device identifier."));
    }
    if input.recipient_user_id == owner {
        return Err(laravel::abort_with(422, "Cannot add own device as trusted recipient."));
    }
    let verified_fp = validate_fingerprint(&input.verified_fingerprint)?;
    let label = validate_optional_label(input.label.as_deref())?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let target = db::query!(
            "SELECT user_id, trim(fingerprint) AS fingerprint, status
             FROM protection_devices
             WHERE id = {input.recipient_device_id}"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Recipient device not found."))?;

        let device_owner: i64 = target.try_get("user_id")?;
        if device_owner != input.recipient_user_id {
            return Err(laravel::abort_with(404, "Recipient device not found."));
        }
        let status: String = target.try_get("status")?;
        if status != "active" {
            return Err(laravel::abort_with(409, "Recipient device is not verified and active."));
        }
        let actual_fp: String = target.try_get("fingerprint")?;
        if !constant_time_eq(actual_fp.as_bytes(), verified_fp.as_bytes()) {
            return Err(laravel::abort_with(409, "Verified fingerprint does not match recipient device."));
        }

        let trust_id = db::query!(
            "INSERT INTO protection_trusted_recipients (user_id, recipient_user_id, recipient_device_id, verified_fingerprint, label)
             VALUES ({owner}, {input.recipient_user_id}, {input.recipient_device_id}, {verified_fp}, {label})
             ON CONFLICT (user_id, recipient_device_id)
             DO UPDATE SET verified_fingerprint = EXCLUDED.verified_fingerprint, label = EXCLUDED.label, trusted_at = clock_timestamp(), revoked_at = NULL
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(409, "Failed to store trusted recipient."))?
        .try_get::<i64>("id")?;

        Ok(TrustedRecipientSummary {
            id: trust_id.to_string(),
            recipient_user_id: input.recipient_user_id.to_string(),
            recipient_device_id: input.recipient_device_id.to_string(),
            verified_fingerprint: verified_fp,
            label,
            device_status: status,
        })
    })
    .await
}

pub async fn revoke_trusted_recipient(user: &User, trust_id: i64) -> laravel::Result<()> {
    let owner = identity::owner(user)?;
    if trust_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid trust identifier."));
    }

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let affected = db::query!(
            "UPDATE protection_trusted_recipients
             SET revoked_at = clock_timestamp()
             WHERE user_id = {owner} AND id = {trust_id} AND revoked_at IS NULL"
        )
        .update()
        .await?;

        if affected == 0 {
            return Err(laravel::abort_with(404, "Trusted recipient entry not found."));
        }
        Ok(())
    })
    .await
}
