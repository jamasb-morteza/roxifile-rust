//! Recipient-device-pinned encrypted sharing grants with atomic replay-nonce rotation and revocation.
use crate::domains::protection::dto::devices::{constant_time_eq, encode_hex};
use crate::domains::sharing::dto::encrypted_grants::{
    ConsumedEncryptedGrant, CreateEncryptedGrantInput, EncryptedGrantLists, EncryptedGrantSummary, WrappedKeyEnvelope,
    validate_encrypted_grant, validate_replay_nonce,
};
use crate::domains::{catalog, identity};
use crate::models::{
    File, ProtectionDeviceStatus, ProtectionTrustedRecipient, SharingEncryptedGrant, SharingEncryptedGrantPolicy, User,
};
use laravel::auth::Authorizable;
use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;

fn generate_replay_nonce() -> laravel::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| std::io::Error::other("randomness unavailable"))?;
    Ok(encode_hex(&bytes))
}

fn map_grant(grant: &SharingEncryptedGrant) -> laravel::Result<EncryptedGrantSummary> {
    let wrapped_key_envelope: WrappedKeyEnvelope = serde_json::from_value(grant.wrapped_key_envelope.clone())?;
    Ok(EncryptedGrantSummary {
        id: grant.id.to_string(),
        owner_id: grant.owner_id.to_string(),
        file_id: grant.file_id.to_string(),
        recipient_user_id: grant.recipient_user_id.to_string(),
        recipient_device_id: grant.recipient_device_id.to_string(),
        recipient_fingerprint: grant.recipient_fingerprint.trim().to_owned(),
        header_b64: grant.header_b64.clone(),
        wrapped_key_envelope,
        replay_nonce: grant.replay_nonce.trim().to_owned(),
        expires_at_unix: grant.expires_at.map(|ts| ts.as_second().to_string()),
        revoked_at_unix: grant.revoked_at.map(|ts| ts.as_second().to_string()),
        access_count: grant.access_count,
    })
}

async fn load_grant(id: i64) -> laravel::Result<EncryptedGrantSummary> {
    let grant = SharingEncryptedGrant::find(id)
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Encrypted grant not found."))?;
    map_grant(&grant)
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
    identity::require_feature_gate(owner, roxifile_core::billing::GatedFeature::AlwaysOnShareBridge).await?;
    let recipient_uid = u64::try_from(input.recipient_user_id)
        .map_err(|_| laravel::abort_with(422, "Invalid recipient user identifier."))?;
    let wrapped_value = serde_json::to_value(&input.wrapped_key_envelope)?;
    let replay_nonce = generate_replay_nonce()?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;

        let owns_file = File::query()
            .filter(File::user_id.eq(user.id) & File::id.eq(input.file_id) & File::deleted_at.is_null())
            .exists()
            .await?;
        if !owns_file {
            return Err(laravel::abort_with(404, "Owned file not found."));
        }

        let trusted = ProtectionTrustedRecipient::query()
            .filter(
                ProtectionTrustedRecipient::user_id.eq(user.id)
                    & ProtectionTrustedRecipient::recipient_user_id.eq(recipient_uid)
                    & ProtectionTrustedRecipient::recipient_device_id.eq(input.recipient_device_id)
                    & ProtectionTrustedRecipient::revoked_at.is_null(),
            )
            .with(ProtectionTrustedRecipient::recipient_device)
            .first()
            .await?
            .ok_or_else(|| {
                laravel::abort_with(
                    403,
                    "Recipient device must be explicitly verified and trusted before granting access.",
                )
            })?;

        let device = &trusted.recipient_device;
        if device.status != ProtectionDeviceStatus::Active {
            return Err(laravel::abort_with(409, "Recipient device is not active."));
        }
        if !constant_time_eq(device.fingerprint.trim().as_bytes(), clean_fp.as_bytes()) {
            return Err(laravel::abort_with(409, "Recipient device fingerprint mismatch."));
        }

        let now = laravel::now().timestamp();
        let expires_at = input
            .expires_in_seconds
            .map(|secs| {
                Timestamp::from_second(now.as_second().saturating_add(secs))
                    .map_err(|_| laravel::abort_with(422, "Invalid expiration duration."))
            })
            .transpose()?;
        let grant = create!(SharingEncryptedGrant {
            owner_id: user.id,
            file_id: input.file_id,
            recipient_user_id: recipient_uid,
            recipient_device_id: input.recipient_device_id,
            recipient_fingerprint: clean_fp,
            header_b64: input.header_b64,
            wrapped_key_envelope: wrapped_value,
            replay_nonce,
            expires_at,
            revoked_at: None,
            created_at: now,
        })
        .await?;

        map_grant(&grant)
    })
    .await
}

pub async fn list_encrypted_grants(user: &User) -> laravel::Result<EncryptedGrantLists> {
    let _ = identity::owner(user)?;

    let out_grants = SharingEncryptedGrant::query()
        .filter(SharingEncryptedGrant::owner_id.eq(user.id))
        .order_by(SharingEncryptedGrant::id.desc())
        .get()
        .await?;

    let now = laravel::now().timestamp();
    let in_grants = SharingEncryptedGrant::query()
        .filter(SharingEncryptedGrant::recipient_user_id.eq(user.id) & SharingEncryptedGrant::active())
        .with(SharingEncryptedGrant::recipient_device)
        .order_by(SharingEncryptedGrant::id.desc())
        .get()
        .await?;

    Ok(EncryptedGrantLists {
        outgoing: out_grants.iter().map(map_grant).collect::<laravel::Result<_>>()?,
        incoming: in_grants
            .iter()
            .filter(|g| {
                g.expires_at.is_none_or(|exp| exp > now) && g.recipient_device.status == ProtectionDeviceStatus::Active
            })
            .map(map_grant)
            .collect::<laravel::Result<_>>()?,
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
        let mut grant = SharingEncryptedGrant::find(grant_id)
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Encrypted grant not found."))?;
        if !user.can(SharingEncryptedGrantPolicy::delete, &grant).await? {
            return Err(laravel::abort_with(404, "Encrypted grant not found."));
        }
        if grant.revoked_at.is_none() {
            update!(grant {
                revoked_at: Some(laravel::now().timestamp()),
            })
            .await?;
        }
        map_grant(&grant)
    })
    .await
}
