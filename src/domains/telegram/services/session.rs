//! A Grammers Session implementation with encrypted PostgreSQL checkpoints.
use super::registry::{self, SessionError, SessionLease, SessionState};
use grammers_client::session::{
    BoxFuture, Session, SessionData,
    types::{ChannelState, DcOption, PeerId, PeerInfo, UpdateState, UpdatesState},
};
use laravel::context::Context;
use serde::{Deserialize, Serialize};
use std::sync::{
    RwLock, RwLockReadGuard,
    atomic::{AtomicBool, Ordering},
};
use tokio::sync::Mutex;

#[derive(Clone, Serialize, Deserialize)]
struct Snapshot {
    home_dc: i32,
    dcs: Vec<DcOption>,
    peers: Vec<PeerInfo>,
    updates: UpdatesState,
}

impl Default for Snapshot {
    fn default() -> Self {
        let data = SessionData::default();
        Self {
            home_dc: data.home_dc,
            dcs: data.dc_options.into_values().collect(),
            peers: Vec::new(),
            updates: data.updates_state,
        }
    }
}

pub struct PostgresSession {
    lease: SessionLease,
    _process_guard: Option<crate::domains::transfers::durable::spool::SessionProcessGuard>,
    context: Context,
    data: RwLock<Snapshot>,
    has_checkpoint: bool,
    writes: Mutex<()>,
    uncertain: AtomicBool,
    dc_write_started: AtomicBool,
}

impl PostgresSession {
    pub async fn open(user_id: i64, id: i64) -> laravel::Result<Self> {
        Self::open_inner(user_id, id, None).await
    }

    pub(crate) async fn open_guarded(
        user_id: i64,
        id: i64,
        spool: &crate::domains::transfers::durable::spool::Spool,
    ) -> laravel::Result<Self> {
        spool.retirement_root_matches().await?;
        let guard = spool.lock_session(user_id, id, true)?;
        Self::open_inner(user_id, id, Some(guard)).await
    }

    async fn open_inner(
        user_id: i64,
        id: i64,
        guard: Option<crate::domains::transfers::durable::spool::SessionProcessGuard>,
    ) -> laravel::Result<Self> {
        let context = Context::current().ok_or(SessionError::Unavailable)?;
        let lease = if let Some(guard) = &guard {
            registry::acquire_guarded(user_id, id, guard).await?
        } else {
            registry::acquire(user_id, id).await?
        };
        let loaded = async {
            let data: Option<Snapshot> = registry::load(&lease).await?;
            if data.is_none() && lease.state() == SessionState::Authorized {
                return Err(SessionError::Corrupt.into());
            }
            let has_checkpoint = data.is_some();
            let data = data.unwrap_or_default();
            if data.home_dc <= 0
                || !data.dcs.iter().any(|d| d.id == data.home_dc)
                || data.dcs.len() > 64
                || data.peers.len() > 16384
                || data.updates.channels.len() > 16384
            {
                return Err(SessionError::Corrupt.into());
            }
            Ok::<_, laravel::Error>((data, has_checkpoint))
        }
        .await;
        let (data, has_checkpoint) = match loaded {
            Ok(loaded) => loaded,
            Err(error) => {
                // No network sender exists yet.
                registry::release(&lease).await?;
                return Err(error);
            }
        };
        Ok(Self {
            lease,
            _process_guard: guard,
            context,
            data: RwLock::new(data),
            has_checkpoint,
            writes: Mutex::new(()),
            uncertain: AtomicBool::new(false),
            dc_write_started: AtomicBool::new(false),
        })
    }

    pub(super) fn dc_write_started(&self) -> bool {
        self.dc_write_started.load(Ordering::Acquire)
    }

    pub(super) fn lease(&self) -> &SessionLease {
        &self.lease
    }

    pub(super) fn has_checkpoint(&self) -> bool {
        self.has_checkpoint
    }

    /// The caller owns the session value, so there cannot be another active
    /// borrower or sender using this adapter.
    pub async fn close(self) -> laravel::Result<()> {
        self.context.clone().scope(registry::release(&self.lease)).await
    }

