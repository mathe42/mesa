//! The mailbox of one connection (`spec/protocol.md`, sections 7.3 to
//! 7.5): one request and one response at a time.
//!
//! Every access to the shared words is atomic. A frame is copied word by
//! word with relaxed loads and stores; the sequence number that publishes
//! it is stored after the frame and loaded before it (release/acquire), so
//! the reader sees the whole frame. What a hostile peer writes at the same
//! time can only change the bytes that are copied, never where or how many:
//! lengths are checked against the slot before anything is copied.
//!
//! Waiting: spin on the peer's sequence number for a budget, then set the
//! own "sleeps" flag, look again, and block on the [`Bell`]. The side that
//! publishes stores its number and then reads the peer's flag, and rings if
//! the flag is set. Both sides put a sequentially consistent fence between
//! their store and their load (Dekker): either the sleeper sees the new
//! number, or the publisher sees the flag, and no wake-up is lost. Fences
//! rather than SeqCst accesses, because loom models only the fences
//! exactly (`tests/loom.rs`).

use std::io;
use std::time::{Duration, Instant};

use crate::layout::{HEADER, Layout, MAGIC, VERSION, word};
use crate::region::Region;
use crate::sync::{AtomicU64, Ordering, fence, spin_loop};

/// The length that announces a frame over the socket instead of the slot.
const ON_SOCKET: u64 = u64::MAX;

/// How long a sleeping side blocks before it looks at the flags again.
/// It bounds how long a side waits for a peer that ended without the
/// socket saying so (seen with `AF_UNIX` on Windows, ADR 0022).
pub const SLEEP_LIMIT: Duration = Duration::from_secs(1);

/// Wakes the other side, and waits to be woken: in Mesa one byte `00` over
/// the socket of the connection.
pub trait Bell {
    /// Wakes the other side. Must never block: if the bell cannot be rung
    /// now, an earlier ring is still pending, which wakes the peer as well.
    fn ring(&mut self) -> io::Result<()>;

    /// Blocks until the bell rings, `limit` has passed or the other side
    /// ended.
    fn sleep(&mut self, limit: Duration) -> io::Result<Wake>;
}

/// Why [`Bell::sleep`] returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    Rung,
    TimedOut,
    /// The other side is gone: the socket ended or failed.
    Ended,
}

/// Where the frame of a new request or response is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Incoming {
    /// In the slot, this many bytes; checked against the slot's size.
    Slot(usize),
    /// On the socket, after any bell bytes.
    OnSocket,
}

/// What [`ClientEnd::send`] and [`ServerEnd::respond`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sent {
    /// The frame did not fit into the slot: the caller sends it over the
    /// socket now, after ringing.
    pub on_socket: bool,
    /// The peer sleeps: the caller rings the bell.
    pub ring: bool,
}

/// The server's end of a mailbox. Reads nothing from the shared words but
/// the client's sequence number, request length and flags, and never reads
/// back what it wrote.
pub struct ServerEnd<R> {
    region: R,
    layout: Layout,
    /// The last request number seen.
    seen: u64,
}

impl<R: Region> ServerEnd<R> {
    /// Takes a fresh, zeroed region of at least `layout.size()` bytes and
    /// writes the header. Panics if the region is too small.
    pub fn new(region: R, layout: Layout) -> ServerEnd<R> {
        let w = region.words();
        assert!(w.len() * 8 >= layout.size(), "the region is too small");
        w[word::MAGIC].store(MAGIC, Ordering::Relaxed);
        w[word::VERSION].store(VERSION, Ordering::Relaxed);
        w[word::REQUEST].store(layout.request() as u64, Ordering::Relaxed);
        w[word::RESPONSE].store(layout.response() as u64, Ordering::Release);
        ServerEnd {
            region,
            layout,
            seen: 0,
        }
    }

