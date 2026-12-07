//! Local-only live QA fixture persistence. Operator confirmation remains in CLI.
use crate::domains::telegram::{
    provider,
    registry::{self, ConnectionKind, SessionError},
};
use crate::domains::transfers::{
    FileSize,
    durable::{
        self, UploadId,
        spool::{Spool, TusReservationOptions},
    },
};
use laravel::db;
use std::num::NonZeroU32;

pub(crate) async fn require_qa_database() -> laravel::Result<()> {
    if !laravel::config().app.env.is_local() {
        return Err(laravel::abort_with(403, "Live QA commands require APP_ENV=local."));
    }
    let valid = db::query!("SELECT current_database()='roxi_storage' AND current_user='roxifile_rust'")
        .scalar::<bool>()
        .await?;
    if valid != Some(true) {
        return Err(laravel::abort_with(
            403,
            "Live QA requires the dedicated local database and role.",
        ));
    }
    Ok(())
}

pub(crate) async fn create_fixture_user() -> laravel::Result<(i64, i64)> {
    use crate::models::User;
    use laravel::model::create;
    require_qa_database().await?;
    db::transaction(async |_| {
        let nonce = db::query!("SELECT gen_random_uuid()::text")
            .scalar::<String>()
            .await?
            .ok_or(SessionError::Unavailable)?;
        let password = db::query!("SELECT gen_random_uuid()::text || gen_random_uuid()::text")
            .scalar::<String>()
            .await?
            .ok_or(SessionError::Unavailable)?;
        let email = format!("telegram-qa-{nonce}@example.invalid");
        let user = create!(User {
            name: "Telegram live QA",
            email: &email,
            password: &password
        })
        .await?;
        let user_id = i64::try_from(user.id).map_err(|_| SessionError::Unavailable)?;
        let session_id = registry::create(user_id, ConnectionKind::Personal).await?;
        Ok::<_, laravel::Error>((user_id, session_id))
    })
    .await
}

pub(crate) async fn validate_live_qa(
    user_id: i64,
    session_id: i64,
    tus_config: &crate::config::TusProtocol,
) -> laravel::Result<()> {
    require_qa_database().await?;
    let qa_user=db::query!("SELECT EXISTS(SELECT 1 FROM users WHERE id={user_id} AND name='Telegram live QA' AND email LIKE 'telegram-qa-%@example.invalid')").scalar::<bool>().await?;
    let info = registry::info(user_id, session_id).await?;
    let used = db::query!("SELECT EXISTS(SELECT 1 FROM upload_transfers WHERE user_id={user_id})")
        .scalar::<bool>()
        .await?;
    if qa_user != Some(true)
        || used != Some(false)
        || info.kind != ConnectionKind::Personal
        || info.owned
        || info.state == registry::SessionState::Invalidated
    {
        return Err(laravel::abort_with(
            403,
            "Use an unused local QA user and its dedicated personal session; inspect prior attempts instead of replaying them.",
        ));
    }
    tus_config.validate()?;
    if tus_config.part_size_bytes != 524288
        || tus_config.max_file_bytes < 1048593
        || tus_config.provider_part_limit < 3
        || tus_config.parallel_parts < 2
    {
        return Err(laravel::abort_with(
            400,
            "QA fixture requires 512 KiB parts, at least three provider parts and a two-part window.",
        ));
    }
    Ok(())
}

pub(crate) async fn benchmark_user_eligible(user_id: i64) -> laravel::Result<Option<bool>> {
    require_qa_database().await?;
    db::query!("SELECT EXISTS(SELECT 1 FROM users WHERE id={user_id} AND name='Telegram live QA' AND email LIKE 'telegram-qa-%@example.invalid') AND NOT EXISTS(SELECT 1 FROM upload_transfers WHERE user_id={user_id} AND state<>'completed')").scalar::<bool>().await
}

