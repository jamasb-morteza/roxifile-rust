//! Owner-scoped share link lifecycle, atomic download limits, and independent save to personal library.
use crate::domains::sharing::dto::links::{
    AccessedShareResult, CreateShareLinkInput, CreatedShareLink, IncomingShareSummary, SaveRequestSummary,
    ShareLinkSummary, generate_opaque_token, hash_opaque_token, validate_copied_name, validate_create_link,
    validate_optional_password,
};
use crate::domains::{catalog, identity, storage};
use crate::models::User;
use laravel::db;

fn map_link_row(row: &laravel::db::AnyRow) -> laravel::Result<ShareLinkSummary> {
    Ok(ShareLinkSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        target_kind: row.try_get("target_kind")?,
        target_id: row.try_get::<i64>("target_id")?.to_string(),
        audience: row.try_get("audience")?,
        recipient_user_id: row.try_get::<Option<i64>>("recipient_user_id")?.map(|v| v.to_string()),
        has_password: row.try_get("has_password")?,
        allow_download: row.try_get("allow_download")?,
        max_downloads: row.try_get("max_downloads")?,
        download_count: row.try_get("download_count")?,
        expires_at_unix: row.try_get("expires_at_unix")?,
        revoked_at_unix: row.try_get("revoked_at_unix")?,
    })
}

async fn load_link(owner: i64, id: i64) -> laravel::Result<ShareLinkSummary> {
    let row = db::query!(
        "SELECT id, target_kind, target_id, audience, recipient_user_id,
            (password_hash IS NOT NULL) AS has_password,
            allow_download, max_downloads, download_count,
            floor(extract(epoch FROM expires_at))::bigint::text AS expires_at_unix,
            floor(extract(epoch FROM revoked_at))::bigint::text AS revoked_at_unix
         FROM sharing_links
         WHERE owner_id = {owner} AND id = {id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "Share link not found."))?;
    map_link_row(&row)
}

pub async fn create_share_link(user: &User, input: CreateShareLinkInput) -> laravel::Result<CreatedShareLink> {
    let owner = identity::owner(user)?;
    validate_create_link(&input)?;
    let clean_pw = validate_optional_password(input.password.as_deref())?;
    let password_hash = match clean_pw {
        Some(pw) => Some(laravel::hash::make(&pw).await?.into_string()),
        None => None,
    };
    let (token, token_hash) = generate_opaque_token()?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let target_exists = if input.target_kind == "file" {
            db::query!(
                "SELECT 1 FROM files WHERE user_id = {owner} AND id = {input.target_id} AND deleted_at IS NULL LIMIT 1"
            )
            .scalar::<i32>()
            .await?
            .is_some()
        } else {
            db::query!(
                "SELECT 1 FROM directories WHERE user_id = {owner} AND id = {input.target_id} AND deleted_at IS NULL LIMIT 1"
            )
            .scalar::<i32>()
            .await?
            .is_some()
        };
        if !target_exists {
            return Err(laravel::abort_with(404, "Share target not found."));
        }

        if let Some(recipient_id) = input.recipient_user_id {
            if recipient_id == owner {
                return Err(laravel::abort_with(422, "Cannot share directly with yourself."));
            }
            let verified = db::query!(
                "SELECT email_verified_at IS NOT NULL FROM users WHERE id = {recipient_id} LIMIT 1"
            )
            .scalar::<bool>()
            .await?
            .ok_or_else(|| laravel::abort_with(404, "Recipient user not found."))?;
            if !verified {
                return Err(laravel::abort_with(
                    422,
                    "Recipient account email must be verified for direct sharing.",
                ));
            }
        }

        let link_id = db::query!(
            "INSERT INTO sharing_links(
                owner_id, target_kind, target_id, audience, recipient_user_id,
                token_hash, password_hash, expires_at, max_downloads, allow_download
             )
             VALUES(
                {owner}, {input.target_kind}, {input.target_id}, {input.audience}, {input.recipient_user_id},
                {token_hash}, {password_hash},
                clock_timestamp() + ({input.expires_in_seconds}::bigint * interval '1 second'),
                {input.max_downloads}, {input.allow_download}
             )
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to create share link."))?
        .try_get::<i64>("id")?;

        let link = load_link(owner, link_id).await?;
        Ok(CreatedShareLink { link, token })
    })
    .await
}

