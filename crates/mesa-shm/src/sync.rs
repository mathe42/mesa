//! The atomics of the mailbox: from `std`, or from `loom` for the model of
//! the wake-up protocol (`--cfg loom`).

#[cfg(loom)]
pub use loom::sync::atomic::{AtomicU64, Ordering, fence};
#[cfg(not(loom))]
pub use std::sync::atomic::{AtomicU64, Ordering, fence};

#[cfg(loom)]
pub(crate) fn spin_loop() {
    loom::thread::yield_now();
}
#[cfg(not(loom))]
pub(crate) fn spin_loop() {
    std::hint::spin_loop();
}