    pub fn region(&self) -> &R {
        &self.region
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    fn words(&self) -> &[AtomicU64] {
        self.region.words()
    }

    /// A new request, if the client published one since the last call.
    /// An error is a broken protocol: the length is beyond the slot.
    pub fn poll(&mut self) -> io::Result<Option<Incoming>> {
        let v = self.words()[word::REQ_SEQ].load(Ordering::Acquire);
        if v == self.seen {
            return Ok(None);
        }
        self.seen = v;
        self.incoming().map(Some)
    }

    fn incoming(&self) -> io::Result<Incoming> {
        let len = self.words()[word::REQ_LEN].load(Ordering::Relaxed);
        incoming(len, self.layout.request())
    }

    /// Waits for the next request: spins for `spin`, then sleeps on the
    /// bell; `before_block` runs right before the first sleep. `None` when
    /// the client ended the connection.
    pub fn wait(
        &mut self,
        spin: Duration,
        bell: &mut impl Bell,
        before_block: impl FnMut(),
    ) -> io::Result<Option<Incoming>> {
        let changed = wait_change(
            self.region.words(),
            Sides {
                seq: word::REQ_SEQ,
                sleeps: word::SERVER_SLEEPS,
                peer_closed: word::CLIENT_CLOSED,
            },
            self.seen,
            spin,
            bell,
            before_block,
        )?;
        match changed {
            None => Ok(None),
            Some(v) => {
                self.seen = v;
                self.incoming().map(Some)
            }
        }
    }

    /// Copies the request frame of [`Incoming::Slot`] into `dst`. Panics
    /// if `len` is beyond the slot.
    pub fn read_request(&self, len: usize, dst: &mut Vec<u8>) {
        assert!(len <= self.layout.request(), "beyond the request slot");
        copy_out(self.words(), HEADER, len, dst);
    }

    /// Writes the response to the last request and publishes it; a frame
    /// larger than the slot is announced for the socket.
    pub fn respond(&self, frame: &[u8]) -> Sent {
        let w = self.words();
        let on_socket = frame.len() > self.layout.response();
        if on_socket {
            w[word::RESP_LEN].store(ON_SOCKET, Ordering::Relaxed);
        } else {
            copy_in(w, self.layout.response_at(), frame);
            w[word::RESP_LEN].store(frame.len() as u64, Ordering::Relaxed);
        }
        w[word::RESP_SEQ].store(self.seen, Ordering::Release);
        fence(Ordering::SeqCst);
        Sent {
            on_socket,
            ring: w[word::CLIENT_SLEEPS].load(Ordering::Relaxed) != 0,
        }
    }

    /// Marks the connection as ended by the server; true if the client
    /// sleeps and should be rung.
    pub fn close(&self) -> bool {
        let w = self.words();
        w[word::SERVER_CLOSED].store(1, Ordering::Release);
        fence(Ordering::SeqCst);
        w[word::CLIENT_SLEEPS].load(Ordering::Relaxed) != 0
    }
}

/// The client's end of a mailbox.
pub struct ClientEnd<R> {
    region: R,
    layout: Layout,
    /// The number of the last request sent.
    seq: u64,
}

impl<R: Region> ClientEnd<R> {
    /// Opens the mailbox in a region the server set up: checks magic,
    /// version and that both slots lie inside the region.
    pub fn open(region: R) -> io::Result<ClientEnd<R>> {
        let w = region.words();
        let bad = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_string());
        if w.len() * 8 < HEADER {
            return Err(bad("das Segment ist kleiner als sein Kopf"));
        }
        let response = w[word::RESPONSE].load(Ordering::Acquire);
        if w[word::MAGIC].load(Ordering::Relaxed) != MAGIC {
            return Err(bad("das Segment beginnt nicht mit MESA-SHM"));
        }
        if w[word::VERSION].load(Ordering::Relaxed) != VERSION {
            return Err(bad("das Segment hat eine unbekannte Layout-Version"));
        }
        let request = w[word::REQUEST].load(Ordering::Relaxed);
        let layout = usize::try_from(request)
            .ok()
            .zip(usize::try_from(response).ok())
            .and_then(|(q, r)| Layout::new(q, r))
            .filter(|l| l.size() <= w.len() * 8)
            .ok_or_else(|| bad("die Plätze des Segments passen nicht in das Segment"))?;
        let seq = w[word::REQ_SEQ].load(Ordering::Relaxed);
        Ok(ClientEnd {
            region,
            layout,
            seq,
        })
    }

    pub fn region(&self) -> &R {
        &self.region
    }

    pub fn layout(&self) -> Layout {
        self.layout
    }

    fn words(&self) -> &[AtomicU64] {
        self.region.words()
    }

    /// Writes a request frame and publishes it; a frame larger than the
    /// slot is announced for the socket.
    pub fn send(&mut self, frame: &[u8]) -> Sent {
        let w = self.region.words();
        let on_socket = frame.len() > self.layout.request();
        if on_socket {
            w[word::REQ_LEN].store(ON_SOCKET, Ordering::Relaxed);
        } else {
            copy_in(w, HEADER, frame);
            w[word::REQ_LEN].store(frame.len() as u64, Ordering::Relaxed);
        }
        self.seq = self.seq.wrapping_add(1);
        w[word::REQ_SEQ].store(self.seq, Ordering::Release);
        fence(Ordering::SeqCst);
        Sent {
            on_socket,
            ring: w[word::SERVER_SLEEPS].load(Ordering::Relaxed) != 0,
        }
    }

