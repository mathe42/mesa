//! The exchangeable clock (ADR 0005, ADR 0010).

use std::cell::Cell;
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

/// A source of time in microseconds since 1970, UTC. It may jump back; the
/// interpreter makes `now()` strictly monotone across transactions.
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
/// handle and gives another to the interpreter.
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
