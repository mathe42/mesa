//! The socket of a connection with shared memory (`spec/protocol.md`,
//! sections 7.1 and 7.4): the handshake, the bell and frames that do not
//! fit into a slot.
//!
//! While the connection uses shared memory, its socket is non-blocking;
//! only sleeping, the handshake and frames over the socket block, each
//! with a time limit, and switch back afterwards.

use std::io::{self, Read, Write};
use std::time::Duration;

#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(windows)]
use uds_windows::UnixStream;

use crate::layout::Layout;
use crate::mailbox::{Bell, ClientEnd, ServerEnd, Wake};
use crate::os::{self, Segment};

/// The first four bytes a client sends to ask for shared memory, where a
/// request frame would begin with `MESA`.
pub const MAGIC: [u8; 4] = *b"MSHM";

/// The length of the handshake request: as long as a request header, so a
/// server without shared memory, which reads a whole header before it
/// looks at the magic, sees it and closes (`spec/protocol.md`, section
/// 7.1).
pub const HELLO_LEN: usize = 40;

/// The whole request of the handshake: magic, version 1, flags 0, then
/// zeros up to the length of a request header.
pub const HELLO: [u8; HELLO_LEN] = {
    let mut h = [0u8; HELLO_LEN];
    h[0] = b'M';
    h[1] = b'S';
    h[2] = b'H';
    h[3] = b'M';
    h[5] = 1;
    h
};

/// The fixed part of the reply.
const REPLY: usize = 24;

/// The longest name of a segment a client accepts.
const MAX_NAME: usize = 256;

/// How long a frame over the socket may take.
pub const IO_LIMIT: Duration = Duration::from_secs(10);

/// How long the client waits for the reply to its handshake. A server with
/// shared memory answers at once; one without closes, but on Windows the
/// end of an `AF_UNIX` connection does not always arrive (ADR 0014, B1;
/// ADR 0022, B2): silence counts as a refusal.
pub const HANDSHAKE_LIMIT: Duration = Duration::from_secs(2);

fn reply(status: u8, layout: Option<Layout>, name: &str) -> Vec<u8> {
    let mut r = Vec::with_capacity(REPLY + name.len());
    r.extend_from_slice(&MAGIC);
    r.extend_from_slice(&1u16.to_be_bytes());
    r.push(status);
    r.push(0);
    let (size, request, response) =
        layout.map_or((0, 0, 0), |l| (l.size(), l.request(), l.response()));
    for n in [size, request, response] {
        r.extend_from_slice(&(n as u32).to_be_bytes());
    }
    r.extend_from_slice(&(name.len() as u16).to_be_bytes());
    r.extend_from_slice(&[0, 0]);
    r.extend_from_slice(name.as_bytes());
    r
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

/// Runs `f` with the stream blocking and both time limits set to `limit`;
/// afterwards the stream is non-blocking again.
fn blocking<T>(
    stream: &UnixStream,
    limit: Duration,
    f: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(limit))?;
    stream.set_write_timeout(Some(limit))?;
    let r = f();
    stream.set_nonblocking(true)?;
    r
}

/// The server's side of the handshake, after it read `hello`, the first
/// [`HELLO_LEN`] bytes of the connection: sets up a segment of `layout` and replies.
/// If that is not possible, it replies with status 1 and returns the
/// error; the caller then closes the connection. Afterwards the stream is
/// non-blocking.
pub fn accept(
    stream: &UnixStream,
    hello: &[u8; HELLO_LEN],
    layout: Layout,
) -> io::Result<ServerEnd<Segment>> {
    blocking(stream, IO_LIMIT, || {
        let refuse = |e: io::Error| {
            let _ = os::send_reply(stream, &reply(1, None, ""), None);
            Err(e)
        };
        if hello != &HELLO {
            return refuse(invalid("unbekannte Version oder Flags des Handshakes"));
        }
        let (segment, share) = match Segment::create(layout) {
            Ok(s) => s,
            Err(e) => return refuse(e),
        };
        let end = ServerEnd::new(segment, layout);
        os::send_reply(stream, &reply(0, Some(layout), share.name()), Some(&share))?;
        Ok(end)
    })
}

