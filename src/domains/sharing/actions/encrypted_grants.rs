//! Recipient-device-pinned encrypted sharing grants with atomic replay-nonce rotation and revocation.
use crate::domains::protection::dto::devices::{constant_time_eq, encode_hex};
use crate::domains::sharing::dto::encrypted_grants::{
    ConsumedEncryptedGrant, CreateEncryptedGrantInput, EncryptedGrantLists, EncryptedGrantSummary, WrappedKeyEnvelope,
    validate_encrypted_grant, validate_replay_nonce,
};
use crate::domains::{catalog, identity};
use crate::models::User;
use laravel::db;

fn generate_replay_nonce() -> laravel::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| std::io::Error::other("randomness unavailable"))?;
    Ok(encode_hex(&bytes))
}

fn map_grant_row(row: &laravel::db::AnyRow) -> laravel::Result<EncryptedGrantSummary> {
    let envelope_json: String = row.try_get("envelope_json")?;
    let wrapped_key_envelope: WrappedKeyEnvelope = serde_json::from_str(&envelope_json)?;
    Ok(EncryptedGrantSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        owner_id: row.try_get::<i64>("owner_id")?.to_string(),
        file_id: row.try_get::<i64>("file_id")?.to_string(),
        recipient_user_id: row.try_get::<i64>("recipient_user_id")?.to_string(),
        recipient_device_id: row.try_get::<i64>("recipient_device_id")?.to_string(),
        recipient_fingerprint: row.try_get("recipient_fingerprint")?,
        header_b64: row.try_get("header_b64")?,
        wrapped_key_envelope,
        replay_nonce: row.try_get("replay_nonce")?,
        expires_at_unix: row.try_get("expires_at_unix")?,
        revoked_at_unix: row.try_get("revoked_at_unix")?,
        access_count: row.try_get("access_count")?,
    })
}

async fn load_grant(id: i64) -> laravel::Result<EncryptedGrantSummary> {
    let row = db::query!(
        "SELECT id, owner_id, file_id, recipient_user_id, recipient_device_id,
            trim(recipient_fingerprint) AS recipient_fingerprint, header_b64,
            wrapped_key_envelope::text AS envelope_json, trim(replay_nonce) AS replay_nonce,
            floor(extract(epoch FROM expires_at))::bigint::text AS expires_at_unix,
            floor(extract(epoch FROM revoked_at))::bigint::text AS revoked_at_unix,
            access_count
         FROM sharing_encrypted_grants
         WHERE id = {id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Encrypted grant not found."))?;
    map_grant_row(&row)
}

pub async fn create_encrypted_grant(
    user: &User,
    input: CreateEncryptedGrantInput,
) -> laravel::Result<EncryptedGrantSummary> {
    let owner = identity::owner(user)?;
    if input.recipient_user_id == owner {
        return Err(laravel::abort_with(422, "Cannot issue an encrypted grant to yourself."));
    }
    let clean_fp = validate_encrypted_grant(&input)?;
    let envelope_json = serde_json::to_string(&input.wrapped_key_envelope)?;
    let replay_nonce = generate_replay_nonce()?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;

        let owns_file = db::query!(
            "SELECT 1 FROM files WHERE user_id = {owner} AND id = {input.file_id} AND deleted_at IS NULL LIMIT 1"
        )
        .scalar::<i32>()
        .await?
        .is_some();
        if !owns_file {
            return Err(laravel::abort_with(404, "Owned file not found."));
        }

        let trusted = db::query!(
            "SELECT d.status, trim(d.fingerprint) AS device_fp
             FROM protection_trusted_recipients r
             JOIN protection_devices d ON d.id = r.recipient_device_id
             WHERE r.user_id = {owner}
               AND r.recipient_user_id = {input.recipient_user_id}
               AND r.recipient_device_id = {input.recipient_device_id}
               AND r.revoked_at IS NULL"
        )
        .select_one()
        .await?
        .ok_or_else(|| {
            laravel::abort_with(
                403,
                "Recipient device must be explicitly verified and trusted before granting access.",
            )
        })?;

        let device_status: String = trusted.try_get("status")?;
        if device_status != "active" {
            return Err(laravel::abort_with(409, "Recipient device is not active."));
        }
        let actual_fp: String = trusted.try_get("device_fp")?;
        if !constant_time_eq(actual_fp.as_bytes(), clean_fp.as_bytes()) {
            return Err(laravel::abort_with(409, "Recipient device fingerprint mismatch."));
        }

        let grant_id = db::query!(
            "INSERT INTO sharing_encrypted_grants(
                owner_id, file_id, recipient_user_id, recipient_device_id, recipient_fingerprint,
                header_b64, wrapped_key_envelope, replay_nonce, expires_at
             )
             VALUES(
                {owner}, {input.file_id}, {input.recipient_user_id}, {input.recipient_device_id}, {clean_fp},
                {input.header_b64}, CAST({envelope_json} AS jsonb), {replay_nonce},
                clock_timestamp() + ({input.expires_in_seconds}::bigint * interval '1 second')
             )
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to issue encrypted grant."))?
        .try_get::<i64>("id")?;

        load_grant(grant_id).await
    })
    .await
}

