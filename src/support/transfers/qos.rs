use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkClass {
    Download,
    Upload,
    Publish,
}

// Weighted, work-conserving rotation. A busy/empty class cannot monopolize
// discovery; publication is selected even under a continuous upload backlog.
const ROTATION: [WorkClass; 6] = [
    WorkClass::Download,
    WorkClass::Upload,
    WorkClass::Download,
    WorkClass::Publish,
    WorkClass::Download,
    WorkClass::Upload,
];

#[derive(Default)]
pub struct DispatchOrder {
    cursor: usize,
}

impl DispatchOrder {
    pub fn candidates(&self) -> impl Iterator<Item = (usize, WorkClass)> + use<> {
        let start = self.cursor;
        (0..ROTATION.len()).map(move |offset| {
            let slot = (start + offset) % ROTATION.len();
            (slot, ROTATION[slot])
        })
    }

    pub fn dispatched(&mut self, slot: usize) {
        self.cursor = (slot + 1) % ROTATION.len();
    }
}

/// Conservative byte-envelope pacing for bulk part batches. It does not
/// claim a hard wire-speed limit (the provider controls actual RPC timing).
pub struct BulkPacer {
    bytes_per_second: u64,
    next_at: Instant,
}
impl BulkPacer {
    pub fn new(kib_per_second: u32, now: Instant) -> Self {
        Self {
            bytes_per_second: u64::from(kib_per_second) * 1024,
            next_at: now,
        }
    }

    pub fn ready(&self, now: Instant) -> bool {
        now >= self.next_at
    }

    pub fn charge(&mut self, now: Instant, max_bytes: u64) {
        if self.bytes_per_second != 0 {
            self.next_at = now + Duration::from_secs_f64(max_bytes as f64 / self.bytes_per_second as f64);
        }
    }

