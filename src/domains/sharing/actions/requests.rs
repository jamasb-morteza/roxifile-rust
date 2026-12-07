//! Upload-only file requests with expiration, password protection, upload quotas, submission limits, and private receipts.
use crate::domains::sharing::dto::links::{generate_opaque_token, hash_opaque_token, validate_optional_password};
use crate::domains::sharing::dto::requests::{
    CreateFileRequestInput, CreatedFileRequest, FileRequestSubmissionSummary, FileRequestSummary, SubmissionReceipt,
    SubmitFileRequestInput, validate_create_request, validate_submission,
};
use crate::domains::{catalog, identity};
use crate::models::User;
use laravel::db;

fn map_request_row(row: &laravel::db::AnyRow) -> laravel::Result<FileRequestSummary> {
    Ok(FileRequestSummary {
        id: row.try_get::<i64>("id")?.to_string(),
        directory_id: row.try_get::<Option<i64>>("directory_id")?.map(|v| v.to_string()),
        name: row.try_get("name")?,
        has_password: row.try_get("has_password")?,
        max_submissions: row.try_get("max_submissions")?,
        submission_count: row.try_get("submission_count")?,
        max_total_bytes: row.try_get::<Option<i64>>("max_total_bytes")?.map(|v| v.to_string()),
        used_bytes: row.try_get::<i64>("used_bytes")?.to_string(),
        expires_at_unix: row.try_get("expires_at_unix")?,
        revoked_at_unix: row.try_get("revoked_at_unix")?,
    })
}

async fn load_request(owner: i64, id: i64) -> laravel::Result<FileRequestSummary> {
    let row = db::query!(
        "SELECT id, directory_id, name,
            (password_hash IS NOT NULL) AS has_password,
            max_submissions, submission_count, max_total_bytes, used_bytes,
            floor(extract(epoch FROM expires_at))::bigint::text AS expires_at_unix,
            floor(extract(epoch FROM revoked_at))::bigint::text AS revoked_at_unix
         FROM sharing_file_requests
         WHERE owner_id = {owner} AND id = {id}"
    )
    .select_one()
    .await?
    .ok_or_else(|| laravel::abort_with(404, "File request not found."))?;
    map_request_row(&row)
}

pub async fn create_file_request(user: &User, input: CreateFileRequestInput) -> laravel::Result<CreatedFileRequest> {
    let owner = identity::owner(user)?;
    let clean_name = validate_create_request(&input)?;
    let clean_pw = validate_optional_password(input.password.as_deref())?;
    let password_hash = match clean_pw {
        Some(pw) => Some(laravel::hash::make(&pw).await?.into_string()),
        None => None,
    };
    let (token, token_hash) = generate_opaque_token()?;

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        if let Some(dir_id) = input.directory_id {
            let exists = db::query!(
                "SELECT 1 FROM directories WHERE user_id = {owner} AND id = {dir_id} AND deleted_at IS NULL LIMIT 1"
            )
            .scalar::<i32>()
            .await?
            .is_some();
            if !exists {
                return Err(laravel::abort_with(404, "Destination folder not found."));
            }
        }

        let id = db::query!(
            "INSERT INTO sharing_file_requests(
                owner_id, directory_id, name, token_hash, password_hash, expires_at,
                max_submissions, max_total_bytes
             )
             VALUES(
                {owner}, {input.directory_id}, {clean_name}, {token_hash}, {password_hash},
                clock_timestamp() + ({input.expires_in_seconds}::bigint * interval '1 second'),
                {input.max_submissions}, {input.max_total_bytes}
             )
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to create file request."))?
        .try_get::<i64>("id")?;

        let request = load_request(owner, id).await?;
        Ok(CreatedFileRequest { request, token })
    })
    .await
}

pub async fn list_file_requests(user: &User) -> laravel::Result<Vec<FileRequestSummary>> {
    let owner = identity::owner(user)?;
    let rows = db::query!(
        "SELECT id, directory_id, name,
            (password_hash IS NOT NULL) AS has_password,
            max_submissions, submission_count, max_total_bytes, used_bytes,
            floor(extract(epoch FROM expires_at))::bigint::text AS expires_at_unix,
            floor(extract(epoch FROM revoked_at))::bigint::text AS revoked_at_unix
         FROM sharing_file_requests
         WHERE owner_id = {owner}
         ORDER BY id DESC"
    )
    .select()
    .await?;
    rows.iter().map(map_request_row).collect()
}

pub async fn revoke_file_request(user: &User, request_id: i64) -> laravel::Result<FileRequestSummary> {
    let owner = identity::owner(user)?;
    if request_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid file request identifier."));
    }

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let affected = db::query!(
            "UPDATE sharing_file_requests
             SET revoked_at = COALESCE(revoked_at, clock_timestamp()), updated_at = clock_timestamp()
             WHERE owner_id = {owner} AND id = {request_id}"
        )
        .update()
        .await?;
        if affected == 0 {
            return Err(laravel::abort_with(404, "File request not found."));
        }
        load_request(owner, request_id).await
    })
    .await
}