pub async fn list_outgoing_shares(user: &User) -> laravel::Result<Vec<ShareLinkSummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT id, target_kind, target_id, audience, recipient_user_id,
            (password_hash IS NOT NULL) AS has_password,
            allow_download, max_downloads, download_count,
            floor(extract(epoch FROM expires_at))::bigint::text AS expires_at_unix,
            floor(extract(epoch FROM revoked_at))::bigint::text AS revoked_at_unix
         FROM sharing_links
         WHERE owner_id = {owner}
         ORDER BY id DESC"
    )
    .select()
    .await?;
    rows.iter().map(map_link_row).collect()
}

pub async fn list_incoming_shares(user: &User) -> laravel::Result<Vec<IncomingShareSummary>> {
    let actor = identity::owner(user)?;
    let rows = db::query!(
        "SELECT id, owner_id, target_kind, target_id, audience, allow_download,
            (password_hash IS NOT NULL) AS has_password,
            max_downloads, download_count,
            floor(extract(epoch FROM expires_at))::bigint::text AS expires_at_unix
         FROM sharing_links
         WHERE recipient_user_id = {actor}
           AND revoked_at IS NULL
           AND (expires_at IS NULL OR expires_at > clock_timestamp())
         ORDER BY id DESC"
    )
    .select()
    .await?;

    rows.iter()
        .map(|row| {
            Ok(IncomingShareSummary {
                id: row.try_get::<i64>("id")?.to_string(),
                owner_id: row.try_get::<i64>("owner_id")?.to_string(),
                target_kind: row.try_get("target_kind")?,
                target_id: row.try_get::<i64>("target_id")?.to_string(),
                audience: row.try_get("audience")?,
                allow_download: row.try_get("allow_download")?,
                has_password: row.try_get("has_password")?,
                max_downloads: row.try_get("max_downloads")?,
                download_count: row.try_get("download_count")?,
                expires_at_unix: row.try_get("expires_at_unix")?,
            })
        })
        .collect()
}

pub async fn revoke_share_link(user: &User, link_id: i64) -> laravel::Result<ShareLinkSummary> {
    let owner = identity::owner(user)?;
    if link_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid share link identifier."));
    }

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let affected = db::query!(
            "UPDATE sharing_links
             SET revoked_at = COALESCE(revoked_at, clock_timestamp()), updated_at = clock_timestamp()
             WHERE owner_id = {owner} AND id = {link_id}"
        )
        .update()
        .await?;
        if affected == 0 {
            return Err(laravel::abort_with(404, "Share link not found."));
        }
        load_link(owner, link_id).await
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
            let dest_ok = db::query!(
                "SELECT 1 FROM directories WHERE user_id = {recipient} AND id = {dir_id} AND deleted_at IS NULL LIMIT 1"
            )
            .scalar::<i32>()
            .await?
            .is_some();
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

        let save_id = db::query!(
            "INSERT INTO sharing_save_requests(
                share_link_id, source_owner_id, source_file_id, recipient_user_id,
                destination_directory_id, copied_name, size_bytes, expected_sha256, status
             )
             VALUES(
                {share_link_id}, {source_owner}, {source_file_id}, {recipient},
                {destination_directory_id}, {clean_name}, {size_bytes}, {expected_sha256}, 'completed'
             )
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to record library save request."))?
        .try_get::<i64>("id")?;

        Ok(SaveRequestSummary {
            id: save_id.to_string(),
            share_link_id: share_link_id.to_string(),
            source_owner_id: source_owner.to_string(),
            source_file_id: source_file_id.to_string(),
            destination_directory_id: destination_directory_id.map(|v| v.to_string()),
            copied_name: clean_name,
            size_bytes: size_bytes.to_string(),
            expected_sha256,
            status: "completed".to_owned(),
        })
    })
    .await
}
