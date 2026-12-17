//! The exchangeable clock (ADR 0005, ADR 0010, ADR 0013).
//!
//! Shared by the reference interpreter (`mesa-ref`) and the runtime
//! (`mesa-runtime`), so both read time the same way and apply the same
//! rule for the time of a transaction ([`next_time`]).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

/// A source of time in microseconds since 1970, UTC. It may jump back;
/// [`next_time`] makes the time of transactions strictly monotone.
pub trait Clock {
    fn now(&mut self) -> i64;
}

/// The system clock.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&mut self) -> i64 {
        let micros = |d: std::time::Duration| i64::try_from(d.as_micros()).unwrap_or(i64::MAX);
        match SystemTime::now().duration_since(UNIX_EPOCH) {
            Ok(d) => micros(d),
            Err(e) => -micros(e.duration()),
        }
    }
}

/// A clock set by hand. Clones share the same time, so a test keeps one
/// handle and gives another to the interpreter or the store.
#[derive(Clone, Debug, Default)]
pub struct ManualClock(Rc<Cell<i64>>);

impl ManualClock {
    pub fn new(micros: i64) -> Self {
        ManualClock(Rc::new(Cell::new(micros)))
    }

    pub fn set(&self, micros: i64) {
        self.0.set(micros);
    }

    pub fn get(&self) -> i64 {
        self.0.get()
    }
}

impl Clock for ManualClock {
    fn now(&mut self) -> i64 {
        self.0.get()
    }
}

/// The time of a transaction: the clock reading, but at least one
/// microsecond after the last committed transaction (`spec/semantics.md`,
/// section 5.1). The first transaction takes the clock as it is.
pub fn next_time(clock: i64, last: Option<i64>) -> i64 {
    match last {
        Some(last) => clock.max(last.saturating_add(1)),
        None => clock,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_clock_is_after_2026() {
        assert!(SystemClock.now() > 1_767_225_600_000_000);
    }

    #[test]
    fn manual_clock_is_shared() {
        let a = ManualClock::new(5);
        let mut b = a.clone();
        a.set(-7);
        assert_eq!(b.now(), -7);
    }

    #[test]
    fn next_time_is_strictly_monotone() {
        assert_eq!(next_time(100, None), 100);
        assert_eq!(next_time(-5, None), -5);
        assert_eq!(next_time(100, Some(50)), 100);
        assert_eq!(next_time(10, Some(50)), 51);
        assert_eq!(next_time(51, Some(50)), 51);
        assert_eq!(next_time(50, Some(50)), 51);
    }
}