/// The client's side of the handshake on a fresh connection: asks for
/// shared memory and opens the segment. A server that does not offer it
/// closes the connection: then the error is `Unsupported`. Afterwards the
/// stream is non-blocking.
pub fn connect(stream: &UnixStream) -> io::Result<ClientEnd<Segment>> {
    blocking(stream, HANDSHAKE_LIMIT, || {
        (&*stream).write_all(&HELLO)?;
        let mut head = [0u8; REPLY];
        let received = match os::recv_reply_head(stream, &mut head) {
            Ok(r) => r,
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::UnexpectedEof
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::ConnectionAborted
                ) =>
            {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    format!(
                        "der Server bietet keinen gemeinsamen Speicher an \
                         (keine Antwort auf MSHM: {e})"
                    ),
                ));
            }
            Err(e) => return Err(e),
        };
        if head[..4] != MAGIC || head[4..6] != [0, 1] || head[7] != 0 {
            return Err(invalid("der Server antwortete nicht mit MSHM 1"));
        }
        if head[6] != 0 {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "der Server kann keinen gemeinsamen Speicher anlegen",
            ));
        }
        let word = |i: usize| u32::from_be_bytes(head[i..i + 4].try_into().expect("4 bytes"));
        let (size, request, response) = (word(8) as usize, word(12) as usize, word(16) as usize);
        let name_len = u16::from_be_bytes([head[20], head[21]]) as usize;
        if name_len > MAX_NAME {
            return Err(invalid("der Name des Segments ist zu lang"));
        }
        let mut name = vec![0u8; name_len];
        (&*stream).read_exact(&mut name)?;
        let name = String::from_utf8(name).map_err(|_| invalid("der Name ist kein UTF-8"))?;
        let layout = Layout::new(request, response)
            .filter(|l| l.size() == size)
            .ok_or_else(|| invalid("der Server nannte unpassende Größen"))?;
        let segment = Segment::open(received, &name, size)?;
        let end = ClientEnd::open(segment)?;
        if end.layout() != layout {
            return Err(invalid("das Segment passt nicht zur Antwort des Servers"));
        }
        Ok(end)
    })
}

/// The bell over the socket of a connection: one byte `00`.
pub struct SocketBell<'a> {
    stream: &'a UnixStream,
}

impl<'a> SocketBell<'a> {
    /// The stream must be non-blocking, as after [`accept`] and
    /// [`connect`].
    pub fn new(stream: &'a UnixStream) -> SocketBell<'a> {
        SocketBell { stream }
    }
}

impl Bell for SocketBell<'_> {
    fn ring(&mut self) -> io::Result<()> {
        match (&*self.stream).write(&[0]) {
            Ok(_) => Ok(()),
            // Full: earlier rings are still unread and wake the peer.
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(()),
            Err(e) => Err(e),
        }
    }

    fn sleep(&mut self, limit: Duration) -> io::Result<Wake> {
        let mut byte = [0u8; 1];
        let r = blocking(self.stream, limit, || (&*self.stream).read(&mut byte));
        match r {
            Ok(0) => Ok(Wake::Ended),
            Ok(_) if byte[0] == 0 => Ok(Wake::Rung),
            Ok(_) => Err(invalid(format!(
                "statt eines Weckbytes kam {:#04x}",
                byte[0]
            ))),
            Err(e) => match e.kind() {
                io::ErrorKind::WouldBlock
                | io::ErrorKind::TimedOut
                | io::ErrorKind::Interrupted => Ok(Wake::TimedOut),
                io::ErrorKind::ConnectionReset
                | io::ErrorKind::ConnectionAborted
                | io::ErrorKind::BrokenPipe
                | io::ErrorKind::UnexpectedEof => Ok(Wake::Ended),
                _ => Err(e),
            },
        }
    }
}

/// Writes a frame announced for the socket, blocking with a time limit.
pub fn write_frame(stream: &UnixStream, frame: &[u8]) -> io::Result<()> {
    blocking(stream, IO_LIMIT, || (&*stream).write_all(frame))
}

/// Reads the first `buf.len()` bytes of a frame announced for the socket,
/// after the bell bytes in front of it; blocking with a time limit.
pub fn read_frame_start(stream: &UnixStream, buf: &mut [u8]) -> io::Result<()> {
    blocking(stream, IO_LIMIT, || {
        let mut first = [0u8; 1];
        loop {
            (&*stream).read_exact(&mut first)?;
            if first[0] != 0 {
                break;
            }
        }
        let Some((head, rest)) = buf.split_first_mut() else {
            return Err(invalid("ein Rahmen ist nie leer"));
        };
        *head = first[0];
        (&*stream).read_exact(rest)
    })
}

/// Reads the next `buf.len()` bytes of that frame; blocking with a time
/// limit.
pub fn read_frame_rest(stream: &UnixStream, buf: &mut [u8]) -> io::Result<()> {
    blocking(stream, IO_LIMIT, || (&*stream).read_exact(buf))
}

#[cfg(all(test, any(target_os = "linux", windows), not(miri)))]
mod tests;
