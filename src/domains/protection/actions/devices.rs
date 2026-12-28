//! Owner-scoped device identity registration, proof-of-possession, key rotation, revocation, and trusted recipients.
use base64::{Engine as _, engine::general_purpose::STANDARD};

use crate::domains::protection::dto::devices::{
    DeviceSummary, RegisterDeviceInput, TrustRecipientInput, TrustedRecipientSummary, compute_device_proof_digest,
    constant_time_eq, validate_device_name, validate_device_proof_digest, validate_fingerprint,
    validate_optional_label, validate_public_key_and_fingerprint,
};
use crate::domains::{catalog, identity};
use crate::models::{
    ProtectionDevice, ProtectionDevicePolicy, ProtectionDeviceStatus, ProtectionTrustedRecipient,
    ProtectionTrustedRecipientPolicy, User,
};
use laravel::auth::Authorizable;
use laravel::db;
use laravel::model::{create, update};
use laravel::time::{Dates, Timestamp, ToSpan};

fn generate_challenge_nonce() -> laravel::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|_| std::io::Error::other("randomness unavailable"))?;
    Ok(STANDARD.encode(bytes))
}

fn status_as_str(status: ProtectionDeviceStatus) -> &'static str {
    match status {
        ProtectionDeviceStatus::PendingProof => "pending_proof",
        ProtectionDeviceStatus::Active => "active",
        ProtectionDeviceStatus::Rotated => "rotated",
        ProtectionDeviceStatus::Revoked => "revoked",
    }
}

fn map_device(d: ProtectionDevice) -> DeviceSummary {
    DeviceSummary {
        id: d.id.to_string(),
        name: d.name,
        fingerprint: d.fingerprint.trim().to_owned(),
        public_key_spki: d.public_key_spki,
        algorithm: d.algorithm,
        status: status_as_str(d.status).to_owned(),
        challenge_nonce: d.challenge_nonce,
        verified_at_unix: d.verified_at.map(|ts| ts.as_second().to_string()),
        revoked_at_unix: d.revoked_at.map(|ts| ts.as_second().to_string()),
        rotated_from_device_id: d.rotated_from_device_id.map(|v| v.to_string()),
    }
}

pub async fn list_devices(user: &User) -> laravel::Result<Vec<DeviceSummary>> {
    let _owner = identity::owner(user)?;
    let rows = user
        .protection_devices()
        .order_by(ProtectionDevice::id.desc())
        .get()
        .await?;
    Ok(rows.into_iter().map(map_device).collect())
}

pub async fn register_device(user: &User, input: RegisterDeviceInput) -> laravel::Result<DeviceSummary> {
    let owner = identity::owner(user)?;
    let name = validate_device_name(&input.name)?;
    let (spki, fingerprint) = validate_public_key_and_fingerprint(&input.public_key_spki, &input.fingerprint)?;
    let nonce = generate_challenge_nonce()?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let exists = ProtectionDevice::query()
            .filter(ProtectionDevice::user_id.eq(user.id))
            .filter(ProtectionDevice::fingerprint.eq(&fingerprint))
            .exists()
            .await?;
        if exists {
            return Err(laravel::abort_with(
                409,
                "Device key fingerprint is already registered.",
            ));
        }

        let device = create!(ProtectionDevice {
            user,
            name,
            fingerprint,
            public_key_spki: spki,
            algorithm: "RSA-OAEP-256".to_owned(),
            status: ProtectionDeviceStatus::PendingProof,
            challenge_nonce: Some(nonce),
            challenge_expires_at: Some(laravel::now().plus(10.minutes()).timestamp()),
        })
        .await?;

        Ok(map_device(device))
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
        let Some(mut device) = ProtectionDevice::find(device_id).await? else {
            return Err(laravel::abort_with(404, "Protection device not found."));
        };
        if !user.can(ProtectionDevicePolicy::update, &device).await? {
            return Err(laravel::abort_with(404, "Protection device not found."));
        }

        if device.status != ProtectionDeviceStatus::PendingProof {
            return Err(laravel::abort_with(
                409,
                "Device challenge is no longer pending verification.",
            ));
        }
        let now = laravel::now().timestamp();
        let unexpired = device.challenge_expires_at.is_some_and(|exp| exp > now);
        let Some(nonce) = device.challenge_nonce.as_deref().filter(|_| unexpired) else {
            return Err(laravel::abort_with(422, "Device verification challenge has expired."));
        };

        let expected = compute_device_proof_digest(owner, device.fingerprint.trim(), nonce);
        if !constant_time_eq(expected.as_bytes(), clean_proof.as_bytes()) {
            return Err(laravel::abort_with(422, "Device proof-of-possession digest mismatch."));
        }

        let verified_now = laravel::now().timestamp();
        update!(device {
            status: ProtectionDeviceStatus::Active,
            challenge_nonce: None::<String>,
            challenge_expires_at: None::<Timestamp>,
            verified_at: Some(verified_now),
            updated_at: laravel::now(),
        })
        .await?;

        Ok(map_device(device))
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
        let Some(mut old_device) = ProtectionDevice::find(old_device_id).await? else {
            return Err(laravel::abort_with(404, "Source device not found."));
        };
        if !user.can(ProtectionDevicePolicy::update, &old_device).await? {
            return Err(laravel::abort_with(404, "Source device not found."));
        }
        if old_device.status != ProtectionDeviceStatus::Active {
            return Err(laravel::abort_with(409, "Only active verified devices can be rotated."));
        }

        let exists = ProtectionDevice::query()
            .filter(ProtectionDevice::user_id.eq(user.id))
            .filter(ProtectionDevice::fingerprint.eq(&fingerprint))
            .exists()
            .await?;
        if exists {
            return Err(laravel::abort_with(
                409,
                "Replacement device fingerprint is already registered.",
            ));
        }

        update!(old_device {
            status: ProtectionDeviceStatus::Rotated,
            updated_at: laravel::now(),
        })
        .await?;

        let new_device = create!(ProtectionDevice {
            user,
            name,
            fingerprint,
            public_key_spki: spki,
            algorithm: "RSA-OAEP-256".to_owned(),
            status: ProtectionDeviceStatus::PendingProof,
            challenge_nonce: Some(nonce),
            challenge_expires_at: Some(laravel::now().plus(10.minutes()).timestamp()),
            rotated_from_device_id: Some(old_device_id),
        })
        .await?;

        Ok(map_device(new_device))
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
        let Some(mut device) = ProtectionDevice::find(device_id).await? else {
            return Err(laravel::abort_with(404, "Protection device not found."));
        };
        if !user.can(ProtectionDevicePolicy::delete, &device).await? {
            return Err(laravel::abort_with(404, "Protection device not found."));
        }

        if device.status != ProtectionDeviceStatus::Revoked {
            let revoked_now = laravel::now().timestamp();
            update!(device {
                status: ProtectionDeviceStatus::Revoked,
                challenge_nonce: None::<String>,
                challenge_expires_at: None::<Timestamp>,
                revoked_at: Some(revoked_now),
                updated_at: laravel::now(),
            })
            .await?;

            update!(ProtectionTrustedRecipient::query().filter(
                ProtectionTrustedRecipient::recipient_device_id.eq(device_id)
                    & ProtectionTrustedRecipient::revoked_at.is_null(),
            ) {
                revoked_at: Some(revoked_now),
            })
            .await?;
        }

        Ok(map_device(device))
    })
    .await
}

