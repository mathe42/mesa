//! The runtime of generated Mesa servers.
//!
//! It provides generic building blocks; generated code only wires them up
//! with concrete types, keys and limits (MVP concept, section 6):
//!
//! - [`Store`]: the LMDB environment with the layout of `spec/storage.md`,
//!   created or checked against the schema on open, with its catalog
//!   (format version, schema digest, `auto` counters and keys, last time);
//! - [`Store::read`] and [`Store::write`]: transactions. A write reads the
//!   clock once, makes its time strictly monotone, and commits rows,
//!   counters and time together or not at all;
//! - [`prefix_scan`] (with filter, over `i/` and `iu/` indexes),
//!   [`prefix_exists`], [`key_exists`], [`get_row`] and the methods of
//!   [`Write`]: table and index access with the key encoding of
//!   `mesa-codec`.
//!
//! Threads, sockets and the protocol come in S4. [`Store::write`] is the
//! place the writer thread will call.

mod env;
mod error;
mod store;

pub use env::open_env;
pub use error::{RtError, TxnError};
pub use store::{
    FORMAT_VERSION, IdKeys, Index, IndexSpec, Outcome, Rows, ScanIndex, Store, StoreSpec, Table,
    TableSpec, UniqueIndex, Write, get_row, index_entries, key_exists, prefix_exists, prefix_scan,
    table_rows, unique_entries,
};

/// The read transaction handed to read building blocks.
pub use heed::RoTxn;
