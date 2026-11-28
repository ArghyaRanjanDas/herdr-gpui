//! Bounded, non-identifying diagnostics for dials refused as busy.

use std::{
    collections::HashMap,
    sync::{Mutex, PoisonError},
};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) enum BusyReason {
    // keep-sorted start
    ListenerQueueFull,
    ListenerUnavailable,
    PerDialerAddressLimit,
    PerKeyLimit,
    PerRouteLimit,
    TotalSessionLimit,
    // keep-sorted end
}

impl BusyReason {
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::PerRouteLimit => "per_route_limit",
            Self::TotalSessionLimit => "total_session_limit",
            Self::PerKeyLimit => "per_key_limit",
            Self::PerDialerAddressLimit => "per_dialer_address_limit",
            Self::ListenerQueueFull => "listener_queue_full",
            Self::ListenerUnavailable => "listener_unavailable",
        }
    }
}

pub(super) const fn log_milestone(dials: u64) -> bool {
    dials.is_power_of_two()
}

#[derive(Debug, Default)]
pub(super) struct BusyDials {
    counts: Mutex<HashMap<BusyReason, u64>>,
}

impl BusyDials {
    pub(super) fn record(&self, reason: BusyReason) -> u64 {
        let mut counts = self.counts.lock().unwrap_or_else(PoisonError::into_inner);
        let count = counts.entry(reason).or_default();
        *count = count.saturating_add(1);
        *count
    }
}

#[cfg(test)]
mod tests;
