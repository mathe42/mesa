//! Shared memory between a Mesa server and a client on the same machine
//! (`spec/protocol.md`, section 7; ADR 0022).
//!
//! A connection that asks for it gets a segment of its own: a header with
//! sequence numbers, lengths and flags, a request slot and a response slot
//! ([`Layout`]). The client writes a request frame into its slot and bumps
//! its number; the server copies the frame out before it looks at it,
//! writes the response into its slot and bumps its number. A side that
//! finds nothing spins for a budget, then announces that it sleeps and
//! blocks on a [`Bell`]: in Mesa one byte over the connection's socket.
//!
//! The logic of the mailbox ([`ServerEnd`], [`ClientEnd`]) is safe code
//! over a `&[AtomicU64]` ([`Region`]): every access to the shared words is
//! atomic, so whatever the other process writes at the same time, reading
//! is well defined. `unsafe` is confined to mapping and unmapping the
//! segment and the calls into the operating system (module `os`).
//!
//! Over the socket of the connection ([`accept`], [`connect`]) the client
//! asks for a segment and the server hands it over; afterwards the socket
//! carries only bell bytes ([`SocketBell`]) and frames that do not fit into
//! a slot ([`write_frame`], [`read_frame_start`]).

mod layout;
mod mailbox;
#[allow(unsafe_code)]
mod os;
mod region;
mod socket;
mod sync;

pub use layout::Layout;
pub use mailbox::{Bell, ClientEnd, Incoming, SLEEP_LIMIT, Sent, ServerEnd, Wake};
pub use os::{Segment, Share};
pub use region::{HeapRegion, Region};
pub use socket::{
    HANDSHAKE_LIMIT, HELLO, HELLO_LEN, IO_LIMIT, MAGIC, SocketBell, accept, connect,
    read_frame_rest, read_frame_start, write_frame,
};
pub use sync::AtomicU64;
