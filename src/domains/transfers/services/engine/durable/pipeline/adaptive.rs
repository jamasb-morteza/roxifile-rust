//! Opt-in, bounded batch-boundary feedback. Never grants RPC/replay permission.
use super::{BatchSample, MAX_BATCH, TickOutcome};
use std::{num::NonZeroU32, time::Duration};

const MIB: u64 = 1024 * 1024;
const PROBE_COOLDOWN: u8 = 8;

#[derive(Debug, Clone, Copy)]
struct Baseline {
    latency: Duration,
    rate: f64,
}
#[derive(Debug, Clone, Copy)]
struct Probe {
    previous_width: u32,
    baseline: Baseline,
}

#[derive(Debug)]
pub struct AdaptiveWindow {
    cap: NonZeroU32,
    width: NonZeroU32,
    baseline: Option<Baseline>,
    probe: Option<Probe>,
    healthy: u8,
    slow: u8,
    capacity_waits: u8,
    cooldown: u8,
    profile: Option<(i64, u64)>,
    playback_active: bool,
    feedback_reason: Option<&'static str>,
}

/// Advisory inputs, not authoritative admission. All durable constraints
/// and kernel permits are checked again by the forwarding pipeline.
#[derive(Debug, Clone, Copy)]
pub struct AdaptiveInputs {
    pub transfer: i64,
    pub generation: u64,
    pub retry_history: bool,
    pub durable_width: u32,
    pub scoped_cap: u32,
    pub ready_parts: u32,
    pub competing_upload: bool,
    pub proxy_degraded: bool,
    pub available_memory: Option<u64>,
    pub memory_floor: u64,
    pub playback: crate::domains::transfers::playback::Pressure,
    pub music_policy_enabled: bool,
}

impl AdaptiveWindow {
    pub fn new(cap: NonZeroU32) -> Self {
        let cap = cap.min(NonZeroU32::new(MAX_BATCH as u32).unwrap());
        Self {
            cap,
            width: cap.min(NonZeroU32::new(2).unwrap()),
            baseline: None,
            probe: None,
            healthy: 0,
            slow: 0,
            capacity_waits: 0,
            cooldown: 0,
            profile: None,
            playback_active: false,
            feedback_reason: Some("adaptive_warmup"),
        }
    }
    pub fn width(&self) -> NonZeroU32 {
        self.width
    }
    fn reset(&mut self, width: u32) {
        self.width = NonZeroU32::new(width.max(1)).unwrap().min(self.cap);
        self.baseline = None;
        self.probe = None;
        self.healthy = 0;
        self.slow = 0;
        self.capacity_waits = 0;
        self.cooldown = 0;
    }
    pub fn route_changed(&mut self) {
        self.reset(1);
        self.feedback_reason = Some("route_changed");
        // Keep the profile so the next prepare does not restore width 2.
    }
    pub fn prepare(&mut self, input: AdaptiveInputs) -> NonZeroU32 {
        self.prepare_with_decision(input).requested
    }

