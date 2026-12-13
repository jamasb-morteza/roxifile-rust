use crate::{MeshError, MeshResult, protocol::TransferLimits};
use serde::{Deserialize, Serialize};
use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentQosPolicy {
    pub revision: i64,
    pub upload_mib: u64,
    pub download_mib: u64,
    pub free_reserve_mib: u64,
    #[serde(default)]
    pub adaptive_enabled: bool,
    #[serde(default)]
    pub fleet_mib: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackPressure {
    #[default]
    Idle,
    Active,
    AtRisk,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RuntimeQos {
    pub revision: i64,
    pub upload_bps: Option<u64>,
    pub download_bps: Option<u64>,
    pub playback: PlaybackPressure,
    #[serde(default)]
    pub lease_ttl_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LaneSample {
    pub bytes_per_second: u64,
    pub effective_bytes_per_second: u64,
    pub reason: String,
    pub paced: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct QosSample {
    pub revision: i64,
    pub window_ms: u64,
    pub upload: LaneSample,
    pub download: LaneSample,
}

#[derive(Clone, Copy)]
pub enum Direction {
    Upload,
    Download,
}

#[derive(Default)]
struct Counter {
    bytes: u64,
    paced: bool,
}
#[derive(Clone, Copy)]
struct Pressure {
    percent: u64,
    slow: u8,
    fast: u8,
}
impl Default for Pressure {
    fn default() -> Self {
        Self {
            percent: 100,
            slow: 0,
            fast: 0,
        }
    }
}
impl Pressure {
    fn observe(&mut self, elapsed: Duration) {
        if elapsed >= Duration::from_millis(100) {
            self.fast = 0;
            self.slow += 1;
            if self.slow >= 3 {
                self.percent = (self.percent / 2).max(25);
                self.slow = 0;
            }
        } else if elapsed <= Duration::from_millis(20) {
            self.slow = 0;
            self.fast += 1;
            if self.fast >= 32 {
                self.percent = (self.percent + 10).min(100);
                self.fast = 0;
            }
        } else {
            self.fast = 0;
            self.slow = 0;
        }
    }
}

// Linux CLOCK_BOOTTIME includes suspend, unlike Instant. Measure from
// heartbeat initiation, so neither suspend nor a late response extends a grant.
#[derive(Clone, Copy)]
pub struct LeaseClock {
    monotonic: Instant,
    #[cfg(target_os = "linux")]
    boot: Duration,
}
#[cfg(target_os = "linux")]
fn boot_time() -> Duration {
    let ts = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    Duration::new(ts.tv_sec as u64, ts.tv_nsec as u32)
}
impl LeaseClock {
    pub fn now() -> Self {
        Self {
            monotonic: Instant::now(),
            #[cfg(target_os = "linux")]
            boot: boot_time(),
        }
    }

    fn elapsed(self) -> Duration {
        let elapsed = self.monotonic.elapsed();
        #[cfg(target_os = "linux")]
        let elapsed = elapsed.max(boot_time().checked_sub(self.boot).unwrap_or(Duration::MAX));
        elapsed
    }

    #[cfg(test)]
    fn ago(duration: Duration) -> Self {
        let mut clock = Self::now();
        clock.monotonic -= duration;
        clock
    }
}

struct State {
    policy: Option<(AgentQosPolicy, Instant)>,
    runtime: Option<(RuntimeQos, LeaseClock)>,
    start: Instant,
    upload: Counter,
    download: Counter,
    upload_pressure: Pressure,
    download_pressure: Pressure,
    interactive_until: Option<Instant>,
}

#[derive(Clone)]
pub struct LiveQos {
    local: TransferLimits,
    state: Arc<Mutex<State>>,
}

impl LiveQos {
    pub fn new(local: TransferLimits) -> Self {
        Self {
            local,
            state: Arc::new(Mutex::new(State {
                policy: None,
                runtime: None,
                start: Instant::now(),
                upload: Counter::default(),
                download: Counter::default(),
                upload_pressure: Pressure::default(),
                download_pressure: Pressure::default(),
                interactive_until: None,
            })),
        }
    }

    pub fn apply(&self, policy: AgentQosPolicy) -> MeshResult<()> {
        if policy.revision < 1
            || !(1..=1024).contains(&policy.upload_mib)
            || !(1..=1024).contains(&policy.download_mib)
            || !(64..=1048576).contains(&policy.free_reserve_mib)
            || (policy.fleet_mib != 0 && !(32..=16384).contains(&policy.fleet_mib))
        {
            return Err(MeshError::PeerNotReady);
        }
        let mut state = self.state.lock().expect("QoS lock");
        if state.policy.is_some_and(|(previous, _)| {
            previous.revision > policy.revision || (previous.revision == policy.revision && previous != policy)
        }) {
            return Err(MeshError::PeerNotReady);
        }
        if state.policy.is_none_or(|(previous, at)| {
            previous.revision != policy.revision || at.elapsed() >= Duration::from_secs(90)
        }) {
            state.start = Instant::now();
            state.upload = Counter::default();
            state.download = Counter::default();
            state.upload_pressure = Pressure::default();
            state.download_pressure = Pressure::default();
            state.interactive_until = None;
            state.runtime = None;
        }
        state.policy = Some((policy, Instant::now()));
        Ok(())
    }

    #[cfg(test)]
    pub fn apply_runtime(&self, runtime: Option<RuntimeQos>) -> MeshResult<()> {
        self.apply_runtime_at(runtime, LeaseClock::now())
    }

    pub fn apply_runtime_at(&self, runtime: Option<RuntimeQos>, requested_at: LeaseClock) -> MeshResult<()> {
        let mut state = self.state.lock().expect("QoS lock");
        let (policy, _) = state.policy.ok_or(MeshError::PeerNotReady)?;
        let valid = runtime.filter(|r| {
            r.revision == policy.revision
                && if policy.fleet_mib == 0 {
                    r.upload_bps.is_none() && r.download_bps.is_none()
                } else {
                    (1..=10000).contains(&r.lease_ttl_ms)
                        && requested_at.elapsed() < Duration::from_millis(r.lease_ttl_ms)
                        && [r.upload_bps, r.download_bps].iter().all(|cap| {
                            cap.is_some_and(|v| v == 0 || (v >= 65536 && v <= policy.fleet_mib * 1024 * 1024))
                        })
                }
        });
        state.runtime = valid.map(|r| (r, requested_at));
        if policy.fleet_mib != 0 && state.runtime.is_none() {
            return Err(MeshError::PeerNotReady);
        }
        Ok(())
    }

    fn runtime(state: &State, policy: AgentQosPolicy) -> Option<RuntimeQos> {
        state
            .runtime
            .filter(|(r, at)| {
                r.revision == policy.revision
                    && at.elapsed()
                        < if policy.fleet_mib != 0 {
                            Duration::from_millis(r.lease_ttl_ms)
                        } else {
                            Duration::from_secs(15)
                        }
            })
            .map(|(r, _)| r)
    }

    fn effective(&self, state: &State, policy: AgentQosPolicy, direction: Direction) -> (TransferLimits, &'static str) {
        let central = match direction {
            Direction::Upload => policy.upload_mib,
            Direction::Download => policy.download_mib,
        } * 1024
            * 1024;
        let local = self.local.bytes_per_second;
        let (mut rate, mut reason) = if local != 0 && local < central {
            (local, "local_limit")
        } else {
            (central, "central_limit")
        };
        let runtime = Self::runtime(state, policy);
        if let Some(cap) = runtime.and_then(|r| match direction {
            Direction::Upload => r.upload_bps,
            Direction::Download => r.download_bps,
        }) && cap < rate
        {
            rate = cap;
            reason = "fleet_share";
        }
        if rate == 0 {
            return (
                TransferLimits {
                    bytes_per_second: 0,
                    min_free_bytes: self.local.min_free_bytes.max(policy.free_reserve_mib * 1024 * 1024),
                },
                "lease_wait",
            );
        }
        let base = rate;
        if policy.adaptive_enabled {
            let pressure = match direction {
                Direction::Upload => state.upload_pressure,
                Direction::Download => state.download_pressure,
            };
            if pressure.percent < 100 {
                rate = (rate * pressure.percent / 100).max(1);
                reason = "io_backpressure";
            }
            if matches!(direction, Direction::Upload)
                && state.interactive_until.is_some_and(|until| until > Instant::now())
            {
                // Leave at least 25% of the original bulk lane even during sustained reads.

                let reduced = rate.min(base / 2).max(1);
                if reduced < rate {
                    rate = reduced;
                    reason = "interactive_read";
                }
            }
            if let Some(runtime) = runtime {
                let (percent, playback_reason) = match runtime.playback {
                    PlaybackPressure::Idle => (100, "central_limit"),
                    PlaybackPressure::Active => (50, "music_playback"),
                    PlaybackPressure::AtRisk => (25, "music_buffer_risk"),
                };
                let cap = (base * percent / 100).max(1);
                if cap < rate || (cap == rate && percent != 100) {
                    rate = cap;
                    reason = playback_reason;
                }
            }
        }
        (
            TransferLimits {
                bytes_per_second: rate,
                min_free_bytes: self.local.min_free_bytes.max(policy.free_reserve_mib * 1024 * 1024),
            },
            reason,
        )
    }

    pub fn fleet_enabled(&self) -> bool {
        self.state
            .lock()
            .expect("QoS lock")
            .policy
            .is_some_and(|(policy, _)| policy.fleet_mib != 0)
    }

    pub fn limits(&self, direction: Direction) -> MeshResult<TransferLimits> {
        let state = self.state.lock().expect("QoS lock");
        let (policy, _) = state
            .policy
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(90))
            .ok_or(MeshError::PeerNotReady)?;
        if policy.fleet_mib != 0 && Self::runtime(&state, policy).is_none() {
            return Err(MeshError::PeerNotReady);
        }
        let limits = self.effective(&state, policy, direction).0;
        if policy.fleet_mib != 0 && limits.bytes_per_second == 0 {
            return Err(MeshError::PeerNotReady);
        }
        Ok(limits)
    }

    fn frame_deadline(&self, direction: Direction) -> MeshResult<Option<Instant>> {
        let state = self.state.lock().expect("QoS lock");
        let (policy, _) = state
            .policy
            .filter(|(_, at)| at.elapsed() < Duration::from_secs(90))
            .ok_or(MeshError::PeerNotReady)?;
        if policy.fleet_mib != 0
            && (Self::runtime(&state, policy).is_none()
                || self.effective(&state, policy, direction).0.bytes_per_second == 0)
        {
            return Err(MeshError::PeerNotReady);
        }
        if policy.fleet_mib == 0 {
            return Ok(None);
        }
        let (runtime, started) = state.runtime.ok_or(MeshError::PeerNotReady)?;
        let remaining = Duration::from_millis(runtime.lease_ttl_ms)
            .checked_sub(started.elapsed())
            .filter(|v| !v.is_zero())
            .ok_or(MeshError::PeerNotReady)?;
        Ok(Some(Instant::now() + remaining))
    }

    pub fn observe_io(&self, direction: Direction, elapsed: Duration) {
        let mut state = self.state.lock().expect("QoS lock");
        if !state
            .policy
            .is_some_and(|(policy, at)| policy.adaptive_enabled && at.elapsed() < Duration::from_secs(90))
        {
            return;
        }
        match direction {
            Direction::Upload => &mut state.upload_pressure,
            Direction::Download => &mut state.download_pressure,
        }
        .observe(elapsed);
    }

    pub fn note_interactive_read(&self) {
        let mut state = self.state.lock().expect("QoS lock");
        if state
            .policy
            .is_some_and(|(policy, at)| policy.adaptive_enabled && at.elapsed() < Duration::from_secs(90))
        {
            state.interactive_until = Some(Instant::now() + Duration::from_secs(2));
        }
    }

    pub fn record(&self, direction: Direction, bytes: usize, paced: bool) {
        let mut state = self.state.lock().expect("QoS lock");
        let counter = match direction {
            Direction::Upload => &mut state.upload,
            Direction::Download => &mut state.download,
        };
        counter.bytes = counter.bytes.saturating_add(bytes as u64);
        counter.paced |= paced;
    }

    pub fn sample(&self) -> Option<QosSample> {
        let mut state = self.state.lock().expect("QoS lock");
        let (policy, _) = state.policy.filter(|(_, at)| at.elapsed() < Duration::from_secs(90))?;
        if policy.fleet_mib != 0 && Self::runtime(&state, policy).is_none() {
            return None;
        }
        let elapsed = state.start.elapsed();
        if elapsed < Duration::from_secs(1) {
            return None;
        }
        let upload = std::mem::take(&mut state.upload);
        let download = std::mem::take(&mut state.download);
        state.start = Instant::now();
        if elapsed > Duration::from_secs(120) {
            return None;
        }
        let sample = |counter: Counter, direction| {
            let (limits, reason) = self.effective(&state, policy, direction);
            LaneSample {
                bytes_per_second: (counter.bytes as f64 / elapsed.as_secs_f64()) as u64,
                effective_bytes_per_second: limits.bytes_per_second,
                reason: reason.into(),
                paced: counter.paced,
            }
        };
        Some(QosSample {
            revision: policy.revision,
            window_ms: elapsed.as_millis() as u64,
            upload: sample(upload, Direction::Upload),
            download: sample(download, Direction::Download),
        })
    }
}

#[derive(Clone)]
pub enum LaneLimits {
    Fixed(TransferLimits),
    Live(LiveQos, Direction),
}
impl From<TransferLimits> for LaneLimits {
    fn from(value: TransferLimits) -> Self {
        Self::Fixed(value)
    }
}
impl LaneLimits {
    pub fn current(&self) -> MeshResult<TransferLimits> {
        match self {
            Self::Fixed(limits) => Ok(*limits),
            Self::Live(qos, direction) => qos.limits(*direction),
        }
    }
    pub fn frame_deadline(&self) -> MeshResult<Option<Instant>> {
        match self {
            Self::Fixed(_) => Ok(None),
            Self::Live(qos, direction) => qos.frame_deadline(*direction),
        }
    }

    pub fn observe_io(&self, elapsed: Duration) {
        if let Self::Live(qos, direction) = self {
            qos.observe_io(*direction, elapsed);
        }
    }

    pub fn record(&self, bytes: usize, paced: bool) {
        if let Self::Live(qos, direction) = self {
            qos.record(*direction, bytes, paced);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn policy_combines_local_and_central_and_rejects_stale_revision() {
        let qos = LiveQos::new(TransferLimits {
            bytes_per_second: 2 * 1024 * 1024,
            min_free_bytes: 128 * 1024 * 1024,
        });
        assert!(qos.limits(Direction::Upload).is_err());
        let policy = AgentQosPolicy {
            revision: 1,
            upload_mib: 1,
            download_mib: 8,
            free_reserve_mib: 64,
            adaptive_enabled: false,
            fleet_mib: 0,
        };
        qos.apply(policy).unwrap();
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, 1024 * 1024);
        assert_eq!(
            qos.limits(Direction::Download).unwrap().bytes_per_second,
            2 * 1024 * 1024
        );
        assert_eq!(
            qos.limits(Direction::Download).unwrap().min_free_bytes,
            128 * 1024 * 1024
        );
        qos.apply(AgentQosPolicy {
            revision: 2,
            upload_mib: 4,
            free_reserve_mib: 256,
            ..policy
        })
        .unwrap();
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, 2 * 1024 * 1024);
        assert_eq!(qos.limits(Direction::Upload).unwrap().min_free_bytes, 256 * 1024 * 1024);
        assert!(qos.apply(policy).is_err());
        qos.record(Direction::Upload, 1024, true);
        qos.state.lock().unwrap().start = Instant::now() - Duration::from_secs(2);
        let sample = qos.sample().unwrap();
        assert!(sample.upload.bytes_per_second > 0);
        assert_eq!(sample.upload.reason, "local_limit");
        assert!(sample.upload.paced);
        assert_eq!(sample.download.bytes_per_second, 0);
        assert!(!sample.download.paced);
        qos.state.lock().unwrap().policy = Some((policy, Instant::now() - Duration::from_secs(91)));
        assert!(qos.limits(Direction::Upload).is_err());
    }
    #[test]
    fn adaptive_pressure_and_interactive_read_are_bounded_and_recover() {
        let qos = LiveQos::new(TransferLimits::default());
        let policy = AgentQosPolicy {
            revision: 1,
            upload_mib: 8,
            download_mib: 8,
            free_reserve_mib: 64,
            adaptive_enabled: true,
            fleet_mib: 0,
        };
        qos.apply(policy).unwrap();
        let base = 8 * 1024 * 1024;
        for _ in 0..3 {
            qos.observe_io(Direction::Upload, Duration::from_millis(120));
        }
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, base / 2);
        for _ in 0..12 {
            qos.observe_io(Direction::Upload, Duration::from_millis(120));
        }
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, base / 4);
        assert_eq!(qos.limits(Direction::Download).unwrap().bytes_per_second, base);
        for _ in 0..(32 * 8) {
            qos.observe_io(Direction::Upload, Duration::from_millis(5));
        }
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, base);
        qos.note_interactive_read();
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, base / 2);
        qos.state.lock().unwrap().start = Instant::now() - Duration::from_secs(2);
        assert_eq!(qos.sample().unwrap().upload.reason, "interactive_read");
        qos.state.lock().unwrap().interactive_until = Some(Instant::now() - Duration::from_secs(1));
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, base);
        qos.apply(AgentQosPolicy {
            revision: 2,
            adaptive_enabled: false,
            fleet_mib: 0,
            ..policy
        })
        .unwrap();
        for _ in 0..3 {
            qos.observe_io(Direction::Upload, Duration::from_millis(120));
        }
        qos.note_interactive_read();
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, base);
    }
    #[test]
    fn fleet_share_and_playback_are_dynamic_and_expire_without_policy_revision_change() {
        let qos = LiveQos::new(TransferLimits::default());
        let policy = AgentQosPolicy {
            revision: 1,
            upload_mib: 8,
            download_mib: 8,
            free_reserve_mib: 64,
            adaptive_enabled: true,
            fleet_mib: 32,
        };
        qos.apply(policy).unwrap();
        assert!(qos.limits(Direction::Upload).is_err());
        let runtime = RuntimeQos {
            revision: 1,
            upload_bps: Some(4 * 1024 * 1024),
            download_bps: Some(2 * 1024 * 1024),
            playback: PlaybackPressure::Idle,
            lease_ttl_ms: 10000,
        };
        qos.apply_runtime(Some(runtime)).unwrap();
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, 4 * 1024 * 1024);
        qos.apply_runtime(Some(RuntimeQos {
            playback: PlaybackPressure::Active,
            ..runtime
        }))
        .unwrap();
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, 2 * 1024 * 1024);
        qos.apply_runtime(Some(RuntimeQos {
            playback: PlaybackPressure::AtRisk,
            ..runtime
        }))
        .unwrap();
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, 1024 * 1024);
        assert_eq!(qos.limits(Direction::Download).unwrap().bytes_per_second, 512 * 1024);
        qos.state.lock().unwrap().start = Instant::now() - Duration::from_secs(2);
        assert_eq!(qos.sample().unwrap().upload.reason, "music_buffer_risk");
        qos.apply_runtime(Some(runtime)).unwrap();
        assert_eq!(qos.limits(Direction::Upload).unwrap().bytes_per_second, 4 * 1024 * 1024);
        qos.state.lock().unwrap().runtime = Some((runtime, LeaseClock::ago(Duration::from_secs(16))));
        assert!(qos.limits(Direction::Upload).is_err());
        assert!(qos.apply_runtime(Some(RuntimeQos { revision: 2, ..runtime })).is_err());
    }
    #[test]
    fn zero_grant_is_not_unlimited_and_delayed_response_does_not_extend_lease() {
        let qos = LiveQos::new(TransferLimits::default());
        qos.apply(AgentQosPolicy {
            revision: 1,
            upload_mib: 8,
            download_mib: 8,
            free_reserve_mib: 64,
            adaptive_enabled: false,
            fleet_mib: 32,
        })
        .unwrap();
        let runtime = RuntimeQos {
            revision: 1,
            upload_bps: Some(0),
            download_bps: Some(1048576),
            playback: PlaybackPressure::Idle,
            lease_ttl_ms: 10000,
        };
        qos.apply_runtime(Some(runtime)).unwrap();
        assert!(qos.limits(Direction::Upload).is_err());
        assert_eq!(qos.limits(Direction::Download).unwrap().bytes_per_second, 1048576);
        qos.state.lock().unwrap().start = Instant::now() - Duration::from_secs(2);
        let sample = qos.sample().unwrap();
        assert_eq!(sample.upload.effective_bytes_per_second, 0);
        assert_eq!(sample.upload.reason, "lease_wait");
        assert!(
            qos.apply_runtime_at(Some(runtime), LeaseClock::ago(Duration::from_secs(11)))
                .is_err()
        );
        assert!(qos.limits(Direction::Download).is_err());
        #[cfg(target_os = "linux")]
        {
            qos.apply_runtime(Some(runtime)).unwrap();
            let mut state = qos.state.lock().unwrap();
            let (r, mut clock) = state.runtime.unwrap();
            clock.boot = clock.boot.saturating_sub(Duration::from_secs(11));
            state.runtime = Some((r, clock));
            drop(state);
            assert!(qos.limits(Direction::Download).is_err());
        }
        assert!(
            qos.apply_runtime(Some(RuntimeQos {
                lease_ttl_ms: 0,
                ..runtime
            }))
            .is_err()
        );
    }
}
