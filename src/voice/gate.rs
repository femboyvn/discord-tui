use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// Audio permission checked in both the producer and the Songbird source.
/// Every release invalidates existing samples, even on a very rapid re-press.
/// A device/transport fault additionally blocks all new presses until recovery.
#[derive(Clone, Default)]
pub struct Gate(Arc<AtomicU64>);

const OPEN: u64 = 1;
const FAULT: u64 = 2;

impl Gate {
    pub fn ticket(&self) -> Option<u64> {
        let value = self.0.load(Ordering::Acquire);
        (value & OPEN != 0).then_some(value)
    }

    pub(crate) fn start(&self) -> bool {
        self.0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |old| {
                (old & FAULT == 0).then_some(old | OPEN)
            })
            .is_ok()
    }

    pub(crate) fn stop(&self) {
        let _ = self
            .0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                Some((value & !OPEN).wrapping_add(4))
            });
    }

    pub(crate) fn fault(&self) {
        let _ = self
            .0
            .try_update(Ordering::AcqRel, Ordering::Acquire, |value| {
                Some((value & !OPEN).wrapping_add(4) | FAULT)
            });
    }

    #[cfg(any(test, feature = "voice"))]
    pub(crate) fn recover(&self) {
        self.0.fetch_and(!(FAULT | OPEN), Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn samples_from_before_release_or_failure_are_invalid_after_rearming() {
        let gate = Gate::default();
        let callback = gate.clone();
        assert!(gate.start());
        let first = callback.ticket().unwrap();
        gate.stop();
        assert!(callback.ticket().is_none());
        assert!(gate.start());
        assert_ne!(callback.ticket(), Some(first));
        callback.fault();
        assert!(gate.ticket().is_none() && !gate.start());
        gate.recover();
        assert!(gate.ticket().is_none());
    }
}
