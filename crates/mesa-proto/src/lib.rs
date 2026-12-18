//! The Mesa protocol (`spec/protocol.md`).
//!
//! Generated servers and clients share it, and the compiler uses it to
//! derive method IDs and abort codes. It knows nothing of the L-IR: the
//! canonical signature of an operation comes from `mesa_ir::lir::signature`,
//! this crate only hashes it.
//!
//! - [`frame`]: request and response headers, status and error codes;
//! - [`ids`]: method IDs and abort codes;
//! - [`payload`]: postcard payloads and the fingerprint of parameters;
//! - [`stream`]: waiting on a byte stream, spin first, then block;
//! - [`wire`]: the data format of postcard without serde, for generated code;
//! - `api` (feature `api`): the model of `api.json`.

#[cfg(any(feature = "api", test))]
pub mod api;
pub mod frame;
pub mod ids;
pub mod payload;
pub mod stream;
pub mod wire;
