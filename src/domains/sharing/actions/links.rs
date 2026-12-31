//! Owner-scoped share link lifecycle, atomic download limits, and independent save to personal library.
use crate::domains::sharing::dto::links::{
    AccessedShareResult, CreateShareLinkInput, CreatedShareLink, IncomingShareSummary, SaveRequestSummary,
    ShareLinkSummary, generate_opaque_token, hash_opaque_token, validate_copied_name, validate_create_link,
    validate_optional_password,
};
use crate::domains::{catalog, identity, storage};
use crate::models::{Directory, File, SharingLink, SharingLinkPolicy, SharingSaveRequest, User};
use laravel::auth::Authorizable;
use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;

fn map_link(link: &SharingLink) -> ShareLinkSummary {
    ShareLinkSummary {
        id: link.id.to_string(),
        target_kind: link.target_kind.clone(),
        target_id: link.target_id.to_string(),
        audience: link.audience.clone(),
        recipient_user_id: link.recipient_user_id.map(|v| v.to_string()),
        has_password: link.password_hash.is_some(),
        allow_download: link.allow_download,
        max_downloads: link.max_downloads,
        download_count: link.download_count,
        expires_at_unix: link.expires_at.map(|ts| ts.as_second().to_string()),
        revoked_at_unix: link.revoked_at.map(|ts| ts.as_second().to_string()),
    }
}

fn map_incoming(link: &SharingLink) -> IncomingShareSummary {
    IncomingShareSummary {
        id: link.id.to_string(),
        owner_id: link.owner_id.to_string(),
        target_kind: link.target_kind.clone(),
        target_id: link.target_id.to_string(),
        audience: link.audience.clone(),
        allow_download: link.allow_download,
        has_password: link.password_hash.is_some(),
        max_downloads: link.max_downloads,
        download_count: link.download_count,
        expires_at_unix: link.expires_at.map(|ts| ts.as_second().to_string()),
    }
}

pub async fn create_share_link(user: &User, input: CreateShareLinkInput) -> laravel::Result<CreatedShareLink> {
    let owner = identity::owner(user)?;
    validate_create_link(&input)?;
    let clean_pw = validate_optional_password(input.password.as_deref())?;
    identity::require_share_link_entitlement(owner, input.expires_in_seconds, clean_pw.is_some(), input.max_downloads)
        .await?;
    let password_hash = match clean_pw {
        Some(pw) => Some(laravel::hash::make(&pw).await?.into_string()),
        None => None,
    };
    let (token, token_hash) = generate_opaque_token()?;

    let recipient_uid = input
        .recipient_user_id
        .map(|id| {
            if id == owner {
                return Err(laravel::abort_with(422, "Cannot share directly with yourself."));
            }
            u64::try_from(id).map_err(|_| laravel::abort_with(422, "Invalid recipient user identifier."))
        })
        .transpose()?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let target_exists = if input.target_kind == "file" {
            File::query()
                .filter(File::user_id.eq(user.id) & File::id.eq(input.target_id) & File::deleted_at.is_null())
                .exists()
                .await?
        } else {
            Directory::query()
                .filter(
                    Directory::user_id.eq(user.id)
                        & Directory::id.eq(input.target_id)
                        & Directory::deleted_at.is_null(),
                )
                .exists()
                .await?
        };
        if !target_exists {
            return Err(laravel::abort_with(404, "Share target not found."));
        }

        if let Some(recipient_id) = recipient_uid {
            let recipient = User::find(recipient_id)
                .await?
                .ok_or_else(|| laravel::abort_with(404, "Recipient user not found."))?;
            if recipient.email_verified_at.is_none() {
                return Err(laravel::abort_with(
                    422,
                    "Recipient account email must be verified for direct sharing.",
                ));
            }
        }

        let now = laravel::now().timestamp();
        let expires_at = input
            .expires_in_seconds
            .map(|secs| {
                Timestamp::from_second(now.as_second().saturating_add(secs))
                    .map_err(|_| laravel::abort_with(422, "Invalid expiration duration."))
            })
            .transpose()?;
        let link = create!(SharingLink {
            owner_id: user.id,
            target_kind: input.target_kind,
            target_id: input.target_id,
            audience: input.audience,
            recipient_user_id: recipient_uid,
            token_hash,
            password_hash,
            expires_at,
            max_downloads: input.max_downloads,
            allow_download: input.allow_download,
            revoked_at: None,
            created_at: now,
            updated_at: now,
        })
        .await?;

        Ok(CreatedShareLink {
            link: map_link(&link),
            token,
        })
    })
    .await
}

