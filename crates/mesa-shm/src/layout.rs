//! The layout of a segment (`spec/protocol.md`, section 7.2): a header of
//! 4 KiB, then the request slot, then the response slot. Every field of the
//! header is one aligned 64-bit word.

/// `MESA-SHM` as a word: the first word of every segment.
pub(crate) const MAGIC: u64 = u64::from_le_bytes(*b"MESA-SHM");
/// The version of this layout.
pub(crate) const VERSION: u64 = 1;
/// The size of the header in bytes; the request slot starts here.
pub(crate) const HEADER: usize = 4096;

/// Word indices of the header. The client's line starts at byte 128 and
/// the server's at byte 256, so they never share a cache line (nor a pair
/// of lines, which some processors fetch together).
pub(crate) mod word {
    pub const MAGIC: usize = 0;
    pub const VERSION: usize = 1;
    pub const REQUEST: usize = 2;
    pub const RESPONSE: usize = 3;
    pub const REQ_SEQ: usize = 16;
    pub const REQ_LEN: usize = 17;
    pub const CLIENT_SLEEPS: usize = 18;
    pub const CLIENT_CLOSED: usize = 19;
    pub const RESP_SEQ: usize = 32;
    pub const RESP_LEN: usize = 33;
    pub const SERVER_SLEEPS: usize = 34;
    pub const SERVER_CLOSED: usize = 35;
}

/// The sizes of the two slots of a segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    request: usize,
    response: usize,
}

impl Layout {
    /// The layout of the MVP: 64 KiB for requests, 256 KiB for responses
    /// (ADR 0022, E3). `open_todos` with 500 rows of the longest titles
    /// needs about 118 KB.
    pub const DEFAULT: Layout = Layout {
        request: 64 << 10,
        response: 256 << 10,
    };

    /// A layout with these slot sizes: multiples of 8, at least 64 bytes
    /// each, the whole segment below 4 GiB.
    pub fn new(request: usize, response: usize) -> Option<Layout> {
        let ok = |n: usize| n >= 64 && n.is_multiple_of(8);
        let size = HEADER.checked_add(request)?.checked_add(response)?;
        (ok(request) && ok(response) && u32::try_from(size).is_ok())
            .then_some(Layout { request, response })
    }

    /// The size of the request slot in bytes.
    pub fn request(&self) -> usize {
        self.request
    }

    /// The size of the response slot in bytes.
    pub fn response(&self) -> usize {
        self.response
    }

    /// The size of the whole segment in bytes.
    pub fn size(&self) -> usize {
        HEADER + self.request + self.response
    }

    /// The byte offset of the response slot.
    pub(crate) fn response_at(&self) -> usize {
        HEADER + self.request
    }
}