    /// Waits for the response to the last request: spins for `spin`, then
    /// sleeps on the bell. `None` when the server ended the connection
    /// without answering.
    pub fn wait(&mut self, spin: Duration, bell: &mut impl Bell) -> io::Result<Option<Incoming>> {
        let w = self.region.words();
        let before = self.seq.wrapping_sub(1);
        let current = w[word::RESP_SEQ].load(Ordering::Acquire);
        // The response may already be there; otherwise the number still
        // names the request before.
        let changed = if current == self.seq {
            Some(current)
        } else {
            wait_change(
                w,
                Sides {
                    seq: word::RESP_SEQ,
                    sleeps: word::CLIENT_SLEEPS,
                    peer_closed: word::SERVER_CLOSED,
                },
                before,
                spin,
                bell,
                || {},
            )?
        };
        match changed {
            None => Ok(None),
            Some(v) if v == self.seq => {
                let len = w[word::RESP_LEN].load(Ordering::Relaxed);
                incoming(len, self.layout.response()).map(Some)
            }
            Some(_) => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "der Server beantwortete eine andere Anfrage",
            )),
        }
    }

    /// Copies the response frame of [`Incoming::Slot`] into `dst`. Panics
    /// if `len` is beyond the slot.
    pub fn read_response(&self, len: usize, dst: &mut Vec<u8>) {
        assert!(len <= self.layout.response(), "beyond the response slot");
        copy_out(self.words(), self.layout.response_at(), len, dst);
    }

    /// Marks the connection as ended by the client; true if the server
    /// sleeps and should be rung.
    pub fn close(&self) -> bool {
        let w = self.words();
        w[word::CLIENT_CLOSED].store(1, Ordering::Release);
        fence(Ordering::SeqCst);
        w[word::SERVER_SLEEPS].load(Ordering::Relaxed) != 0
    }
}

fn incoming(len: u64, slot: usize) -> io::Result<Incoming> {
    if len == ON_SOCKET {
        Ok(Incoming::OnSocket)
    } else if len > slot as u64 {
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("die Länge {len} ist größer als der Platz von {slot} Bytes"),
        ))
    } else {
        Ok(Incoming::Slot(len as usize))
    }
}

/// The words a waiting side uses: the number it waits on, its own sleep
/// flag and the peer's closed flag.
struct Sides {
    seq: usize,
    sleeps: usize,
    peer_closed: usize,
}

/// Waits until the word `sides.seq` differs from `old`; its new value, or
/// `None` if the peer ended first.
fn wait_change(
    w: &[AtomicU64],
    sides: Sides,
    old: u64,
    spin: Duration,
    bell: &mut impl Bell,
    mut before_block: impl FnMut(),
) -> io::Result<Option<u64>> {
    let seq = &w[sides.seq];
    if !spin.is_zero() {
        let start = Instant::now();
        let mut i = 0u32;
        loop {
            let v = seq.load(Ordering::Acquire);
            if v != old {
                return Ok(Some(v));
            }
            i = i.wrapping_add(1);
            if i.is_multiple_of(64) && start.elapsed() >= spin {
                break;
            }
            spin_loop();
        }
    }
    before_block();
    let sleeps = &w[sides.sleeps];
    loop {
        sleeps.store(1, Ordering::Relaxed);
        // Between our flag and the peer's words (Dekker, see above). The
        // closed flag needs it as much as the number: without it, both
        // sides could miss each other on closing (found by loom).
        fence(Ordering::SeqCst);
        let v = seq.load(Ordering::Acquire);
        if v != old {
            sleeps.store(0, Ordering::Relaxed);
            return Ok(Some(v));
        }
        if w[sides.peer_closed].load(Ordering::Acquire) != 0 {
            sleeps.store(0, Ordering::Relaxed);
            return Ok(None);
        }
        let wake = bell.sleep(SLEEP_LIMIT);
        sleeps.store(0, Ordering::Relaxed);
        match wake? {
            Wake::Rung | Wake::TimedOut => {}
            Wake::Ended => {
                // An answer published right before the end still counts.
                let v = seq.load(Ordering::Acquire);
                return Ok((v != old).then_some(v));
            }
        }
    }
}

/// Copies `len` bytes from byte offset `at` (a multiple of 8) of `w` into
/// `dst`, word by word. Panics if the range is beyond `w`.
///
/// `dst` is zeroed to whole words first and then overwritten: in O4 this
/// counted fewer instructions than appending word by word or going through
/// a block on the stack, and it is fast for large frames (ADR 0022, B3).
fn copy_out(w: &[AtomicU64], at: usize, len: usize, dst: &mut Vec<u8>) {
    debug_assert_eq!(at % 8, 0);
    let n = len.div_ceil(8);
    let src = &w[at / 8..at / 8 + n];
    dst.clear();
    dst.resize(n * 8, 0);
    let (words, _) = dst.as_chunks_mut::<8>();
    for (d, s) in words.iter_mut().zip(src) {
        *d = s.load(Ordering::Relaxed).to_le_bytes();
    }
    dst.truncate(len);
}

/// Copies `src` to byte offset `at` (a multiple of 8) of `w`, word by
/// word; the last word is padded with zeros. Panics if the range is beyond
/// `w`.
fn copy_in(w: &[AtomicU64], at: usize, src: &[u8]) {
    debug_assert_eq!(at % 8, 0);
    let dst = &w[at / 8..at / 8 + src.len().div_ceil(8)];
    let (words, rest) = src.as_chunks::<8>();
    for (d, s) in dst.iter().zip(words) {
        d.store(u64::from_le_bytes(*s), Ordering::Relaxed);
    }
    if !rest.is_empty() {
        let mut last = [0u8; 8];
        last[..rest.len()].copy_from_slice(rest);
        dst[dst.len() - 1].store(u64::from_le_bytes(last), Ordering::Relaxed);
    }
}

#[cfg(all(test, not(loom)))]
mod tests;