pub async fn list_outgoing_shares(user: &User) -> laravel::Result<Vec<ShareLinkSummary>> {
    let _ = identity::owner(user)?;
    let links = SharingLink::query()
        .filter(SharingLink::owner_id.eq(user.id))
        .order_by(SharingLink::id.desc())
        .get()
        .await?;
    Ok(links.iter().map(map_link).collect())
}

pub async fn list_incoming_shares(user: &User) -> laravel::Result<Vec<IncomingShareSummary>> {
    let _ = identity::owner(user)?;
    let now = laravel::now().timestamp();
    let links = SharingLink::query()
        .filter(SharingLink::recipient_user_id.eq(Some(user.id)) & SharingLink::active())
        .order_by(SharingLink::id.desc())
        .get()
        .await?;

    Ok(links
        .iter()
        .filter(|link| link.expires_at.is_none_or(|exp| exp > now))
        .map(map_incoming)
        .collect())
}

pub async fn revoke_share_link(user: &User, link_id: i64) -> laravel::Result<ShareLinkSummary> {
    let owner = identity::owner(user)?;
    if link_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid share link identifier."));
    }

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let mut link = SharingLink::find(link_id)
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Share link not found."))?;
        if !user.can(SharingLinkPolicy::delete, &link).await? {
            return Err(laravel::abort_with(404, "Share link not found."));
        }
        let now = laravel::now().timestamp();
        update!(link {
            revoked_at: Some(link.revoked_at.unwrap_or(now)),
            updated_at: now,
        })
        .await?;
        Ok(map_link(&link))
    })
    .await
}