    pub fn prepare_with_decision(&mut self, input: AdaptiveInputs) -> super::monitoring::Decision {
        let key = (input.transfer, input.generation);
        if self.profile != Some(key) {
            let initial = if input.retry_history || self.width.get() == 1 {
                1
            } else {
                2
            };
            self.reset(initial);
            self.feedback_reason = Some(if input.retry_history {
                "retry_history"
            } else {
                "adaptive_warmup"
            });
            self.profile = Some(key);
        }
        let memory_cap = input.available_memory.map_or(1, |available| {
            u32::try_from(available.saturating_sub(input.memory_floor) / (2 * MIB))
                .unwrap_or(u32::MAX)
                .max(1)
        });
        if input.proxy_degraded || memory_cap == 1 {
            self.reset(1);
            self.feedback_reason = Some(if input.proxy_degraded {
                "proxy_degraded"
            } else {
                "memory_pressure"
            });
        }
        use crate::domains::transfers::playback::Pressure;
        let active = input.playback != Pressure::Idle;
        if active != self.playback_active {
            // Resume exploration from conservative width when playback ends.
            self.reset(self.width.get().min(2));
            self.feedback_reason = Some(if active { "music_playback" } else { "adaptive_warmup" });
        }
        self.playback_active = active;
        let playback_cap = match input.playback {
            Pressure::Idle => u32::MAX,
            Pressure::Active => 2,
            Pressure::AtRisk => {
                self.reset(1);
                self.feedback_reason = Some("music_buffer_risk");
                1
            }
        };
        let effective = self
            .width
            .get()
            .min(input.durable_width)
            .min(input.scoped_cap)
            .min(input.ready_parts.max(1))
            .min(memory_cap)
            .min(playback_cap)
            .min(if input.competing_upload { 2 } else { u32::MAX });
        let mut reasons = Vec::new();
        if self.width < self.cap {
            reasons.push(self.feedback_reason.unwrap_or("adaptive_feedback"));
        }
        let target = self.width.get();
        for (cap, reason) in [
            (input.durable_width, "transfer_window"),
            (input.scoped_cap, "configured_scope_cap"),
            (input.ready_parts.max(1), "ready_parts_or_window"),
            (memory_cap, "memory_pressure"),
            (playback_cap, "music_playback"),
            (if input.competing_upload { 2 } else { u32::MAX }, "competing_upload"),
        ] {
            if cap < target && cap == effective && !reasons.contains(&reason) {
                reasons.push(reason);
            }
        }
        super::monitoring::Decision {
            requested: NonZeroU32::new(effective.max(1)).unwrap(),
            worker_cap: self.cap.get(),
            adaptive_target: Some(target),
            reasons,
            music_pressure: match input.playback {
                Pressure::Idle if !input.music_policy_enabled => "not_applied",
                Pressure::Idle => "idle",
                Pressure::Active => "active",
                Pressure::AtRisk => "at_risk",
            },
            music_cap: (playback_cap != u32::MAX).then_some(playback_cap),
        }
    }
    pub fn observe(&mut self, outcome: TickOutcome, sample: BatchSample) {
        if sample.flood_wait_seconds > 0
            || sample.proxy_failures > 0
            || matches!(outcome, TickOutcome::ReviewRequired | TickOutcome::CancellationObserved)
        {
            self.reset(1);
            self.feedback_reason = Some(if sample.flood_wait_seconds > 0 {
                "flood_wait"
            } else if sample.proxy_failures > 0 {
                "proxy_degraded"
            } else {
                "provider_review"
            });
            return;
        }
        if outcome == TickOutcome::RetryScheduled || sample.retryable_failures > 0 {
            self.reset(if sample.retryable_failures.saturating_mul(2) >= sample.dispatched {
                1
            } else {
                self.width.get() / 2
            });
            self.feedback_reason = Some("retry_history");
            return;
        }
        if outcome == TickOutcome::WaitingForCapacity || sample.capacity_limited {
            self.healthy = 0;
            self.slow = 0;
            self.capacity_waits = self.capacity_waits.saturating_add(1);
            if self.capacity_waits >= 3 {
                self.reset(self.width.get() / 2);
                self.feedback_reason = Some("capacity_feedback");
            }
            return;
        }
        self.capacity_waits = 0;
        // Never learn from final short tails, idle work, or resource-limited
        // samples. Their throughput is not comparable to a full batch.
        if self.playback_active
            || outcome != TickOutcome::Progress
            || sample.dispatched != self.width.get()
            || sample.acknowledged != sample.dispatched
            || sample.max_latency.is_zero()
            || sample.elapsed.is_zero()
            || sample.acknowledged_bytes == 0
        {
            if let Some(probe) = self.probe.take() {
                self.reset(probe.previous_width);
                self.feedback_reason = Some("probe_backoff");
                self.cooldown = PROBE_COOLDOWN;
            } else {
                self.baseline = None;
                self.healthy = 0;
                self.slow = 0;
            }
            return;
        }
        let rate = sample.acknowledged_bytes as f64 / sample.elapsed.as_secs_f64();
        let current = Baseline {
            latency: sample.max_latency,
            rate,
        };
        let Some(baseline) = self.baseline else {
            self.baseline = Some(current);
            return;
        };
        let latency_ref = self.probe.map_or(baseline.latency, |p| p.baseline.latency);
        if sample.max_latency > latency_ref.saturating_mul(2) || rate < baseline.rate * 0.5 {
            self.healthy = 0;
            self.slow += 1;
            if self.slow >= 2 {
                self.reset(self.width.get() / 2);
                self.feedback_reason = Some("throughput_feedback");
            }
            return;
        }
        self.slow = 0;
        let smoothed = Baseline {
            latency: baseline.latency.mul_f64(0.8) + current.latency.mul_f64(0.2),
            rate: baseline.rate * 0.8 + rate * 0.2,
        };
        self.baseline = Some(smoothed);
        self.healthy += 1;
        if self.healthy < 3 {
            return;
        }
        self.healthy = 0;
        if let Some(probe) = self.probe.take() {
            if smoothed.rate < probe.baseline.rate * 1.05 {
                self.reset(probe.previous_width);
                self.feedback_reason = Some("probe_backoff");
                self.baseline = Some(probe.baseline);
                self.cooldown = PROBE_COOLDOWN;
            }
            return;
        }
        if self.cooldown > 0 {
            self.cooldown = self.cooldown.saturating_sub(3);
            return;
        }
        if self.width < self.cap {
            let previous_width = self.width.get();
            self.reset(previous_width + 1);
            self.feedback_reason = Some("adaptive_probe");
            self.probe = Some(Probe {
                previous_width,
                baseline: smoothed,
            });
        }
    }
}