    pub fn remaining(&self, now: Instant) -> Duration {
        self.next_at.saturating_duration_since(now)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadClass {
    Bulk,
    Interactive,
    /// Authorized signature-verified inline audio/video requests only.
    Playback,
}

const INTERACTIVE_RANGE_MAX: u64 = 2 * 1024 * 1024;

/// Only explicitly bounded small byte intervals receive the reserved lane.
/// Open-ended, malformed, multipart and If-Range requests stay bulk.
pub fn read_class(range: Option<&str>, if_range: bool) -> ReadClass {
    if if_range {
        return ReadClass::Bulk;
    }
    let Some((a, b)) = range
        .and_then(|s| s.strip_prefix("bytes="))
        .and_then(|s| s.split_once('-'))
    else {
        return ReadClass::Bulk;
    };
    let number = |s: &str| {
        if !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()) {
            s.parse::<u64>().ok()
        } else {
            None
        }
    };
    let length = if a.is_empty() {
        number(b)
    } else {
        number(a)
            .zip(number(b))
            .and_then(|(start, end)| end.checked_sub(start)?.checked_add(1))
    };
    if length.is_some_and(|n| n > 0 && n <= INTERACTIVE_RANGE_MAX) {
        ReadClass::Interactive
    } else {
        ReadClass::Bulk
    }
}

#[derive(Default)]
struct AdmissionState {
    counts: [usize; 3],
    owners: HashMap<(i64, usize), usize>,
}

/// Fixed per-process lane reservations, with per-owner isolation. No waiting
/// under a database transaction; rejected requests may retry.
#[derive(Clone, Default)]
pub struct ReadAdmission(Arc<Mutex<AdmissionState>>);

pub struct ReadPermit {
    admission: ReadAdmission,
    owner: i64,
    lane: usize,
}

impl ReadAdmission {
    pub fn try_acquire(&self, owner: i64, class: ReadClass) -> Option<ReadPermit> {
        let lane = match class {
            ReadClass::Bulk => 0,
            ReadClass::Interactive => 1,
            ReadClass::Playback => 2,
        };
        let mut state = self.0.lock().ok()?;
        if state.counts[lane] >= 2 || state.owners.contains_key(&(owner, lane)) {
            return None;
        }
        state.counts[lane] += 1;
        state.owners.insert((owner, lane), 1);
        Some(ReadPermit {
            admission: self.clone(),
            owner,
            lane,
        })
    }
}
impl Drop for ReadPermit {
    fn drop(&mut self) {
        if let Ok(mut state) = self.admission.0.lock() {
            state.counts[self.lane] -= 1;
            state.owners.remove(&(self.owner, self.lane));
        }
    }
}

pub(crate) fn admit_read(owner: i64, class: ReadClass) -> Option<ReadPermit> {
    static ADMISSION: OnceLock<ReadAdmission> = OnceLock::new();
    ADMISSION.get_or_init(ReadAdmission::default).try_acquire(owner, class)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weighted_rotation_is_fair_and_work_conserving() {
        let mut order = DispatchOrder::default();
        let mut actual = Vec::new();
        for _ in 0..12 {
            let (slot, class) = order.candidates().next().unwrap();
            actual.push(class);
            order.dispatched(slot);
        }
        assert_eq!(&actual[..6], &ROTATION);
        assert_eq!(&actual[6..], &ROTATION);
        for _ in 0..12 {
            let (slot, class) = order.candidates().find(|(_, c)| *c == WorkClass::Upload).unwrap();
            assert_eq!(class, WorkClass::Upload);
            order.dispatched(slot);
        }
    }

    #[test]
    fn pacing_is_bounded_and_nonblocking() {
        let now = Instant::now();
        let mut pacer = BulkPacer::new(1024, now);
        assert!(pacer.ready(now));
        pacer.charge(now, 2 * 1024 * 1024);
        assert!(!pacer.ready(now + Duration::from_secs(1)));
        assert_eq!(pacer.remaining(now), Duration::from_secs(2));
        assert!(pacer.ready(now + Duration::from_secs(2)));
        let mut unlimited = BulkPacer::new(0, now);
        unlimited.charge(now, 4 * 1024 * 1024);
        assert!(unlimited.ready(now));
    }

    #[test]
    fn bulk_cannot_consume_reserved_range_capacity() {
        let admission = ReadAdmission::default();
        let a = admission.try_acquire(1, ReadClass::Bulk).unwrap();
        let b = admission.try_acquire(2, ReadClass::Bulk).unwrap();
        assert!(admission.try_acquire(3, ReadClass::Bulk).is_none());
        let c = admission.try_acquire(1, ReadClass::Interactive).unwrap();
        let d = admission.try_acquire(3, ReadClass::Interactive).unwrap();
        assert!(admission.try_acquire(4, ReadClass::Interactive).is_none());
        assert!(admission.try_acquire(1, ReadClass::Interactive).is_none());
        drop(a);
        assert!(admission.try_acquire(2, ReadClass::Bulk).is_none());
        assert!(admission.try_acquire(3, ReadClass::Bulk).is_some());
        drop((b, c, d));
        assert!(admission.try_acquire(1, ReadClass::Interactive).is_some());
    }

    #[test]
    fn playback_is_independent_of_bulk_and_interactive_and_releases_on_drop() {
        let admission = ReadAdmission::default();
        let mut held = Vec::new();
        for class in [ReadClass::Bulk, ReadClass::Interactive] {
            for owner in [1, 2] {
                held.push(admission.try_acquire(owner, class).unwrap());
            }
            assert!(admission.try_acquire(3, class).is_none());
        }
        let first = admission.try_acquire(1, ReadClass::Playback).unwrap();
        assert!(admission.try_acquire(1, ReadClass::Playback).is_none());
        let second = admission.try_acquire(3, ReadClass::Playback).unwrap();
        assert!(admission.try_acquire(4, ReadClass::Playback).is_none());
        drop(first);
        let replacement = admission.try_acquire(4, ReadClass::Playback).unwrap();
        assert!(admission.try_acquire(1, ReadClass::Playback).is_none());
        drop((second, replacement));
        assert!(admission.try_acquire(1, ReadClass::Playback).is_some());
        assert!(admission.try_acquire(4, ReadClass::Bulk).is_none());
        assert!(admission.try_acquire(4, ReadClass::Interactive).is_none());
        drop(held);
    }

    #[test]
    fn range_lane_classification_is_conservative() {
        for range in ["bytes=0-2097151", "bytes=100-199", "bytes=-512"] {
            assert_eq!(read_class(Some(range), false), ReadClass::Interactive);
        }
        for range in [
            "bytes=0-",
            "bytes=0-2097152",
            "bytes=0-1,4-5",
            "bytes=-0",
            "bytes=5-3",
            "bytes=+1-2",
            "bytes=0-18446744073709551615",
        ] {
            assert_eq!(read_class(Some(range), false), ReadClass::Bulk);
        }
        assert_eq!(read_class(None, false), ReadClass::Bulk);
        assert_eq!(read_class(Some("bytes=0-1"), true), ReadClass::Bulk);
    }
}
