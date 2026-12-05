//! Durable provider-imposed minimum wait, independent of a transfer's state.
//! This is an admission guard, not a retry scheduler.
use super::{provider::UploadBinding, publication::RemoteReadError};
use laravel::db;

pub async fn record(user: i64, session: i64, seconds: u32) -> laravel::Result<()> {
    let seconds = i64::from(seconds.max(1));
    let changed=db::query!("UPDATE telegram_sessions SET flood_until=GREATEST(flood_until,clock_timestamp()+make_interval(secs=>CAST({seconds} AS double precision))) WHERE id={session} AND user_id={user}").update().await?;
    if changed != 1 {
        return Err(super::provider::ProviderError::Unavailable.into());
    }
    Ok(())
}

pub async fn ensure_ready(user: i64, session: i64) -> laravel::Result<()> {
    let remaining=db::query!("SELECT GREATEST(0,COALESCE(CEIL(EXTRACT(EPOCH FROM (flood_until-clock_timestamp())))::bigint,0)) FROM telegram_sessions WHERE id={session} AND user_id={user}").scalar::<i64>().await?.ok_or(super::provider::ProviderError::Unavailable)?;
    if remaining > 0 {
        return Err(RemoteReadError::RateLimited(u32::try_from(remaining).unwrap_or(u32::MAX)).into());
    }
    Ok(())
}

pub(crate) async fn record_error<T>(b: UploadBinding, result: laravel::Result<T>) -> laravel::Result<T> {
    if let Err(error) = &result
        && let Some(RemoteReadError::RateLimited(seconds)) = error.downcast_ref::<RemoteReadError>()
    {
        record(b.user_id, b.session_id, *seconds).await?;
    }
    result
}
