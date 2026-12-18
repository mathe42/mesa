//! Systems without shared memory in Mesa (macOS, the BSDs): the socket
//! only (ADR 0022).

use std::convert::Infallible;
use std::io;

use crate::layout::Layout;
use crate::region::Region;
use crate::sync::AtomicU64;

/// No segment can exist here.
pub struct Segment(Infallible);

/// No segment can be handed over here.
pub struct Share(Infallible);

fn unsupported() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "gemeinsamer Speicher gibt es nur unter Linux und Windows",
    )
}

impl Segment {
    pub fn create(_layout: Layout) -> io::Result<(Segment, Share)> {
        Err(unsupported())
    }
}

impl Region for Segment {
    fn words(&self) -> &[AtomicU64] {
        match self.0 {}
    }
}

impl Share {
    pub(crate) fn name(&self) -> &str {
        match self.0 {}
    }
}

/// Nothing is ever received here.
pub(crate) struct Received;

impl Segment {
    pub(crate) fn open(_received: Received, _name: &str, _size: usize) -> io::Result<Segment> {
        Err(unsupported())
    }
}

pub(crate) fn send_reply(
    stream: &std::os::unix::net::UnixStream,
    reply: &[u8],
    _share: Option<&Share>,
) -> io::Result<()> {
    use std::io::Write;
    (&*stream).write_all(reply)
}

pub(crate) fn recv_reply_head(
    stream: &std::os::unix::net::UnixStream,
    head: &mut [u8],
) -> io::Result<Received> {
    use std::io::Read;
    (&*stream).read_exact(head)?;
    Ok(Received)
}
