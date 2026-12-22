//! Upload-only file requests with expiration, password protection, upload quotas, submission limits, and private receipts.
use crate::domains::sharing::dto::links::{generate_opaque_token, hash_opaque_token, validate_optional_password};
use crate::domains::sharing::dto::requests::{
    CreateFileRequestInput, CreatedFileRequest, FileRequestSubmissionSummary, FileRequestSummary, SubmissionReceipt,
    SubmitFileRequestInput, validate_create_request, validate_submission,
};
use crate::domains::{catalog, identity};
use crate::models::{
    Directory, SharingFileRequest, SharingFileRequestPolicy, SharingFileRequestSubmission, User,
};
use laravel::auth::Authorizable;
use laravel::db;
use laravel::model::{create, update};
use laravel::time::Timestamp;

fn map_request(req: &SharingFileRequest) -> FileRequestSummary {
    FileRequestSummary {
        id: req.id.to_string(),
        directory_id: req.directory_id.map(|v| v.to_string()),
        name: req.name.clone(),
        has_password: req.password_hash.is_some(),
        max_submissions: req.max_submissions,
        submission_count: req.submission_count,
        max_total_bytes: req.max_total_bytes.map(|v| v.to_string()),
        used_bytes: req.used_bytes.to_string(),
        expires_at_unix: req.expires_at.map(|ts| ts.as_second().to_string()),
        revoked_at_unix: req.revoked_at.map(|ts| ts.as_second().to_string()),
    }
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
            let exists = Directory::query()
                .filter(Directory::user_id.eq(user.id) & Directory::id.eq(dir_id) & Directory::deleted_at.is_null())
                .exists()
                .await?;
            if !exists {
                return Err(laravel::abort_with(404, "Destination folder not found."));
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
        let req = create!(SharingFileRequest {
            owner_id: user.id,
            directory_id: input.directory_id,
            name: clean_name,
            token_hash,
            password_hash,
            expires_at,
            max_submissions: input.max_submissions,
            max_total_bytes: input.max_total_bytes,
            revoked_at: None,
            created_at: now,
            updated_at: now,
        })
        .await?;

        Ok(CreatedFileRequest {
            request: map_request(&req),
            token,
        })
    })
    .await
}

pub async fn list_file_requests(user: &User) -> laravel::Result<Vec<FileRequestSummary>> {
    let _ = identity::owner(user)?;
    let requests = SharingFileRequest::query()
        .filter(SharingFileRequest::owner_id.eq(user.id))
        .order_by(SharingFileRequest::id.desc())
        .get()
        .await?;
    Ok(requests.iter().map(map_request).collect())
}

pub async fn revoke_file_request(user: &User, request_id: i64) -> laravel::Result<FileRequestSummary> {
    let owner = identity::owner(user)?;
    if request_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid file request identifier."));
    }

    db::transaction(async |_| {
        catalog::lock_owner(owner).await?;
        let mut req = SharingFileRequest::find(request_id)
            .await?
            .ok_or_else(|| laravel::abort_with(404, "File request not found."))?;
        if !user.can(SharingFileRequestPolicy::delete, &req).await? {
            return Err(laravel::abort_with(404, "File request not found."));
        }
        let now = laravel::now().timestamp();
        update!(req {
            revoked_at: Some(req.revoked_at.unwrap_or(now)),
            updated_at: now,
        })
        .await?;
        Ok(map_request(&req))
    })
    .await
}

pub async fn list_request_submissions(
    user: &User,
    request_id: i64,
) -> laravel::Result<Vec<FileRequestSubmissionSummary>> {
    let _ = identity::owner(user)?;
    if request_id <= 0 {
        return Err(laravel::abort_with(422, "Invalid file request identifier."));
    }

    let req = SharingFileRequest::find(request_id)
        .await?
        .ok_or_else(|| laravel::abort_with(404, "File request not found."))?;
    if !user.can(SharingFileRequestPolicy::view, &req).await? {
        return Err(laravel::abort_with(404, "File request not found."));
    }

    let submissions = SharingFileRequestSubmission::query()
        .filter(SharingFileRequestSubmission::request_id.eq(request_id))
        .order_by(SharingFileRequestSubmission::id.desc())
        .get()
        .await?;

    Ok(submissions
        .into_iter()
        .map(|sub| FileRequestSubmissionSummary {
            id: sub.id.to_string(),
            filename: sub.filename,
            size_bytes: sub.size_bytes.to_string(),
            sha256: sub.sha256.trim().to_owned(),
            submitted_by_user_id: sub.submitted_by_user_id.map(|v| v.to_string()),
            created_at_unix: sub.created_at.as_second().to_string(),
        })
        .collect())
}

pub async fn submit_to_file_request(
    actor: Option<&User>,
    token: &str,
    input: SubmitFileRequestInput,
) -> laravel::Result<SubmissionReceipt> {
    let token_hash = hash_opaque_token(token)?;
    let (clean_filename, clean_sha) = validate_submission(&input)?;
    let actor_uid = actor.map(|u| u.id);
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

        let sub = create!(SharingFileRequestSubmission {
            request_id,
            receipt_hash,
            filename: clean_filename.clone(),
            size_bytes: input.size_bytes,
            sha256: clean_sha.clone(),
            submitted_by_user_id: actor_uid,
            created_at: laravel::now().timestamp(),
        })
        .await?;

        Ok(SubmissionReceipt {
            submission_id: sub.id.to_string(),
            receipt_token,
            filename: clean_filename,
            size_bytes: input.size_bytes.to_string(),
            sha256: clean_sha,
        })
    })
    .await
}