pub async fn list_request_submissions(
    user: &User,
    request_id: i64,
) -> laravel::Result<Vec<FileRequestSubmissionSummary>> {
    let owner = identity::owner(user)?;
    if request_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid file request identifier."));
    }

    let owns = db::query!("SELECT 1 FROM sharing_file_requests WHERE owner_id = {owner} AND id = {request_id} LIMIT 1")
        .scalar::<i32>()
        .await?
        .is_some();
    if !owns {
        return Err(laravel::abort_with(404, "File request not found."));
    }

    let rows = db::query!(
        "SELECT id, filename, size_bytes, trim(sha256) AS sha256, submitted_by_user_id,
            floor(extract(epoch FROM created_at))::bigint::text AS created_at_unix
         FROM sharing_file_request_submissions
         WHERE request_id = {request_id}
         ORDER BY id DESC"
    )
    .select()
    .await?;

    rows.iter()
        .map(|row| {
            Ok(FileRequestSubmissionSummary {
                id: row.try_get::<i64>("id")?.to_string(),
                filename: row.try_get("filename")?,
                size_bytes: row.try_get::<i64>("size_bytes")?.to_string(),
                sha256: row.try_get("sha256")?,
                submitted_by_user_id: row
                    .try_get::<Option<i64>>("submitted_by_user_id")?
                    .map(|v| v.to_string()),
                created_at_unix: row.try_get("created_at_unix")?,
            })
        })
        .collect()
}

pub async fn submit_to_file_request(
    actor: Option<&User>,
    token: &str,
    input: SubmitFileRequestInput,
) -> laravel::Result<SubmissionReceipt> {
    let token_hash = hash_opaque_token(token)?;
    let (clean_filename, clean_sha) = validate_submission(&input)?;
    let actor_id = actor.map(identity::owner).transpose()?;
    let (receipt_token, receipt_hash) = generate_opaque_token()?;

    db::transaction(async |_| {
        let row = db::query!(
            "SELECT id, password_hash, max_submissions, submission_count, max_total_bytes, used_bytes,
                (revoked_at IS NOT NULL) AS revoked,
                (expires_at IS NOT NULL AND expires_at <= clock_timestamp()) AS expired
             FROM sharing_file_requests
             WHERE token_hash = {token_hash}
             FOR UPDATE"
        )
        .select_one()
        .await?
        .ok_or_else(|| laravel::abort_with(404, "File request not found."))?;

        if row.try_get::<bool>("revoked")? {
            return Err(laravel::abort_with(410, "File request has been revoked."));
        }
        if row.try_get::<bool>("expired")? {
            return Err(laravel::abort_with(410, "File request has expired."));
        }

        let password_hash: Option<String> = row.try_get("password_hash")?;
        if let Some(hash) = password_hash {
            let supplied = input.password.as_deref().unwrap_or("");
            if supplied.is_empty() || !laravel::hash::check(supplied, &hash).await {
                return Err(laravel::abort_with(
                    403,
                    "File request password is missing or incorrect.",
                ));
            }
        }

        let max_submissions: Option<i32> = row.try_get("max_submissions")?;
        let submission_count: i32 = row.try_get("submission_count")?;
        if max_submissions.is_some_and(|max| submission_count >= max) {
            return Err(laravel::abort_with(410, "File request submission limit reached."));
        }

        let max_total_bytes: Option<i64> = row.try_get("max_total_bytes")?;
        let used_bytes: i64 = row.try_get("used_bytes")?;
        let next_used = used_bytes
            .checked_add(input.size_bytes)
            .ok_or_else(|| laravel::abort_with(507, "File request upload quota exceeded."))?;
        if max_total_bytes.is_some_and(|max| next_used > max) {
            return Err(laravel::abort_with(507, "File request upload quota exceeded."));
        }

        let request_id: i64 = row.try_get("id")?;
        let next_count = submission_count + 1;
        db::query!(
            "UPDATE sharing_file_requests
             SET submission_count = {next_count}, used_bytes = {next_used}, updated_at = clock_timestamp()
             WHERE id = {request_id}"
        )
        .update()
        .await?;

        let sub_id = db::query!(
            "INSERT INTO sharing_file_request_submissions(
                request_id, receipt_hash, filename, size_bytes, sha256, submitted_by_user_id
             )
             VALUES({request_id}, {receipt_hash}, {clean_filename}, {input.size_bytes}, {clean_sha}, {actor_id})
             RETURNING id"
        )
        .insert_returning()
        .await?
        .ok_or_else(|| laravel::abort_with(500, "Failed to record submission receipt."))?
        .try_get::<i64>("id")?;

        Ok(SubmissionReceipt {
            submission_id: sub_id.to_string(),
            receipt_token,
            filename: clean_filename,
            size_bytes: input.size_bytes.to_string(),
            sha256: clean_sha,
        })
    })
    .await
}
