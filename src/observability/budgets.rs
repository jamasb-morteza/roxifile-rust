//! Runtime resource budget enforcement & evaluation (`ROXI-18D.01–.09`).
use crate::config::ResourceBudgets;
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};

static IN_FLIGHT_PARTS: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub struct InFlightPartGuard {
    _private: (),
}

impl Drop for InFlightPartGuard {
    fn drop(&mut self) {
        let _ = IN_FLIGHT_PARTS.try_update(Ordering::AcqRel, Ordering::Acquire, |current| current.checked_sub(1));
    }
}

pub fn current_in_flight_parts() -> u64 {
    IN_FLIGHT_PARTS.load(Ordering::Acquire)
}

pub fn try_acquire_in_flight_part(limit: u64) -> Option<InFlightPartGuard> {
    if limit == 0 {
        return None;
    }
    let mut observed = IN_FLIGHT_PARTS.load(Ordering::Acquire);
    loop {
        if observed >= limit {
            return None;
        }
        match IN_FLIGHT_PARTS.compare_exchange_weak(observed, observed + 1, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => return Some(InFlightPartGuard { _private: () }),
            Err(actual) => observed = actual,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResourceBudgetCheck {
    pub resource: &'static str,
    pub current: Option<u64>,
    pub limit: u64,
    pub exceeded: bool,
    pub utilization_percent: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ResourceBudgetReport {
    pub any_exceeded: bool,
    pub checks: Vec<ResourceBudgetCheck>,
}

#[derive(Clone, Copy, Debug)]
pub struct ResourceBudgetObserved {
    pub active_transfers: u64,
    pub active_telegram_sessions: u64,
    pub in_flight_parts: u64,
    pub open_fds: Option<u64>,
    pub db_connections_in_use: Option<u64>,
    pub pending_jobs: u64,
    pub process_memory_bytes: Option<u64>,
    pub spool_bytes: u64,
    pub spool_limit_bytes: u64,
    pub cache_entries: u64,
}

fn check(resource: &'static str, current: Option<u64>, limit: u64) -> ResourceBudgetCheck {
    let safe_limit = limit.max(1);
    let exceeded = current.is_some_and(|val| val > safe_limit);
    let utilization_percent = current.map(|val| (val as f64 * 100.0) / safe_limit as f64);
    ResourceBudgetCheck {
        resource,
        current,
        limit: safe_limit,
        exceeded,
        utilization_percent,
    }
}

pub fn evaluate_budgets(budgets: &ResourceBudgets, observed: ResourceBudgetObserved) -> ResourceBudgetReport {
    let b = budgets.normalized();
    let checks = vec![
        check(
            "active_transfers",
            Some(observed.active_transfers),
            b.max_active_transfers,
        ),
        check(
            "active_telegram_sessions",
            Some(observed.active_telegram_sessions),
            b.max_active_telegram_sessions,
        ),
        check("in_flight_parts", Some(observed.in_flight_parts), b.max_in_flight_parts),
        check("open_fds", observed.open_fds, b.max_open_fds),
        check(
            "db_connections",
            observed.db_connections_in_use,
            u64::from(b.max_db_connections),
        ),
        check("pending_jobs", Some(observed.pending_jobs), b.max_pending_jobs),
        check(
            "process_memory_bytes",
            observed.process_memory_bytes,
            b.max_process_memory_bytes,
        ),
        check(
            "spool_bytes",
            Some(observed.spool_bytes),
            observed.spool_limit_bytes.max(1),
        ),
        check("cache_entries", Some(observed.cache_entries), b.max_cache_entries),
    ];
    let any_exceeded = checks.iter().any(|c| c.exceeded);
    ResourceBudgetReport { any_exceeded, checks }
}
