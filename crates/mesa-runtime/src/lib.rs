//! The runtime of generated Mesa servers.
//!
//! It provides generic building blocks; generated code only wires them up
//! with concrete types, keys and limits (MVP concept, section 6):
//!
//! - [`Store`]: the LMDB environment with the layout of `spec/storage.md`,
//!   created or checked against the schema on open, with its catalog
//!   (format version, schema digest, `auto` counters and keys, last time);
//! - [`Store::read`], [`Store::write`] and [`Store::execute`]:
//!   transactions. A write reads the clock once, makes its time strictly
//!   monotone, and commits rows, counters and time together or not at
//!   all; `execute` adds the replay protection of `_requests`;
//! - [`prefix_scan`] (with filter, over `i/` and `iu/` indexes),
//!   [`prefix_exists`], [`key_exists`], [`get_row`] and the methods of
//!   [`Write`]: table and index access with the key encoding of
//!   `mesa-codec`.
//!
//! - [`Service`]: the seam to generated code, with the generic glue its
//!   method table calls ([`service`]);
//! - [`Dispatcher`]: header checks, queries in the calling thread, the
//!   writer thread for transactions; independent of the transport;
//! - [`Transport`], [`UnixSocket`] and [`run`]: the socket server.

mod dispatch;
mod error;
mod server;
pub mod service;
mod shm;
mod store;
mod transport;

pub use dispatch::{After, Checked, DEFAULT_MAX_REQUEST, Dispatcher, GroupLimit, ReadSlot};
pub use error::{RtError, TxnError};
/// The data format of postcard without serde, for generated code
/// (ADR 0018).
pub use mesa_proto::wire;
pub use server::{
    ServerConfig, main, migrate, parse_args, parse_size, run, serve, serve_connection,
};
pub use service::{AbortCode, Args, MethodKind, Service};
pub use store::{
    FORMAT_VERSION, FORMAT_VERSION_1, Group, IdKeys, Index, IndexEntry, IndexSpec, Migration,
    Outcome, RequestEntry, Rows, ScanIndex, Store, StoreSpec, Table, TableSpec, UniqueEntry,
    UniqueIndex, Write, get_row, index_entries, key_exists, prefix_exists, prefix_scan, table_rows,
    unique_entries,
};
pub use store::{
    StoredRow, get_row_bytes, prefix_scan_entries, prefix_scan_entries_into, prefix_scan_into,
    row_error, wire_row,
};

pub use transport::{
    Connection, MAX_SOCKET_PATH, Peer, Transport, UnixSocket, check_socket_path, connect,
};

/// The clock of a server: generated code needs no direct dependency.
pub use mesa_clock::{Clock, SystemClock};
/// Key building and reading for generated code (`spec/keys.md`).
pub use mesa_codec::key::{KeyBuf, KeyReader};
/// A response as the generated `Service` answers it.
pub use mesa_proto::frame::Response;
/// The default spin before a connection blocks (ADR 0017).
pub use mesa_proto::stream::DEFAULT_SPIN;

/// The read transaction handed to read building blocks.
pub use mesa_lmdb::RoTxn;