pub async fn list_trusted_recipients(user: &User) -> laravel::Result<Vec<TrustedRecipientSummary>> {
    let _owner = identity::owner(user)?;
    let rows = ProtectionTrustedRecipient::query()
        .filter(ProtectionTrustedRecipient::user_id.eq(user.id))
        .filter(ProtectionTrustedRecipient::active())
        .with(ProtectionTrustedRecipient::recipient_device)
        .order_by(ProtectionTrustedRecipient::id.desc())
        .get()
        .await?;

    Ok(rows
        .into_iter()
        .filter(|row| row.recipient_device.status == ProtectionDeviceStatus::Active)
        .map(|row| TrustedRecipientSummary {
            id: row.id.to_string(),
            recipient_user_id: row.recipient_user_id.to_string(),
            recipient_device_id: row.recipient_device_id.to_string(),
            verified_fingerprint: row.verified_fingerprint.trim().to_owned(),
            public_key_spki: row.recipient_device.public_key_spki.clone(),
            label: row.label,
            device_status: status_as_str(row.recipient_device.status).to_owned(),
        })
        .collect())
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
    let recipient_user_id = u64::try_from(input.recipient_user_id)
        .map_err(|_| laravel::abort_with(422, "Invalid recipient identifier."))?;
    let verified_fp = validate_fingerprint(&input.verified_fingerprint)?;
    let label = validate_optional_label(input.label.as_deref())?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let Some(target) = ProtectionDevice::find(input.recipient_device_id).await? else {
            return Err(laravel::abort_with(404, "Recipient device not found."));
        };

        if target.user_id != recipient_user_id {
            return Err(laravel::abort_with(404, "Recipient device not found."));
        }
        if target.status != ProtectionDeviceStatus::Active {
            return Err(laravel::abort_with(409, "Recipient device is not verified and active."));
        }
        if !constant_time_eq(target.fingerprint.trim().as_bytes(), verified_fp.as_bytes()) {
            return Err(laravel::abort_with(
                409,
                "Verified fingerprint does not match recipient device.",
            ));
        }

        let trust = if let Some(mut existing) = ProtectionTrustedRecipient::query()
            .filter(ProtectionTrustedRecipient::user_id.eq(user.id))
            .filter(ProtectionTrustedRecipient::recipient_device_id.eq(input.recipient_device_id))
            .first()
            .await?
        {
            update!(existing {
                verified_fingerprint: verified_fp.clone(),
                label: label.clone(),
                trusted_at: laravel::now(),
                revoked_at: None::<Timestamp>,
            })
            .await?;
            existing
        } else {
            create!(ProtectionTrustedRecipient {
                user,
                recipient_user_id,
                recipient_device_id: input.recipient_device_id,
                verified_fingerprint: verified_fp.clone(),
                label: label.clone(),
            })
            .await?
        };

        Ok(TrustedRecipientSummary {
            id: trust.id.to_string(),
            recipient_user_id: input.recipient_user_id.to_string(),
            recipient_device_id: input.recipient_device_id.to_string(),
            verified_fingerprint: verified_fp,
            public_key_spki: target.public_key_spki.clone(),
            label,
            device_status: status_as_str(target.status).to_owned(),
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
        let Some(mut trust) = ProtectionTrustedRecipient::find(trust_id).await? else {
            return Err(laravel::abort_with(404, "Trusted recipient entry not found."));
        };
        if !user.can(ProtectionTrustedRecipientPolicy::delete, &trust).await? || trust.revoked_at.is_some() {
            return Err(laravel::abort_with(404, "Trusted recipient entry not found."));
        }
        update!(trust {
            revoked_at: Some(laravel::now().timestamp()),
        })
        .await?;
        Ok(())
    })
    .await
}
