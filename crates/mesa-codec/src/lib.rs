//! Encodings of Mesa that end up in stored data and therefore must be
//! right from the start (MVP concept, section 11):
//!
//! - [`key`]: the order-preserving key encoding (`spec/keys.md`);
//! - [`ids`]: the permutation behind `auto` (`spec/keys.md`), with
//!   [`siphash`] as its round function;
//! - [`row`]: stored rows, a format byte and postcard (`spec/storage.md`).
//!
//! The crate knows nothing about LMDB or the L-IR. Generated code and the
//! runtime call it with concrete types.

pub mod ids;
pub mod key;
pub mod row;
pub mod siphash;
