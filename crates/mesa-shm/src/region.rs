//! The memory a mailbox works on: a slice of atomic words.

use std::rc::Rc;
use std::sync::Arc;

use crate::sync::AtomicU64;

/// Memory shared between the two ends of a connection, seen as atomic
/// words. A mapped segment of the operating system is one; a
/// [`HeapRegion`] is another, for tests and models in one process.
pub trait Region {
    fn words(&self) -> &[AtomicU64];
}

impl<R: Region + ?Sized> Region for &R {
    fn words(&self) -> &[AtomicU64] {
        (**self).words()
    }
}

impl<R: Region + ?Sized> Region for Arc<R> {
    fn words(&self) -> &[AtomicU64] {
        (**self).words()
    }
}

impl<R: Region + ?Sized> Region for Rc<R> {
    fn words(&self) -> &[AtomicU64] {
        (**self).words()
    }
}

/// A region on the heap, zeroed like a fresh segment.
pub struct HeapRegion(Box<[AtomicU64]>);

impl HeapRegion {
    /// A region of `bytes` bytes, rounded up to whole words.
    pub fn new(bytes: usize) -> HeapRegion {
        HeapRegion((0..bytes.div_ceil(8)).map(|_| AtomicU64::new(0)).collect())
    }
}

impl Region for HeapRegion {
    fn words(&self) -> &[AtomicU64] {
        &self.0
    }
}