pub async fn access_share_link(
    actor: Option<&User>,
    token: &str,
    password: Option<&str>,
    consume_download: bool,
) -> laravel::Result<AccessedShareResult> {
    let token_hash = hash_opaque_token(token)?;
    let actor_id = actor.map(identity::owner).transpose()?;

    db::transaction(async |_| {
        let row = db::query!(
            "SELECT id, owner_id, target_kind, target_id, audience, recipient_user_id,
                password_hash, allow_download, max_downloads, download_count,
                (revoked_at IS NOT NULL) AS revoked,
                (expires_at IS NOT NULL AND expires_at <= clock_timestamp()) AS expired
             FROM sharing_links
             WHERE token_hash = {token_hash}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Share link not found."))?;

        if row.try_get::<bool>("revoked")? {
            return Err(laravel::abort_with(410, "Share link has been revoked."));
        }
        if row.try_get::<bool>("expired")? {
            return Err(laravel::abort_with(410, "Share link has expired."));
        }

        let audience: String = row.try_get("audience")?;
        let recipient_user_id: Option<i64> = row.try_get("recipient_user_id")?;
        if audience == "private" && actor_id.is_none() {
            return Err(laravel::abort_with(401, "Authentication required for private share link."));
        }
        if audience == "recipient" && actor_id != recipient_user_id {
            return Err(laravel::abort_with(403, "Share link is restricted to the designated recipient."));
        }

        let password_hash: Option<String> = row.try_get("password_hash")?;
        if let Some(hash) = password_hash {
            let supplied = password.unwrap_or("");
            if supplied.is_empty() || !laravel::hash::check(supplied, &hash).await {
                return Err(laravel::abort_with(403, "Share password is missing or incorrect."));
            }
        }

        let id: i64 = row.try_get("id")?;
        let owner_id: i64 = row.try_get("owner_id")?;
        if let Some(offer) = super::creator_offers::get_active_offer_for_share_link(id).await? {
            let offer_id = offer.offer_id.parse::<i64>().unwrap_or(0);
            let unlocked = match actor_id {
                Some(aid) if aid == owner_id => true,
                Some(aid) => super::creator_offers::has_completed_offer_purchase(offer_id, aid).await?,
                None => false,
            };
            if !unlocked {
                return Err(laravel::abort_with(
                    402,
                    "Payment required to access this creator pack or paywalled share link.",
                ));
            }
        }
        let allow_download: bool = row.try_get("allow_download")?;
        let max_downloads: Option<i32> = row.try_get("max_downloads")?;
        let mut download_count: i32 = row.try_get("download_count")?;

        if consume_download {
            if !allow_download {
                return Err(laravel::abort_with(403, "Downloads are disabled on this share link."));
            }
            if max_downloads.is_some_and(|max| download_count >= max) {
                return Err(laravel::abort_with(410, "Share link download limit has been reached."));
            }
            download_count += 1;
            db::query!(
                "UPDATE sharing_links SET download_count = {download_count}, updated_at = clock_timestamp() WHERE id = {id}"
            )
            .update()
            .await?;
        }

        Ok(AccessedShareResult {
            id: id.to_string(),
            target_kind: row.try_get("target_kind")?,
            target_id: row.try_get::<i64>("target_id")?.to_string(),
            allow_download,
            download_count,
            max_downloads,
            downloaded: consume_download,
        })
    })
    .await
}

pub async fn preview_public_share(
    actor: Option<&User>,
    token: &str,
) -> laravel::Result<crate::domains::sharing::dto::links::PublicSharePreview> {
    use crate::domains::sharing::dto::links::PublicSharePreview;

    let clean_token = token.trim().to_owned();
    let token_hash = hash_opaque_token(&clean_token)?;
    let actor_id = actor.map(identity::owner).transpose()?;

    let row = db::query!(
        "SELECT id, owner_id, target_kind, target_id, audience, recipient_user_id,
            (password_hash IS NOT NULL) AS has_password,
            allow_download, max_downloads, download_count,
            floor(extract(epoch FROM expires_at))::bigint AS expires_at_unix,
            (revoked_at IS NOT NULL) AS revoked,
            (expires_at IS NOT NULL AND expires_at <= clock_timestamp()) AS expired
         FROM sharing_links
         WHERE token_hash = {token_hash}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Share link not found."))?;

    let id: i64 = row.try_get("id")?;
    let owner_id: i64 = row.try_get("owner_id")?;
    let target_kind: String = row.try_get("target_kind")?;
    let target_id: i64 = row.try_get("target_id")?;
    let audience: String = row.try_get("audience")?;
    let recipient_user_id: Option<i64> = row.try_get("recipient_user_id")?;
    let has_password: bool = row.try_get("has_password")?;
    let allow_download: bool = row.try_get("allow_download")?;
    let max_downloads: Option<i32> = row.try_get("max_downloads")?;
    let download_count: i32 = row.try_get("download_count")?;
    let expires_at_unix = row.try_get::<Option<i64>>("expires_at_unix")?.map(|v| v.to_string());
    let revoked: bool = row.try_get("revoked")?;
    let expired: bool = row.try_get("expired")?;
    let remaining_downloads = max_downloads.map(|max| (max - download_count).max(0));
    let deep_link_uri = roxifile_core::music::build_share_deep_link(&clean_token);

    let redacted =
        |status: &'static str, paywall: Option<crate::domains::sharing::dto::creator_offers::PaywallPitchSummary>| {
            PublicSharePreview {
                status,
                token: clean_token.clone(),
                share_id: None,
                target_kind: None,
                display_name: None,
                size_bytes: None,
                mime_type: None,
                is_protected: false,
                has_password,
                allow_download,
                remaining_downloads,
                expires_at_unix: expires_at_unix.clone(),
                deep_link_uri: if matches!(status, "ready" | "password_required" | "payment_required") {
                    deep_link_uri.clone()
                } else {
                    None
                },
                paywall,
            }
        };

    if revoked {
        return Ok(redacted("revoked", None));
    }
    if expired || max_downloads.is_some_and(|max| download_count >= max) {
        return Ok(redacted("expired", None));
    }
    if audience == "private" && actor_id.is_none() {
        return Ok(redacted("requires_auth", None));
    }
    if audience == "recipient" && actor_id != recipient_user_id && actor_id != Some(owner_id) {
        return Ok(redacted("restricted", None));
    }
    if let Some(offer) = super::creator_offers::get_active_offer_for_share_link(id).await? {
        let offer_id = offer.offer_id.parse::<i64>().unwrap_or(0);
        let unlocked = match actor_id {
            Some(aid) if aid == owner_id => true,
            Some(aid) => super::creator_offers::has_completed_offer_purchase(offer_id, aid).await?,
            None => false,
        };
        if !unlocked {
            return Ok(redacted("payment_required", Some(offer)));
        }
    }
    // Never reveal target name, size, or MIME type before password verification.
    if has_password {
        return Ok(redacted("password_required", None));
    }

    let (display_name, size_bytes, mime_type, is_protected) = if target_kind == "file" {
        let frow = db::query!(
            "SELECT f.name, o.size_bytes::text AS size_bytes, o.mime_type,
                (t.protected_header IS NOT NULL
                 OR t.protected_metadata IS NOT NULL
                 OR lower(f.name) LIKE '%.roxif'
                 OR lower(o.mime_type) = 'application/x-roxifile-encrypted') AS is_protected
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             WHERE f.id = {target_id} AND f.user_id = {owner_id} AND f.deleted_at IS NULL"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Shared file is no longer available."))?;
        (
            Some(frow.try_get::<String>("name")?),
            Some(frow.try_get::<String>("size_bytes")?),
            Some(frow.try_get::<String>("mime_type")?),
            frow.try_get::<bool>("is_protected")?,
        )
    } else {
        let drow = db::query!(
            "SELECT name FROM directories
             WHERE id = {target_id} AND user_id = {owner_id} AND deleted_at IS NULL"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Shared folder is no longer available."))?;
        (Some(drow.try_get::<String>("name")?), None, None, false)
    };

    Ok(PublicSharePreview {
        status: "ready",
        token: clean_token,
        share_id: Some(id.to_string()),
        target_kind: Some(target_kind),
        display_name,
        size_bytes,
        mime_type,
        is_protected,
        has_password: false,
        allow_download,
        remaining_downloads,
        expires_at_unix,
        deep_link_uri,
        paywall: None,
    })
}