pub(crate) async fn reserve_fixture(
    spool: &Spool,
    user_id: i64,
    session_id: i64,
    size: usize,
    part: NonZeroU32,
    limit: NonZeroU32,
    width: NonZeroU32,
) -> laravel::Result<provider::UploadBinding> {
    require_qa_database().await?;
    db::transaction(async |_| {
        let (public_id, _) = spool
            .reserve_tus(
                user_id,
                FileSize::new(size as u64)?,
                part,
                limit,
                width,
                TusReservationOptions {
                    metadata: String::new(),
                    ttl_seconds: 3600,
                },
            )
            .await?;
        let id = durable::tus_info(user_id, &public_id).await?.id;
        provider::bind(user_id, id, session_id).await
    })
    .await
}

pub(crate) async fn verified_fixture(
    user_id: i64,
    id: UploadId,
    size: usize,
    expected: &[u8],
) -> laravel::Result<bool> {
    require_qa_database().await?;
    let key = id.get();
    let row=db::query!("SELECT state,verified_bytes,verified_digest,spool_state FROM upload_transfers WHERE id={key} AND user_id={user_id}").select_one().await?.ok_or(SessionError::Unavailable)?;
    Ok(row.try_get::<String>("state")? == "completed"
        && row.try_get::<Option<i64>>("verified_bytes")? == Some(size as i64)
        && row.try_get::<Option<Vec<u8>>>("verified_digest")?.as_deref() == Some(expected)
        && row.try_get::<String>("spool_state")? == "retained")
}

/// The caller passes only the newly published synthetic benchmark fixture.
pub(crate) async fn verify_benchmark_cache(
    runtime: &mut crate::domains::telegram::runtime::Runtime,
    spool: &Spool,
    binding: provider::UploadBinding,
    expected: &[u8],
    size: usize,
) -> laravel::Result<serde_json::Value> {
    use crate::domains::transfers::durable::spool::CacheTick;
    use sha2::{Digest, Sha256};
    require_qa_database().await?;
    let user = binding.user_id;
    let id = binding.transfer;
    let object = id.get();
    if size != 2 * 1024 * 1024
        || benchmark_user_eligible(user).await? != Some(true)
        || !verified_fixture(user, id, size, expected).await?
    {
        return Err(SessionError::Identity.into());
    }
    let upload =
        db::query!("SELECT concurrency_observation::text FROM upload_transfers WHERE id={object} AND user_id={user}")
            .scalar::<String>()
            .await?
            .ok_or(SessionError::Unavailable)?;
    let upload: crate::domains::transfers::durable::pipeline::monitoring::Observation = serde_json::from_str(&upload)?;
    if upload.effective != 4 || upload.measured_batch.as_ref().map(|m| m.acknowledged_bytes) != Some(size as u64) {
        return Err(SessionError::Identity.into());
    }
    durable::request_spool_cleanup(user, id).await?;
    let lease = durable::acquire_cleanup(user, id, "qa-live-cache", 60).await?;
    spool.cleanup(&lease).await?;
    if spool.request_cache(user, object).await?.state != "queued" {
        return Err(SessionError::Identity.into());
    }
    if runtime.download_cache(spool, binding, 4).await? != CacheTick::Ready {
        return Err(SessionError::Unavailable.into());
    }
    let source = spool.verified_source(user, object).await?;
    if source.size != size as u64 {
        return Err(SessionError::Identity.into());
    }
    let mut sha = Sha256::new();
    for start in (0..source.size).step_by(524288) {
        sha.update(source.read_next(start, (start + 524288).min(source.size)).await?);
    }
    if sha.finalize().as_slice() != expected {
        return Err(SessionError::Identity.into());
    }
    let download=db::query!("SELECT concurrency_observation::text FROM download_cache WHERE object_id={object} AND user_id={user} AND state='ready'")
        .scalar::<String>().await?.ok_or(SessionError::Unavailable)?;
    let download: crate::domains::transfers::durable::spool::download_monitoring::DownloadObservation =
        serde_json::from_str(&download)?;
    if download.effective != 4 || download.committed_bytes != Some(size as u64) || download.phase != "drained" {
        return Err(SessionError::Identity.into());
    }
    Ok(
        serde_json::json!({"transfer_id":object,"dc":binding.dc_id,"bytes":size,"sha256_verified":true,"upload":upload,"download":download}),
    )
}
