//! The Mesa protocol (`spec/protocol.md`).
//!
//! Generated servers and clients share it, and the compiler uses it to
//! derive method IDs and abort codes. It knows nothing of the L-IR: the
//! canonical signature of an operation comes from `mesa_ir::lir::signature`,
//! this crate only hashes it.

pub mod ids;