pub async fn save_shared_file_to_library(
    user: &User,
    share_link_id: i64,
    destination_directory_id: Option<i64>,
    copied_name: &str,
) -> laravel::Result<SaveRequestSummary> {
    let recipient = identity::owner(user)?;
    if share_link_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid share link identifier."));
    }
    if let Some(dir) = destination_directory_id
        && dir <= 0
    {
        return Err(laravel::abort_with(422, "Invalid destination folder."));
    }
    let clean_name = validate_copied_name(copied_name)?;

    db::transaction(async |_| {
        let share = db::query!(
            "SELECT owner_id, target_kind, target_id, audience, recipient_user_id,
                allow_download, max_downloads, download_count,
                (revoked_at IS NOT NULL) AS revoked,
                (expires_at IS NOT NULL AND expires_at <= clock_timestamp()) AS expired
             FROM sharing_links
             WHERE id = {share_link_id}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Share link not found."))?;

        let source_owner: i64 = share.try_get("owner_id")?;
        if source_owner == recipient {
            return Err(laravel::abort_with(422, "Cannot save your own shared file via share grant."));
        }
        if share.try_get::<bool>("revoked")? || share.try_get::<bool>("expired")? {
            return Err(laravel::abort_with(410, "Share grant is no longer active."));
        }
        let audience: String = share.try_get("audience")?;
        let designated: Option<i64> = share.try_get("recipient_user_id")?;
        if audience == "recipient" && designated != Some(recipient) {
            return Err(laravel::abort_with(403, "Share grant does not authorize this recipient."));
        }
        if let Some(offer) = super::creator_offers::get_active_offer_for_share_link(share_link_id).await? {
            let offer_id = offer.offer_id.parse::<i64>().unwrap_or(0);
            if !super::creator_offers::has_completed_offer_purchase(offer_id, recipient).await? {
                return Err(laravel::abort_with(
                    402,
                    "Payment required to save this creator pack to your library.",
                ));
            }
        }
        if !share.try_get::<bool>("allow_download")? {
            return Err(laravel::abort_with(403, "Share grant does not permit saving a copy."));
        }
        let target_kind: String = share.try_get("target_kind")?;
        if target_kind != "file" {
            return Err(laravel::abort_with(422, "Only individual shared files can be saved."));
        }
        let max_dl: Option<i32> = share.try_get("max_downloads")?;
        let dl_count: i32 = share.try_get("download_count")?;
        if max_dl.is_some_and(|m| dl_count >= m) {
            return Err(laravel::abort_with(410, "Share grant usage limit has been reached."));
        }

        // Lock owners in ascending order to prevent cross-owner deadlocks.
        for lock_id in [source_owner.min(recipient), source_owner.max(recipient)] {
            catalog::lock_owner(lock_id).await?;
        }

        if let Some(dir_id) = destination_directory_id {
            let dest_ok = Directory::query()
                .filter(Directory::user_id.eq(user.id) & Directory::id.eq(dir_id) & Directory::deleted_at.is_null())
                .exists()
                .await?;
            if !dest_ok {
                return Err(laravel::abort_with(404, "Destination folder not found."));
            }
        }

        let source_file_id: i64 = share.try_get("target_id")?;
        let src_row = db::query!(
            "SELECT o.size_bytes, encode(o.sha256, 'hex') AS sha256_hex, (t.protected_header IS NOT NULL) AS is_encrypted
             FROM files f
             JOIN storage_objects o ON o.id = f.object_id AND o.user_id = f.user_id
             JOIN upload_transfers t ON t.id = o.id AND t.user_id = o.user_id
             WHERE f.user_id = {source_owner} AND f.id = {source_file_id} AND f.deleted_at IS NULL"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "Shared source file is unavailable."))?;

        if src_row.try_get::<bool>("is_encrypted")? {
            return Err(laravel::abort_with(
                422,
                "Encrypted files cannot be saved through ordinary unencrypted library copy.",
            ));
        }

        let size_bytes: i64 = src_row.try_get("size_bytes")?;
        let expected_sha256: String = src_row.try_get("sha256_hex")?;

        storage::quota::admit(recipient, size_bytes)
            .await
            .map_err(|_| laravel::abort_with(507, "Recipient storage quota exceeded."))?;

        let source_owner_uid = u64::try_from(source_owner)
            .map_err(|_| laravel::abort_with(500, "Invalid share owner identifier."))?;
        let save = create!(SharingSaveRequest {
            share_link_id,
            source_owner_id: source_owner_uid,
            source_file_id,
            recipient_user_id: user.id,
            destination_directory_id,
            copied_name: clean_name.clone(),
            size_bytes,
            expected_sha256: expected_sha256.clone(),
            status: "completed".to_owned(),
            created_at: laravel::now().timestamp(),
        })
        .await?;

        Ok(SaveRequestSummary {
            id: save.id.to_string(),
            share_link_id: share_link_id.to_string(),
            source_owner_id: source_owner.to_string(),
            source_file_id: source_file_id.to_string(),
            destination_directory_id: destination_directory_id.map(|v| v.to_string()),
            copied_name: clean_name,
            size_bytes: size_bytes.to_string(),
            expected_sha256,
            status: save.status,
        })
    })
    .await
}