    fn read(&self) -> Result<RwLockReadGuard<'_, Snapshot>, SessionError> {
        if self.uncertain.load(Ordering::Acquire) {
            return Err(SessionError::Unavailable);
        }
        self.data.read().map_err(|_| SessionError::Corrupt)
    }

    async fn mutate(&self, apply: impl FnOnce(&mut Snapshot) + Send) -> Result<(), SessionError> {
        self.mutate_if_changed(false, move |snapshot| {
            apply(snapshot);
            true
        })
        .await
    }

    pub(super) async fn resume_login_dc(&self, target: i32) -> Result<(), SessionError> {
        self.mutate_if_changed(true, move |snapshot| {
            snapshot.home_dc = target;
            true
        })
        .await
    }

    async fn mutate_if_changed(
        &self,
        resume_redirect: bool,
        apply: impl FnOnce(&mut Snapshot) -> bool + Send,
    ) -> Result<(), SessionError> {
        let _guard = self.writes.lock().await;
        let mut next = self.read()?.clone();
        let previous_dc = next.home_dc;
        if !apply(&mut next) {
            return Ok(());
        }
        let route_change = next.home_dc != previous_dc;
        // Reconnection keeps the account ID to reject a different identity at sign-in.
        // Only an authorized session has a verified home DC.
        if route_change
            && (self.lease.state() != SessionState::Pending
                || (self.lease.account_id().is_some() && self.lease.kind() != registry::ConnectionKind::Personal))
        {
            let target = Some(next.home_dc).filter(|dc| (1..=5).contains(dc));
            self.context
                .clone()
                .scope(super::rpc::record_dc_migration(
                    self.lease.user_id(),
                    self.lease.id(),
                    super::rpc::DcMigrationRequired { target },
                ))
                .await
                .map_err(|_| SessionError::Unavailable)?;
            return Err(SessionError::DcMigration);
        }
        if next.dcs.len() > 64 || next.peers.len() > 16384 || next.updates.channels.len() > 16384 {
            return Err(SessionError::Capacity);
        }
        if (route_change && !(1..=5).contains(&next.home_dc))
            || next.home_dc <= 0
            || !next.dcs.iter().any(|d| d.id == next.home_dc)
        {
            return Err(SessionError::Corrupt);
        }
        // Cancellation or an ambiguous DB write must not permit reuse of stale auth keys.
        self.uncertain.store(true, Ordering::Release);
        if route_change || resume_redirect {
            let saved = self
                .context
                .clone()
                .scope(registry::save_login_dc(
                    &self.lease,
                    &next,
                    next.home_dc,
                    resume_redirect,
                ))
                .await
                .map_err(|_| SessionError::Unavailable)?;
            if !saved {
                // A rejected conditional write did not touch the checkpoint. The owner
                // can still shut down cleanly without accepting the proposed route.
                self.uncertain.store(false, Ordering::Release);
                return Err(SessionError::Unavailable);
            }
        } else {
            self.context
                .clone()
                .scope(registry::save(&self.lease, &next))
                .await
                .map_err(|_| SessionError::Unavailable)?;
        }
        *self.data.write().map_err(|_| SessionError::Corrupt)? = next;
        self.uncertain.store(false, Ordering::Release);
        Ok(())
    }
}

impl Session for PostgresSession {
    type Error = SessionError;
    fn home_dc_id(&self) -> Result<i32, Self::Error> {
        Ok(self.read()?.home_dc)
    }
    fn dc_option(&self, id: i32) -> Result<Option<DcOption>, Self::Error> {
        Ok(self.read()?.dcs.iter().find(|d| d.id == id).cloned())
    }
    fn set_home_dc_id(&self, id: i32) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move { self.mutate(move |s| s.home_dc = id).await })
    }
    fn set_dc_option(&self, option: &DcOption) -> BoxFuture<'_, Result<(), Self::Error>> {
        self.dc_write_started.store(true, Ordering::Release);
        let option = option.clone();
        Box::pin(async move {
            self.mutate(move |s| {
                s.dcs.retain(|d| d.id != option.id);
                s.dcs.push(option);
            })
            .await
        })
    }
    fn peer(&self, id: PeerId) -> BoxFuture<'_, Result<Option<PeerInfo>, Self::Error>> {
        Box::pin(async move {
            let data = self.read()?;
            Ok(data
                .peers
                .iter()
                .find(|p| {
                    p.id() == id
                        || (id == PeerId::self_user()
                            && matches!(
                                p,
                                PeerInfo::User {
                                    is_self: Some(true),
                                    ..
                                }
                            ))
                })
                .cloned())
        })
    }
    fn cache_peer(&self, peer: PeerInfo) -> BoxFuture<'_, Result<(), Self::Error>> {
        self.cache_peers(vec![peer])
    }
    fn cache_peers(&self, peers: Vec<PeerInfo>) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            if peers.is_empty() {
                return Ok(());
            }
            self.mutate_if_changed(false, move |s| {
                let mut by_id: std::collections::HashMap<_, _> = s
                    .peers
                    .iter()
                    .enumerate()
                    .map(|(index, peer)| (peer.id(), index))
                    .collect();
                let mut changed = false;
                for peer in peers {
                    let index = *by_id.entry(peer.id()).or_insert(s.peers.len());
                    if let Some(old) = s.peers.get_mut(index) {
                        let before = old.clone();
                        old.extend_info(&peer);
                        changed |= *old != before;
                    } else {
                        s.peers.push(peer);
                        changed = true;
                    }
                }
                changed
            })
            .await
        })
    }
    fn updates_state(&self) -> BoxFuture<'_, Result<UpdatesState, Self::Error>> {
        Box::pin(async move { Ok(self.read()?.updates.clone()) })
    }
    fn set_update_state(&self, update: UpdateState) -> BoxFuture<'_, Result<(), Self::Error>> {
        Box::pin(async move {
            self.mutate(move |s| match update {
                UpdateState::All(value) => s.updates = value,
                UpdateState::Primary { pts, date, seq } => {
                    s.updates.pts = pts;
                    s.updates.date = date;
                    s.updates.seq = seq;
                }
                UpdateState::Secondary { qts } => s.updates.qts = qts,
                UpdateState::Channel { id, pts } => {
                    s.updates.channels.retain(|c| c.id != id);
                    s.updates.channels.push(ChannelState { id, pts });
                }
            })
            .await
        })
    }
}
