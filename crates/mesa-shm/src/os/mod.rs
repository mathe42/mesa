//! The segment of the operating system: the only module with `unsafe`
//! (ADR 0022, E1). It maps memory, unmaps it, and on Windows calls the
//! API that creates and protects the section. Everything else of the
//! crate sees the mapping only as `&[AtomicU64]`.
//!
//! - Linux: an anonymous `memfd`, sealed against shrinking and growing,
//!   handed over with `SCM_RIGHTS`.
//! - Windows: a section of the paging file with a random name and an
//!   access list for the current user only.
//! - Elsewhere: no shared memory; creating or opening a segment fails.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{Segment, Share};
#[cfg(target_os = "linux")]
pub(crate) use linux::{recv_reply_head, send_reply};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Segment, Share};
#[cfg(windows)]
pub(crate) use windows::{recv_reply_head, send_reply};

#[cfg(not(any(target_os = "linux", windows)))]
mod other;
#[cfg(not(any(target_os = "linux", windows)))]
pub use other::{Segment, Share};
#[cfg(not(any(target_os = "linux", windows)))]
pub(crate) use other::{recv_reply_head, send_reply};