pub async fn list_encrypted_grants(user: &User) -> laravel::Result<EncryptedGrantLists> {
    let actor = identity::owner(user)?;

    let out_rows = db::query!(
        "SELECT id, owner_id, file_id, recipient_user_id, recipient_device_id,
            trim(recipient_fingerprint) AS recipient_fingerprint, header_b64,
            wrapped_key_envelope::text AS envelope_json, trim(replay_nonce) AS replay_nonce,
            floor(extract(epoch FROM expires_at))::bigint::text AS expires_at_unix,
            floor(extract(epoch FROM revoked_at))::bigint::text AS revoked_at_unix,
            access_count
         FROM sharing_encrypted_grants
         WHERE owner_id = {actor}
         ORDER BY id DESC"
    )
    .select()
    .await?;

    let in_rows = db::query!(
        "SELECT g.id, g.owner_id, g.file_id, g.recipient_user_id, g.recipient_device_id,
            trim(g.recipient_fingerprint) AS recipient_fingerprint, g.header_b64,
            g.wrapped_key_envelope::text AS envelope_json, trim(g.replay_nonce) AS replay_nonce,
            floor(extract(epoch FROM g.expires_at))::bigint::text AS expires_at_unix,
            floor(extract(epoch FROM g.revoked_at))::bigint::text AS revoked_at_unix,
            g.access_count
         FROM sharing_encrypted_grants g
         JOIN protection_devices d ON d.id = g.recipient_device_id
         WHERE g.recipient_user_id = {actor}
           AND g.revoked_at IS NULL
           AND (g.expires_at IS NULL OR g.expires_at > clock_timestamp())
           AND d.status = 'active'
         ORDER BY g.id DESC"
    )
    .select()
    .await?;

    Ok(EncryptedGrantLists {
        outgoing: out_rows.iter().map(map_grant_row).collect::<laravel::Result<_>>()?,
        incoming: in_rows.iter().map(map_grant_row).collect::<laravel::Result<_>>()?,
    })
}

pub async fn consume_encrypted_grant(
    user: &User,
    grant_id: i64,
    replay_nonce: &str,
) -> laravel::Result<ConsumedEncryptedGrant> {
    let actor = identity::owner(user)?;
    if grant_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid encrypted grant identifier."));
    }
    let clean_nonce = validate_replay_nonce(replay_nonce)?;
    let next_nonce = generate_replay_nonce()?;

    db::transaction(async |_| {
        let row = db::query!(
            "SELECT g.recipient_user_id, trim(g.replay_nonce) AS current_nonce, g.access_count,
                (g.revoked_at IS NOT NULL) AS revoked,
                (g.expires_at IS NOT NULL AND g.expires_at <= clock_timestamp()) AS expired,
                d.status AS device_status
             FROM sharing_encrypted_grants g
             JOIN protection_devices d ON d.id = g.recipient_device_id
             WHERE g.id = {grant_id}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Encrypted grant not found."))?;

        let recipient_user_id: i64 = row.try_get("recipient_user_id")?;
        if recipient_user_id != actor {
            return Err(laravel::abort_with(404, "Encrypted grant not found."));
        }
        if row.try_get::<bool>("revoked")? {
            return Err(laravel::abort_with(410, "Encrypted grant has been revoked."));
        }
        if row.try_get::<bool>("expired")? {
            return Err(laravel::abort_with(410, "Encrypted grant has expired."));
        }
        if row.try_get::<String>("device_status")? != "active" {
            return Err(laravel::abort_with(403, "Recipient device is no longer active."));
        }

        let current_nonce: String = row.try_get("current_nonce")?;
        if !constant_time_eq(current_nonce.as_bytes(), clean_nonce.as_bytes()) {
            return Err(laravel::abort_with(409, "Encrypted grant replay nonce rejected."));
        }

        let next_count = row.try_get::<i32>("access_count")? + 1;
        db::query!(
            "UPDATE sharing_encrypted_grants
             SET replay_nonce = {next_nonce}, access_count = {next_count}
             WHERE id = {grant_id}"
        )
        .update()
        .await?;

        let grant = load_grant(grant_id).await?;
        Ok(ConsumedEncryptedGrant {
            grant,
            next_replay_nonce: next_nonce,
        })
    })
    .await
}

pub async fn revoke_encrypted_grant(user: &User, grant_id: i64) -> laravel::Result<EncryptedGrantSummary> {
    let owner = identity::owner(user)?;
    if grant_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid encrypted grant identifier."));
    }

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let affected = db::query!(
            "UPDATE sharing_encrypted_grants
             SET revoked_at = COALESCE(revoked_at, clock_timestamp())
             WHERE owner_id = {owner} AND id = {grant_id}"
        )
        .update()
        .await?;
        if affected == 0 {
            return Err(laravel::abort_with(404, "Encrypted grant not found."));
        }
        load_grant(grant_id).await
    })
    .await
}