/// Linux host available memory, not free pages. Unknown readings fall
/// back to sequential; this is advisory, never a hard RSS guarantee.
fn parse_available_memory(text: &str) -> Option<u64> {
    let line = text.lines().find(|line| line.starts_with("MemAvailable:"))?;
    let mut fields = line.split_whitespace();
    fields.next()?;
    let kib = fields.next()?.parse::<u64>().ok()?;
    if fields.next()? != "kB" || fields.next().is_some() {
        return None;
    }
    kib.checked_mul(1024)
}
fn cgroup_headroom(root: &std::path::Path, membership: &str, host: u64) -> Option<u64> {
    // v1 memory accounting is not interpreted as v2.
    if membership.lines().any(|line| {
        line.split(':')
            .nth(1)
            .is_some_and(|controllers| controllers.split(',').any(|name| name == "memory"))
    }) {
        return None;
    }
    let Some(relative) = membership.lines().find_map(|line| line.strip_prefix("0::")) else {
        return Some(host);
    };
    let relative = std::path::Path::new(relative).strip_prefix("/").ok()?;
    if relative
        .components()
        .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    let leaf = root.join(relative);
    if !leaf.is_dir() {
        return None;
    }
    let mut available = host;
    for dir in leaf.ancestors() {
        if !dir.starts_with(root) {
            break;
        }
        match std::fs::read_to_string(dir.join("memory.max")) {
            Ok(limit) if limit.trim() == "max" => {}
            Ok(limit) => {
                let limit = limit.trim().parse::<u64>().ok()?;
                let used = std::fs::read_to_string(dir.join("memory.current"))
                    .ok()?
                    .trim()
                    .parse::<u64>()
                    .ok()?;
                available = available.min(limit.saturating_sub(used));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
        if dir == root {
            break;
        }
    }
    Some(available)
}

fn available_memory() -> Option<u64> {
    let host = parse_available_memory(&std::fs::read_to_string("/proc/meminfo").ok()?)?;
    let membership = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    cgroup_headroom(std::path::Path::new("/sys/fs/cgroup"), &membership, host)
}

pub async fn read_inputs(
    binding: crate::domains::telegram::provider::UploadBinding,
    assigned_proxy: bool,
) -> laravel::Result<AdaptiveInputs> {
    use laravel::db;
    let id = binding.transfer.get();
    let user = binding.user_id;
    let session = binding.session_id;
    let account = binding.account_id;
    let dc = binding.dc_id;
    let config = laravel::config().section::<crate::config::TusProtocol>().clone();
    let row=db::query!("SELECT t.generation,t.retry_count,t.retry_class,t.window_width,t.part_size,t.ingress_bytes,t.confirmed_bytes,t.total_bytes,
        EXISTS(SELECT 1 FROM telegram_transfer_routes b2 JOIN upload_transfers x ON x.id=b2.transfer_id AND x.user_id=b2.user_id
            WHERE b2.user_id={user} AND b2.session_id={session} AND b2.account_id={account} AND b2.dc_id={dc} AND x.id<>t.id
            AND x.state IN ('queued','transferring','retry_waiting') AND x.lease_owner IS NULL AND x.tus_enabled AND x.tus_terminated_at IS NULL
            AND x.protected_header IS NULL AND x.spool_state='retained' AND x.spool_key IS NOT NULL
            AND (x.state<>'retry_waiting' OR x.retry_at<=clock_timestamp())
            AND (x.ingress_bytes=x.total_bytes OR (x.tus_expires_at>clock_timestamp() AND x.ingress_bytes-x.confirmed_bytes>=x.part_size))) AS competing,
        COALESCE({assigned_proxy} AND p.enabled AND EXISTS(SELECT 1 FROM (SELECT DISTINCT ON (h.layer) h.outcome,h.finished_at FROM
            (SELECT id,layer,outcome,finished_at,revision FROM telegram_proxy_probes
                WHERE proxy_id=p.id AND user_id=s.user_id ORDER BY id DESC LIMIT 32) h
            WHERE h.revision=p.revision AND (h.layer IN ('socks5','http_connect') OR ({dc}=2 AND h.layer IN ('dc2','mtproto')))
            ORDER BY h.layer,h.id DESC) latest
            WHERE latest.finished_at>=clock_timestamp()-interval '5 minutes' AND latest.outcome IN ('failed','timeout','auth_rejected')),false) AS degraded
        FROM upload_transfers t JOIN telegram_transfer_routes b ON b.transfer_id=t.id AND b.user_id=t.user_id
        JOIN telegram_sessions s ON s.id=b.session_id AND s.user_id=b.service_owner_id AND b.available
        LEFT JOIN telegram_proxies p ON p.id=(SELECT e.proxy_id FROM telegram_session_enabled_proxies e WHERE e.session_id=s.id AND e.user_id=s.user_id ORDER BY e.position LIMIT 1) AND p.user_id=s.user_id
        WHERE t.id={id} AND t.user_id={user} AND b.session_id={session} AND b.account_id={account} AND b.dc_id={dc}").select_one().await?
        .ok_or(super::DurableError::NotOwned)?;
    let total = u64::try_from(row.try_get::<i64>("total_bytes")?)?;
    let ingress = u64::try_from(row.try_get::<i64>("ingress_bytes")?)?;
    let confirmed = u64::try_from(row.try_get::<i64>("confirmed_bytes")?)?;
    let part = u64::try_from(row.try_get::<i64>("part_size")?)?;
    if confirmed > ingress || ingress > total || part == 0 {
        return Err(super::DurableError::CorruptCheckpoint.into());
    }
    let backlog = ingress - confirmed;
    let ready = if ingress == total {
        backlog.div_ceil(part)
    } else {
        backlog / part
    };
    let retry_class: Option<String> = row.try_get("retry_class")?;
    Ok(AdaptiveInputs {
        transfer: id,
        generation: u64::try_from(row.try_get::<i64>("generation")?)?,
        retry_history: row.try_get::<i32>("retry_count")? > 0 || retry_class.is_some(),
        durable_width: u32::try_from(row.try_get::<i32>("window_width")?)?,
        scoped_cap: config
            .global_parallel_parts
            .min(config.account_parallel_parts)
            .min(config.connection_parallel_parts)
            .min(config.dc_parallel_parts),
        ready_parts: u32::try_from(ready).unwrap_or(u32::MAX),
        competing_upload: row.try_get("competing")?,
        proxy_degraded: row.try_get("degraded")?,
        available_memory: available_memory(),
        memory_floor: u64::from(config.adaptive_memory_floor_mib) * MIB,
        playback: crate::domains::transfers::playback::read(user).await,
        music_policy_enabled: config.music_aware_adaptive,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn full(width: u32, ms: u64) -> BatchSample {
        BatchSample {
            dispatched: width,
            acknowledged: width,
            max_latency: Duration::from_millis(ms),
            acknowledged_bytes: u64::from(width) * 524288,
            elapsed: Duration::from_millis(ms),
            ..Default::default()
        }
    }
    #[test]
    fn stable_batches_grow_slowly_and_never_exceed_cap() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(4).unwrap());
        assert_eq!(a.width().get(), 2);
        for _ in 0..3 {
            a.observe(TickOutcome::Progress, full(2, 100));
        }
        assert_eq!(a.width().get(), 2);
        a.observe(TickOutcome::Progress, full(2, 100));
        assert_eq!(a.width().get(), 3);
        for _ in 0..32 {
            let w = a.width().get();
            a.observe(TickOutcome::Progress, full(w, 100));
        }
        assert_eq!(a.width().get(), 4);
    }
    #[test]
    fn one_latency_spike_is_not_enough_but_repeated_spikes_downshift() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        a.observe(TickOutcome::Progress, full(2, 100));
        a.observe(TickOutcome::Progress, full(2, 300));
        assert_eq!(a.width().get(), 2);
        a.observe(TickOutcome::Progress, full(2, 300));
        assert_eq!(a.width().get(), 1);
    }
    #[test]
    fn idle_partial_and_completed_batches_do_not_grow() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        for _ in 0..10 {
            a.observe(TickOutcome::WaitingForIngress, BatchSample::default());
            a.observe(TickOutcome::Progress, full(1, 100));
            a.observe(TickOutcome::ReadyToPublish, full(2, 100));
        }
        assert_eq!(a.width().get(), 2);
    }
    #[test]
    fn retry_or_uncertainty_downshifts_but_never_below_one() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        a.observe(TickOutcome::RetryScheduled, BatchSample::default());
        assert_eq!(a.width().get(), 1);
        a.observe(TickOutcome::ReviewRequired, BatchSample::default());
        assert_eq!(a.width().get(), 1);
    }
    #[test]
    fn throughput_probe_rejects_flat_goodput_even_with_healthy_latency() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        for _ in 0..4 {
            a.observe(TickOutcome::Progress, full(2, 100));
        }
        assert_eq!(a.width().get(), 3);
        // 50% more bytes but 50% longer wall time: no throughput gain.
        for _ in 0..4 {
            a.observe(TickOutcome::Progress, full(3, 150));
        }
        assert_eq!(a.width().get(), 2);
        for _ in 0..8 {
            a.observe(TickOutcome::Progress, full(2, 100));
        }
        assert_eq!(a.width().get(), 2);
        for _ in 0..4 {
            a.observe(TickOutcome::Progress, full(2, 100));
        }
        assert_eq!(a.width().get(), 3);
    }

    #[test]
    fn sustained_goodput_loss_without_latency_spike_downshifts() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        a.observe(TickOutcome::Progress, full(2, 100));
        let mut slow = full(2, 100);
        slow.elapsed = Duration::from_millis(300);
        a.observe(TickOutcome::Progress, slow);
        assert_eq!(a.width().get(), 2);
        a.observe(TickOutcome::Progress, slow);
        assert_eq!(a.width().get(), 1);
    }

    fn input() -> AdaptiveInputs {
        AdaptiveInputs {
            transfer: 1,
            generation: 1,
            retry_history: false,
            durable_width: 8,
            scoped_cap: 8,
            ready_parts: 32,
            competing_upload: false,
            proxy_degraded: false,
            available_memory: Some(1024 * MIB),
            memory_floor: 256 * MIB,
            playback: Default::default(),
            music_policy_enabled: true,
        }
    }
    fn grow(a: &mut AdaptiveWindow) {
        for _ in 0..48 {
            a.observe(TickOutcome::Progress, full(a.width().get(), 100));
        }
        assert_eq!(a.width().get(), 8);
    }

    #[test]
    fn advisory_limits_compose_without_bypassing_hard_cap() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        assert_eq!(a.prepare(input()).get(), 2);
        grow(&mut a);
        assert_eq!(
            a.prepare(AdaptiveInputs {
                durable_width: 3,
                ..input()
            })
            .get(),
            3
        );
        assert_eq!(
            a.prepare(AdaptiveInputs {
                scoped_cap: 4,
                ..input()
            })
            .get(),
            4
        );
        assert_eq!(
            a.prepare(AdaptiveInputs {
                ready_parts: 1,
                ..input()
            })
            .get(),
            1
        );
        assert_eq!(
            a.prepare(AdaptiveInputs {
                ready_parts: 0,
                ..input()
            })
            .get(),
            1
        );
        assert_eq!(
            a.prepare(AdaptiveInputs {
                competing_upload: true,
                ..input()
            })
            .get(),
            2
        );
        assert_eq!(
            a.prepare(AdaptiveInputs {
                available_memory: Some(262 * MIB),
                ..input()
            })
            .get(),
            3
        );
        assert_eq!(
            a.prepare(AdaptiveInputs {
                available_memory: None,
                ..input()
            })
            .get(),
            1
        );
        assert_eq!(a.width().get(), 1);
        grow(&mut a);
        assert_eq!(
            a.prepare(AdaptiveInputs {
                available_memory: Some(255 * MIB),
                ..input()
            })
            .get(),
            1
        );
        grow(&mut a);
        assert_eq!(
            a.prepare(AdaptiveInputs {
                proxy_degraded: true,
                ..input()
            })
            .get(),
            1
        );
        grow(&mut a);
        assert_eq!(
            a.prepare(AdaptiveInputs {
                generation: 2,
                retry_history: true,
                ..input()
            })
            .get(),
            1
        );
    }

    #[test]
    fn flood_proxy_retry_density_and_capacity_pressure_are_distinct() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        grow(&mut a);
        let mut partial = full(4, 100);
        partial.capacity_limited = true;
        for _ in 0..2 {
            a.observe(TickOutcome::Progress, partial);
        }
        assert_eq!(a.width().get(), 8);
        a.observe(TickOutcome::WaitingForCapacity, BatchSample::default());
        assert_eq!(a.width().get(), 4);
        a.observe(
            TickOutcome::RetryScheduled,
            BatchSample {
                dispatched: 4,
                retryable_failures: 1,
                ..Default::default()
            },
        );
        assert_eq!(a.width().get(), 2);
        a.observe(
            TickOutcome::RetryScheduled,
            BatchSample {
                dispatched: 2,
                retryable_failures: 1,
                ..Default::default()
            },
        );
        assert_eq!(a.width().get(), 1);
        grow(&mut a);
        a.observe(
            TickOutcome::RetryScheduled,
            BatchSample {
                dispatched: 8,
                retryable_failures: 1,
                flood_wait_seconds: 600,
                ..Default::default()
            },
        );
        assert_eq!(a.width().get(), 1);
        grow(&mut a);
        a.observe(
            TickOutcome::ReviewRequired,
            BatchSample {
                proxy_failures: 1,
                ..Default::default()
            },
        );
        assert_eq!(a.width().get(), 1);
        grow(&mut a);
        a.route_changed();
        assert_eq!(a.prepare(input()).get(), 1);
    }

    #[test]
    fn incomplete_probe_is_not_treated_as_capacity_improvement() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        for _ in 0..4 {
            a.observe(TickOutcome::Progress, full(2, 100));
        }
        assert_eq!(a.width().get(), 3);
        a.observe(TickOutcome::WaitingForIngress, BatchSample::default());
        assert_eq!(a.width().get(), 2);
    }

    #[test]
    fn memory_headroom_is_bounded_by_host_and_cgroup_ancestors() -> std::io::Result<()> {
        assert_eq!(
            parse_available_memory("MemFree: 3 kB\nMemAvailable: 1024 kB\n"),
            Some(MIB)
        );
        assert_eq!(parse_available_memory("MemAvailable: 1024 bytes"), None);
        assert_eq!(parse_available_memory("MemFree: 100 kB"), None);
        let root = tempfile::tempdir()?;
        let parent = root.path().join("parent");
        let leaf = parent.join("worker");
        std::fs::create_dir_all(&leaf)?;
        std::fs::write(parent.join("memory.max"), "1000")?;
        std::fs::write(parent.join("memory.current"), "700")?;
        std::fs::write(leaf.join("memory.max"), "max")?;
        assert_eq!(cgroup_headroom(root.path(), "0::/parent/worker", 500), Some(300));
        assert_eq!(cgroup_headroom(root.path(), "0::/parent/worker", 100), Some(100));
        std::fs::write(leaf.join("memory.max"), "200")?;
        std::fs::write(leaf.join("memory.current"), "250")?;
        assert_eq!(cgroup_headroom(root.path(), "0::/parent/worker", 500), Some(0));
        assert_eq!(cgroup_headroom(root.path(), "0::/missing", 500), None);
        assert_eq!(cgroup_headroom(root.path(), "0::/../parent", 500), None);
        assert_eq!(cgroup_headroom(root.path(), "5:memory:/parent", 500), None);
        Ok(())
    }

    #[test]
    fn playback_caps_and_recovers_without_learning_from_throttled_batches() {
        use crate::domains::transfers::playback::Pressure;
        let mut a = AdaptiveWindow::new(NonZeroU32::new(8).unwrap());
        a.prepare(input());
        grow(&mut a);
        let active = AdaptiveInputs {
            playback: Pressure::Active,
            ..input()
        };
        assert_eq!(a.prepare(active).get(), 2);
        for _ in 0..20 {
            a.observe(TickOutcome::Progress, full(2, 100));
        }
        assert_eq!(a.width().get(), 2);
        let risk = AdaptiveInputs {
            playback: Pressure::AtRisk,
            ..input()
        };
        assert_eq!(a.prepare(risk).get(), 1);
        for _ in 0..20 {
            a.observe(TickOutcome::Progress, full(1, 100));
        }
        assert_eq!(a.width().get(), 1);
        assert_eq!(a.prepare(active).get(), 1);
        assert_eq!(a.prepare(input()).get(), 1);
        grow(&mut a);
        assert_eq!(
            a.prepare(AdaptiveInputs {
                playback: Pressure::Active,
                scoped_cap: 1,
                ..input()
            })
            .get(),
            1
        );
    }

    #[test]
    fn configured_sequential_and_hard_cap() {
        let mut a = AdaptiveWindow::new(NonZeroU32::new(1).unwrap());
        for _ in 0..20 {
            a.observe(TickOutcome::Progress, full(1, 100));
        }
        assert_eq!(a.width().get(), 1);
        let mut a = AdaptiveWindow::new(NonZeroU32::new(100).unwrap());
        for _ in 0..100 {
            a.observe(TickOutcome::Progress, full(a.width().get(), 100));
        }
        assert_eq!(a.width().get(), 8);
    }
}
