//! Provider-independent upload geometry and a bounded acknowledgement reducer.
//! Durable ownership, source verification and persistence belong to the transfer worker.

pub mod durable;
mod lifecycle;
pub mod playback;
pub(crate) mod protected;
pub mod qos;

pub use lifecycle::{InvalidTransition, UploadEvent, UploadState};

use std::collections::BTreeMap;
use std::num::{NonZeroU32, NonZeroU64};

use thiserror::Error;

mod byte_units;
pub use byte_units::{ByteLength, ByteOffset, ByteRange, FileSize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct ByteCount(u64);

impl ByteCount {
    pub const ZERO: Self = Self(0);
    pub const MAX: Self = Self(i64::MAX as u64);

    pub fn new(value: u64) -> Result<Self, TransferError> {
        if value > i64::MAX as u64 {
            return Err(TransferError::InvalidByteCount);
        }
        Ok(Self(value))
    }

    pub const fn get(self) -> u64 {
        self.0
    }

    pub const fn to_db(self) -> i64 {
        // Construction enforces the signed BIGINT limit.
        self.0 as i64
    }

    pub fn from_db(value: i64) -> Result<Self, TransferError> {
        Self::new(u64::try_from(value).map_err(|_| TransferError::InvalidByteCount)?)
    }

    pub fn checked_add(self, other: Self) -> Result<Self, TransferError> {
        Self::new(self.0.checked_add(other.0).ok_or(TransferError::InvalidByteCount)?)
    }

    pub fn checked_sub(self, other: Self) -> Result<Self, TransferError> {
        Self::new(self.0.checked_sub(other.0).ok_or(TransferError::InvalidByteCount)?)
    }

    pub fn parse_decimal(value: &str) -> Result<Self, TransferError> {
        if value.is_empty()
            || value.len() > 19
            || (value.len() > 1 && value.starts_with('0'))
            || !value.bytes().all(|b| b.is_ascii_digit())
        {
            return Err(TransferError::InvalidByteCount);
        }
        Self::new(value.parse().map_err(|_| TransferError::InvalidByteCount)?)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Generation(NonZeroU64);

impl Generation {
    pub fn new(value: u64) -> Result<Self, TransferError> {
        if value > i64::MAX as u64 {
            return Err(TransferError::InvalidGeneration);
        }
        NonZeroU64::new(value).map(Self).ok_or(TransferError::InvalidGeneration)
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }

    pub fn next(self) -> Result<Self, TransferError> {
        Self::new(self.0.get() + 1)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct PartIndex(u32);

impl PartIndex {
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    pub const fn get(self) -> u32 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartRange {
    index: PartIndex,
    start: ByteCount,
    end: ByteCount,
}

impl PartRange {
    pub const fn index(self) -> PartIndex {
        self.index
    }
    pub const fn start(self) -> ByteCount {
        self.start
    }
    pub const fn end(self) -> ByteCount {
        self.end
    }

    pub fn len(self) -> u64 {
        self.end.get() - self.start.get()
    }

    pub fn is_empty(self) -> bool {
        self.start == self.end
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartPlan {
    total: ByteCount,
    part_size: NonZeroU32,
    part_count: u32,
}

impl PartPlan {
    pub fn new(total: ByteCount, part_size: NonZeroU32, provider_limit: NonZeroU32) -> Result<Self, TransferError> {
        let count = total.get().div_ceil(u64::from(part_size.get()));
        if count > u64::from(provider_limit.get()) {
            return Err(TransferError::PartLimitExceeded);
        }
        Ok(Self {
            total,
            part_size,
            part_count: count as u32,
        })
    }

    pub const fn part_count(self) -> u32 {
        self.part_count
    }

    pub fn part(self, index: PartIndex) -> Result<PartRange, TransferError> {
        if index.get() >= self.part_count {
            return Err(TransferError::UnknownPart);
        }
        let start = u64::from(index.get()) * u64::from(self.part_size.get());
        let end = (start + u64::from(self.part_size.get())).min(self.total.get());
        let range = ByteRange::new(
            ByteOffset::new(start)?,
            ByteLength::new(end - start)?,
            FileSize::new(self.total.get())?,
        )?;
        Ok(PartRange {
            index,
            start: range.start().bytes(),
            end: range.end().bytes(),
        })
    }

    fn cursor(self, offset: ByteCount) -> Result<u32, TransferError> {
        if offset == self.total {
            return Ok(self.part_count);
        }
        let size = u64::from(self.part_size.get());
        if offset > self.total || !offset.get().is_multiple_of(size) {
            return Err(TransferError::InvalidCheckpoint);
        }
        Ok((offset.get() / size) as u32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sha256Digest([u8; 32]);

impl Sha256Digest {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartClaim {
    pub generation: Generation,
    pub part: PartIndex,
    pub attempt: NonZeroU64,
    pub digest: Sha256Digest,
}

#[derive(Debug, Clone, Copy)]
pub struct PartCheckpoint {
    pub claim: PartClaim,
    pub acknowledged: bool,
}

#[derive(Debug, PartialEq, Eq, Error)]
pub enum TransferError {
    #[error("byte count must be a nonnegative PostgreSQL bigint or canonical decimal string")]
    InvalidByteCount,
    #[error("invalid or exhausted generation")]
    InvalidGeneration,
    #[error("provider part limit exceeded")]
    PartLimitExceeded,
    #[error("part is outside the upload plan")]
    UnknownPart,
    #[error("invalid committed checkpoint")]
    InvalidCheckpoint,
    #[error("ingress offset would decrease or exceed total size")]
    InvalidIngress,
    #[error("part is outside the bounded forwarding window")]
    OutsideWindow,
    #[error("part has not been fully committed")]
    UncommittedPart,
    #[error("claim belongs to a stale generation")]
    StaleGeneration,
    #[error("part is already acknowledged")]
    AlreadyAcknowledged,
    #[error("claim does not match the current attempt")]
    InvalidClaim,
    #[error("part source digest changed")]
    SourceChanged,
}

/// A transient reducer of a durable worker checkpoint. Never use as sole transfer state.
#[derive(Debug)]
pub struct UploadWindow {
    plan: PartPlan,
    generation: Generation,
    width: NonZeroU32,
    ingress: ByteCount,
    confirmed: ByteCount,
    next_part: u32,
    pending: BTreeMap<PartIndex, PartCheckpoint>,
}

impl UploadWindow {
    pub fn restore(
        plan: PartPlan,
        generation: Generation,
        width: NonZeroU32,
        ingress: ByteCount,
        confirmed: ByteCount,
    ) -> Result<Self, TransferError> {
        let next_part = plan.cursor(confirmed)?;
        if confirmed > ingress || ingress > plan.total {
            return Err(TransferError::InvalidCheckpoint);
        }
        Ok(Self {
            plan,
            generation,
            width,
            ingress,
            confirmed,
            next_part,
            pending: BTreeMap::new(),
        })
    }

    /// Restore the pending rows from the same atomic durable snapshot as the cursor.
    /// The caller must fence prior workers and verify source digests before dispatch.
    pub fn restore_pending(
        plan: PartPlan,
        generation: Generation,
        width: NonZeroU32,
        ingress: ByteCount,
        confirmed: ByteCount,
        rows: impl IntoIterator<Item = PartCheckpoint>,
    ) -> Result<Self, TransferError> {
        let mut window = Self::restore(plan, generation, width, ingress, confirmed)?;
        for row in rows {
            if window.pending.contains_key(&row.claim.part)
                || (row.acknowledged && row.claim.part.get() == window.next_part)
            {
                return Err(TransferError::InvalidCheckpoint);
            }
            window.claim(row.claim)?;
            window.pending.insert(row.claim.part, row);
        }
        Ok(window)
    }

    pub fn pending(&self) -> impl Iterator<Item = PartCheckpoint> + '_ {
        self.pending.values().copied()
    }

    pub const fn ingress(&self) -> ByteCount {
        self.ingress
    }

    pub const fn confirmed(&self) -> ByteCount {
        self.confirmed
    }

    pub fn backlog(&self) -> ByteCount {
        ByteCount(self.ingress.get() - self.confirmed.get())
    }

    pub fn parts_ready(&self) -> bool {
        self.confirmed == self.plan.total
    }

    pub fn commit_ingress(&mut self, offset: ByteCount) -> Result<(), TransferError> {
        if offset < self.ingress || offset > self.plan.total {
            return Err(TransferError::InvalidIngress);
        }
        self.ingress = offset;
        Ok(())
    }

    pub fn claim(&mut self, claim: PartClaim) -> Result<PartRange, TransferError> {
        if claim.generation != self.generation {
            return Err(TransferError::StaleGeneration);
        }
        let range = self.plan.part(claim.part)?;
        let index = claim.part.get();
        if index < self.next_part {
            return Err(TransferError::AlreadyAcknowledged);
        }
        if index - self.next_part >= self.width.get() {
            return Err(TransferError::OutsideWindow);
        }
        if range.end > self.ingress {
            return Err(TransferError::UncommittedPart);
        }
        if let Some(previous) = self.pending.get(&claim.part) {
            if previous.acknowledged {
                return Err(TransferError::AlreadyAcknowledged);
            }
            if previous.claim.digest != claim.digest {
                return Err(TransferError::SourceChanged);
            }
            if claim.attempt <= previous.claim.attempt {
                return Err(TransferError::InvalidClaim);
            }
        }
        self.pending.insert(
            claim.part,
            PartCheckpoint {
                claim,
                acknowledged: false,
            },
        );
        Ok(range)
    }

    pub fn acknowledge(&mut self, claim: PartClaim) -> Result<ByteCount, TransferError> {
        if claim.generation != self.generation {
            return Err(TransferError::StaleGeneration);
        }
        if claim.part.get() < self.next_part {
            return Err(TransferError::AlreadyAcknowledged);
        }
        let pending = self.pending.get_mut(&claim.part).ok_or(TransferError::InvalidClaim)?;
        if pending.claim != claim {
            return Err(TransferError::InvalidClaim);
        }
        pending.acknowledged = true;
        while self
            .pending
            .get(&PartIndex(self.next_part))
            .is_some_and(|part| part.acknowledged)
        {
            let index = PartIndex(self.next_part);
            let range = self.plan.part(index)?;
            self.pending.remove(&index);
            self.confirmed = range.end;
            self.next_part += 1;
        }
        Ok(self.confirmed)
    }

    /// The caller must durably fence the old worker and retain exact source bytes first.
    pub fn restart_generation(&mut self, generation: Generation) -> Result<(), TransferError> {
        if self.generation.next()? != generation {
            return Err(TransferError::InvalidGeneration);
        }
        self.generation = generation;
        self.confirmed = ByteCount::ZERO;
        self.next_part = 0;
        self.pending.clear();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(n: u64) -> ByteCount {
        ByteCount::new(n).unwrap()
    }
    fn nz(n: u32) -> NonZeroU32 {
        NonZeroU32::new(n).unwrap()
    }
    fn generation(n: u64) -> Generation {
        Generation::new(n).unwrap()
    }
    fn plan(total: u64) -> PartPlan {
        PartPlan::new(bytes(total), nz(4), nz(100)).unwrap()
    }
    fn claim(index: u32, generation_value: u64, attempt: u64) -> PartClaim {
        PartClaim {
            generation: generation(generation_value),
            part: PartIndex::new(index),
            attempt: NonZeroU64::new(attempt).unwrap(),
            digest: Sha256Digest::from_bytes([index as u8; 32]),
        }
    }
    fn window(total: u64, committed: u64, width: u32) -> UploadWindow {
        UploadWindow::restore(plan(total), generation(1), nz(width), bytes(committed), bytes(0)).unwrap()
    }

    #[test]
    fn geometry_handles_empty_exact_and_partial_parts() {
        assert_eq!(plan(0).part_count(), 0);
        assert_eq!(plan(8).part_count(), 2);
        let p = plan(9);
        assert_eq!(p.part_count(), 3);
        assert_eq!(p.part(PartIndex::new(2)).unwrap().len(), 1);
        assert_eq!(p.part(PartIndex::new(3)), Err(TransferError::UnknownPart));
        assert_eq!(
            PartPlan::new(bytes(9), nz(4), nz(2)),
            Err(TransferError::PartLimitExceeded)
        );
        assert_eq!(ByteCount::new(u64::MAX), Err(TransferError::InvalidByteCount));
        assert_eq!(
            generation(i64::MAX as u64).next(),
            Err(TransferError::InvalidGeneration)
        );
    }

    #[test]
    fn forwards_only_complete_committed_parts_within_window() {
        let mut w = window(13, 7, 2);
        assert!(w.claim(claim(0, 1, 1)).is_ok());
        assert_eq!(w.claim(claim(1, 1, 1)), Err(TransferError::UncommittedPart));
        assert_eq!(w.claim(claim(2, 1, 1)), Err(TransferError::OutsideWindow));
        w.commit_ingress(bytes(8)).unwrap();
        assert!(w.claim(claim(1, 1, 1)).is_ok());
        assert_eq!(w.commit_ingress(bytes(7)), Err(TransferError::InvalidIngress));
        assert_eq!(w.commit_ingress(bytes(14)), Err(TransferError::InvalidIngress));
    }

    #[test]
    fn out_of_order_acknowledgements_fold_only_contiguous_prefix() {
        let mut w = window(9, 9, 3);
        for i in 0..3 {
            w.claim(claim(i, 1, 1)).unwrap();
        }
        assert_eq!(w.acknowledge(claim(2, 1, 1)).unwrap(), bytes(0));
        assert_eq!(w.acknowledge(claim(1, 1, 1)).unwrap(), bytes(0));
        assert!(!w.parts_ready());
        assert_eq!(w.backlog(), bytes(9));
        assert_eq!(w.acknowledge(claim(0, 1, 1)).unwrap(), bytes(9));
        assert!(w.parts_ready());
        assert_eq!(w.backlog(), bytes(0));
        assert!(w.pending.is_empty());
    }

    #[test]
    fn retry_rejects_changed_source_and_stale_attempt() {
        let mut w = window(8, 8, 2);
        let first = claim(0, 1, 1);
        w.claim(first).unwrap();
        let mut changed = claim(0, 1, 2);
        changed.digest = Sha256Digest::from_bytes([255; 32]);
        assert_eq!(w.claim(changed), Err(TransferError::SourceChanged));
        let next = claim(0, 1, 2);
        w.claim(next).unwrap();
        assert_eq!(w.acknowledge(first), Err(TransferError::InvalidClaim));
        assert_eq!(w.acknowledge(next).unwrap(), bytes(4));
        assert_eq!(w.acknowledge(next), Err(TransferError::AlreadyAcknowledged));
    }

    #[test]
    fn generation_restart_retains_ingress_but_rejects_old_ack() {
        let mut w = window(8, 8, 2);
        let first = claim(0, 1, 1);
        w.claim(first).unwrap();
        w.acknowledge(first).unwrap();
        assert_eq!(
            w.restart_generation(generation(3)),
            Err(TransferError::InvalidGeneration)
        );
        w.restart_generation(generation(2)).unwrap();
        assert_eq!(w.ingress(), bytes(8));
        assert_eq!(w.confirmed(), bytes(0));
        assert_eq!(w.acknowledge(first), Err(TransferError::StaleGeneration));
        let next = claim(0, 2, 1);
        w.claim(next).unwrap();
        assert_eq!(w.acknowledge(next).unwrap(), bytes(4));
    }

    #[test]
    fn checkpoint_requires_alignment_and_committed_bytes() {
        assert!(matches!(
            UploadWindow::restore(plan(9), generation(1), nz(2), bytes(9), bytes(5)),
            Err(TransferError::InvalidCheckpoint)
        ));
        assert!(matches!(
            UploadWindow::restore(plan(9), generation(1), nz(2), bytes(3), bytes(4)),
            Err(TransferError::InvalidCheckpoint)
        ));
        let w = UploadWindow::restore(plan(9), generation(1), nz(2), bytes(9), bytes(9)).unwrap();
        assert!(w.parts_ready());
    }

    #[test]
    fn durable_snapshot_restores_out_of_order_ack_and_attempt() {
        let mut original = window(12, 12, 3);
        for i in 0..3 {
            original.claim(claim(i, 1, 1)).unwrap();
        }
        original.acknowledge(claim(2, 1, 1)).unwrap();
        let mut restored =
            UploadWindow::restore_pending(plan(12), generation(1), nz(3), bytes(12), bytes(0), original.pending())
                .unwrap();
        assert_eq!(restored.claim(claim(2, 1, 2)), Err(TransferError::AlreadyAcknowledged));
        restored.claim(claim(0, 1, 2)).unwrap();
        assert_eq!(restored.acknowledge(claim(0, 1, 1)), Err(TransferError::InvalidClaim));
        assert_eq!(restored.acknowledge(claim(0, 1, 2)).unwrap(), bytes(4));
        assert_eq!(restored.acknowledge(claim(1, 1, 1)).unwrap(), bytes(12));
        assert!(restored.parts_ready());
    }

    #[test]
    fn rejects_inconsistent_or_duplicate_snapshot_rows() {
        let row = PartCheckpoint {
            claim: claim(0, 1, 1),
            acknowledged: true,
        };
        assert!(matches!(
            UploadWindow::restore_pending(plan(8), generation(1), nz(2), bytes(8), bytes(0), [row],),
            Err(TransferError::InvalidCheckpoint)
        ));
        let row = PartCheckpoint {
            claim: claim(1, 1, 1),
            acknowledged: false,
        };
        assert!(matches!(
            UploadWindow::restore_pending(plan(8), generation(1), nz(2), bytes(8), bytes(0), [row, row],),
            Err(TransferError::InvalidCheckpoint)
        ));
    }

    #[test]
    fn all_three_part_ack_orders_produce_the_same_cursor() {
        for order in [[0, 1, 2], [0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            let mut w = window(9, 9, 3);
            for i in 0..3 {
                w.claim(claim(i, 1, 1)).unwrap();
            }
            let mut acknowledged = [false; 3];
            for index in order {
                acknowledged[index as usize] = true;
                let prefix = acknowledged.iter().take_while(|&&ack| ack).count() as u64;
                assert_eq!(w.acknowledge(claim(index, 1, 1)).unwrap(), bytes((prefix * 4).min(9)));
            }
            assert!(w.parts_ready());
        }
    }

    #[test]
    fn window_size_stays_bounded_as_cursor_advances() {
        let mut w = window(400, 400, 2);
        for i in 0..100 {
            let c = claim(i, 1, 1);
            w.claim(c).unwrap();
            assert!(w.pending.len() <= 2);
            w.acknowledge(c).unwrap();
        }
        assert!(w.parts_ready());
    }
}
