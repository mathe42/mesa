//! The runtime of generated Mesa clients (`spec/protocol.md`).
//!
//! A generated client is a thin typed layer over [`Client`]: one method per
//! operation that encodes its arguments, calls [`Client::query_one`],
//! [`Client::query_seq`] or [`Client::txn`] with the method ID, and gets
//! typed results and errors back. The bytes travel over an [`Exchange`]:
//! a Unix socket ([`SocketExchange`]), shared memory next to it
//! ([`ShmExchange`]) or anything else that turns a request frame into a
//! response frame, such as a server in the same process.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use mesa_proto::frame::{
    FLAG_TRUNCATED, RESPONSE_HEADER_LEN, RequestFrame, ResponseHeader, Status,
};
use mesa_proto::stream::Waiting;
use serde::Serialize;
use serde::de::DeserializeOwned;

pub use mesa_proto::frame::{ErrorCode, RequestId};
/// The default spin before the client blocks on the socket (ADR 0017).
pub use mesa_proto::stream::DEFAULT_SPIN;
/// The data format of postcard without serde, for generated clients
/// (ADR 0018).
pub use mesa_proto::wire;
use mesa_proto::wire::Wire;

/// The largest response payload the client accepts: 16 MiB.
pub const MAX_RESPONSE: u32 = 16 << 20;

/// Turns a request frame into a response frame, in buffers of its own
/// (ADR 0021): `request` writes the frame into a cleared buffer of the
/// exchange (an error there sends nothing), `response` reads the response
/// frame where it was received, borrowed, and its result is returned.
pub trait Exchange: Send + Sync {
    /// Sends one request frame and hands over the response frame. After a
    /// refusal (`BadHeader`, `LimitExceeded`) the implementation must not
    /// use the connection again.
    fn exchange<R>(
        &self,
        request: impl FnOnce(&mut Vec<u8>) -> io::Result<()>,
        response: impl FnOnce(&[u8]) -> R,
    ) -> io::Result<R>;
}

#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(windows)]
use uds_windows::UnixStream;

/// A connection over a Unix socket, opened on first use and opened again
/// after an error. One call at a time; the lock serialises them.
///
/// Before a read or write blocks, the client spins for a short budget
/// ([`DEFAULT_SPIN`] unless set with [`SocketExchange::with_spin`]; zero
/// never spins). The response is read into a buffer kept with the
/// connection, usually with one system call (ADR 0017).
pub struct SocketExchange {
    path: PathBuf,
    waiting: Waiting,
    conn: Mutex<Option<Conn>>,
}

/// An open connection, its read buffer and the buffer of its requests.
struct Conn {
    stream: UnixStream,
    buf: Vec<u8>,
    request: Vec<u8>,
}

/// The size of the read buffer a connection keeps.
const BUFFER: usize = 8 << 10;

fn switch(s: &UnixStream, nonblocking: bool) -> io::Result<()> {
    s.set_nonblocking(nonblocking)
}

impl SocketExchange {
    /// Does not connect yet: the first call does. Spins for
    /// [`DEFAULT_SPIN`] before blocking.
    pub fn new(path: impl AsRef<Path>) -> SocketExchange {
        SocketExchange::with_spin(path, DEFAULT_SPIN)
    }

    /// Like [`SocketExchange::new`], with another spin budget; zero never
    /// spins.
    pub fn with_spin(path: impl AsRef<Path>, spin: Duration) -> SocketExchange {
        SocketExchange {
            path: path.as_ref().to_path_buf(),
            waiting: Waiting::new(spin),
            conn: Mutex::new(None),
        }
    }

    fn connect(&self) -> io::Result<Conn> {
        let stream = UnixStream::connect(&self.path)?;
        self.waiting.prepare(&stream, switch)?;
        Ok(Conn {
            stream,
            buf: vec![0; BUFFER],
            request: Vec::with_capacity(256),
        })
    }

    /// Reads until `need` bytes of the response are in the buffer.
    fn fill(&self, conn: &mut Conn, filled: &mut usize, need: usize) -> io::Result<()> {
        if conn.buf.len() < need {
            conn.buf.resize(need, 0);
        }
        while *filled < need {
            let n = self
                .waiting
                .read(&mut conn.stream, &mut conn.buf[*filled..], switch)?;
            if n == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            *filled += n;
        }
        Ok(())
    }

    /// Sends the request in `conn.request` and reads the response into
    /// `conn.buf`; its length and whether the server ends the connection.
    fn round_trip(&self, conn: &mut Conn) -> io::Result<(usize, bool)> {
        self.waiting
            .write_all(&mut conn.stream, &conn.request, switch)?;
        let mut filled = 0;
        self.fill(conn, &mut filled, RESPONSE_HEADER_LEN)?;
        let head: &[u8; RESPONSE_HEADER_LEN] = conn.buf[..RESPONSE_HEADER_LEN]
            .try_into()
            .expect("a whole header");
        let header = ResponseHeader::decode(head)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
        if header.len > MAX_RESPONSE {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "die Antwort hat {} Bytes, der Client nimmt höchstens {MAX_RESPONSE}",
                    header.len
                ),
            ));
        }
        let total = RESPONSE_HEADER_LEN + header.len as usize;
        self.fill(conn, &mut filled, total)?;
        if filled > total {
            // One call at a time: nothing may follow the response.
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "der Server schickte mehr als eine Antwort",
            ));
        }
        let finished = header.status == Status::Error
            && matches!(
                ErrorCode::from_code(header.code),
                Some(ErrorCode::BadHeader | ErrorCode::LimitExceeded)
            );
        Ok((total, finished))
    }
}

impl Exchange for SocketExchange {
    fn exchange<R>(
        &self,
        request: impl FnOnce(&mut Vec<u8>) -> io::Result<()>,
        response: impl FnOnce(&[u8]) -> R,
    ) -> io::Result<R> {
        let mut guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let conn = match guard.as_mut() {
            Some(conn) => conn,
            None => guard.insert(self.connect()?),
        };
        conn.request.clear();
        request(&mut conn.request)?;
        match self.round_trip(conn) {
            Ok((total, finished)) => {
                let result = response(&conn.buf[..total]);
                if finished {
                    *guard = None;
                } else if conn.buf.len() > BUFFER {
                    conn.buf = vec![0; BUFFER];
                }
                Ok(result)
            }
            Err(e) => {
                *guard = None;
                Err(e)
            }
        }
    }
}

/// A connection over shared memory (`spec/protocol.md`, section 7;
/// ADR 0022): the Unix socket at `path` sets it up, and the frames go
/// through a segment of the server's. Chosen explicitly: a server that does
/// not offer shared memory is an error, never a silent fall-back to the
/// plain socket (ADR 0011). Linux and Windows only.
///
/// Opened on first use and opened again after an error. One call at a
/// time; the lock serialises them. Before it sleeps, the client spins for
/// a budget ([`DEFAULT_SPIN`] unless set with [`ShmExchange::with_spin`]);
/// zero sleeps at once and is woken over the socket.
pub struct ShmExchange {
    path: PathBuf,
    spin: Duration,
    conn: Mutex<Option<ShmConn>>,
}

/// An open connection with its segment and buffers.
struct ShmConn {
    stream: UnixStream,
    end: mesa_shm::ClientEnd<mesa_shm::Segment>,
    buf: Vec<u8>,
    request: Vec<u8>,
}

impl Drop for ShmConn {
    fn drop(&mut self) {
        use mesa_shm::Bell;
        if self.end.close() {
            let _ = mesa_shm::SocketBell::new(&self.stream).ring();
        }
    }
}

impl ShmExchange {
    /// Does not connect yet: the first call does. Spins for
    /// [`DEFAULT_SPIN`] before sleeping.
    pub fn new(path: impl AsRef<Path>) -> ShmExchange {
        ShmExchange::with_spin(path, DEFAULT_SPIN)
    }

    /// Like [`ShmExchange::new`], with another spin budget; zero never
    /// spins.
    pub fn with_spin(path: impl AsRef<Path>, spin: Duration) -> ShmExchange {
        ShmExchange {
            path: path.as_ref().to_path_buf(),
            spin,
            conn: Mutex::new(None),
        }
    }

    fn connect(&self) -> io::Result<ShmConn> {
        let stream = UnixStream::connect(&self.path)?;
        let end = mesa_shm::connect(&stream)?;
        Ok(ShmConn {
            stream,
            end,
            buf: Vec::with_capacity(BUFFER),
            request: Vec::with_capacity(256),
        })
    }

    /// Sends the request in `conn.request` and copies the response into
    /// `conn.buf`; its length and whether the server ends the connection.
    fn round_trip(&self, conn: &mut ShmConn) -> io::Result<(usize, bool)> {
        use mesa_shm::{Bell, Incoming, SocketBell};
        let mut bell = SocketBell::new(&conn.stream);
        let sent = conn.end.send(&conn.request);
        if sent.ring {
            bell.ring()?;
        }
        if sent.on_socket {
            mesa_shm::write_frame(&conn.stream, &conn.request)?;
        }
        let incoming = conn.end.wait(self.spin, &mut bell)?.ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "der Server beendete die Verbindung",
            )
        })?;
        let header = match incoming {
            Incoming::Slot(len) => {
                conn.end.read_response(len, &mut conn.buf);
                let head = conn
                    .buf
                    .first_chunk::<RESPONSE_HEADER_LEN>()
                    .ok_or_else(|| bad("die Antwort ist kürzer als ihr Kopf"))?;
                let header = decode_header(head)?;
                if RESPONSE_HEADER_LEN + header.len as usize != conn.buf.len() {
                    return Err(bad("die Länge der Antwort passt nicht zu ihrem Kopf"));
                }
                header
            }
            Incoming::OnSocket => {
                conn.buf.clear();
                conn.buf.resize(RESPONSE_HEADER_LEN, 0);
                mesa_shm::read_frame_start(&conn.stream, &mut conn.buf)?;
                let head = conn
                    .buf
                    .first_chunk::<RESPONSE_HEADER_LEN>()
                    .expect("a whole header");
                let header = decode_header(head)?;
                conn.buf
                    .resize(RESPONSE_HEADER_LEN + header.len as usize, 0);
                mesa_shm::read_frame_rest(&conn.stream, &mut conn.buf[RESPONSE_HEADER_LEN..])?;
                header
            }
        };
        let finished = header.status == Status::Error
            && matches!(
                ErrorCode::from_code(header.code),
                Some(ErrorCode::BadHeader | ErrorCode::LimitExceeded)
            );
        Ok((conn.buf.len(), finished))
    }
}

fn bad(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.to_string())
}

/// Decodes a response header and checks its length against the client's
/// limit.
fn decode_header(head: &[u8; RESPONSE_HEADER_LEN]) -> io::Result<ResponseHeader> {
    let header = ResponseHeader::decode(head)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e.to_string()))?;
    if header.len > MAX_RESPONSE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!(
                "die Antwort hat {} Bytes, der Client nimmt höchstens {MAX_RESPONSE}",
                header.len
            ),
        ));
    }
    Ok(header)
}

impl Exchange for ShmExchange {
    fn exchange<R>(
        &self,
        request: impl FnOnce(&mut Vec<u8>) -> io::Result<()>,
        response: impl FnOnce(&[u8]) -> R,
    ) -> io::Result<R> {
        let mut guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let conn = match guard.as_mut() {
            Some(conn) => conn,
            None => guard.insert(self.connect()?),
        };
        conn.request.clear();
        request(&mut conn.request)?;
        match self.round_trip(conn) {
            Ok((total, finished)) => {
                let result = response(&conn.buf[..total]);
                if finished {
                    *guard = None;
                } else if conn.buf.capacity() > 4 * BUFFER {
                    conn.buf = Vec::with_capacity(BUFFER);
                }
                Ok(result)
            }
            Err(e) => {
                *guard = None;
                Err(e)
            }
        }
    }
}

/// The aborts of one transaction, as a generated enum.
pub trait Aborts: Sized + fmt::Debug {
    /// The abort with this code, if the transaction declares it.
    fn from_code(code: u32) -> Option<Self>;
}

/// The aborts of a query: there are none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoAbort {}

impl Aborts for NoAbort {
    fn from_code(_: u32) -> Option<NoAbort> {
        None
    }
}

impl fmt::Display for NoAbort {
    fn fmt(&self, _: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {}
    }
}

/// The error of a call.
#[derive(Debug)]
pub enum Error<A> {
    /// The transaction aborted with one of its declared aborts (including
    /// the built-in `Conflict`, `ReferenceMissing`, `ReferenceInUse`).
    Abort(A),
    /// The server answered an abort code this client does not know: the
    /// server is newer than the client.
    UnknownAbort(u32),
    /// The server refused the call (`spec/protocol.md`, section 3.3).
    Protocol { code: ErrorCode, message: String },
    /// The connection failed. Whether a transaction ran is unknown: call
    /// it again with the same request ID.
    Io(io::Error),
    /// The response does not fit the call.
    BadResponse(String),
}

impl<A: fmt::Display> fmt::Display for Error<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Abort(a) => write!(f, "Abbruch: {a}"),
            Error::UnknownAbort(code) => write!(f, "unbekannter Abbruch {code:#010x}"),
            Error::Protocol { code, message } => write!(f, "{code}: {message}"),
            Error::Io(e) => write!(f, "Verbindung: {e}"),
            Error::BadResponse(m) => write!(f, "ungültige Antwort: {m}"),
        }
    }
}

impl<A: fmt::Debug + fmt::Display> std::error::Error for Error<A> {}

impl<A> From<io::Error> for Error<A> {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

/// The rows of a `Seq` query and whether the limit cut off more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows<T> {
    pub rows: Vec<T>,
    pub truncated: bool,
}

impl<T> Rows<T> {
    /// Whether more rows matched than the query returns.
    pub fn truncated(&self) -> bool {
        self.truncated
    }
}

impl<T> std::ops::Deref for Rows<T> {
    type Target = [T];

    fn deref(&self) -> &[T] {
        &self.rows
    }
}

/// The untyped core of a generated client.
pub struct Client<E: Exchange> {
    exchange: E,
}

impl Client<SocketExchange> {
    /// A client for the server listening on `path`.
    pub fn connect(path: impl AsRef<Path>) -> Self {
        Client::new(SocketExchange::new(path))
    }
}

impl<E: Exchange> Client<E> {
    pub fn new(exchange: E) -> Self {
        Client { exchange }
    }

    /// One call: `decode` gets the `Ok` response; aborts and protocol
    /// errors become errors. The request is built in one buffer, and the
    /// response is decoded where it was read, without copying the payload.
    fn call<A: Aborts, P: Serialize, T>(
        &self,
        method: u32,
        request_id: RequestId,
        args: &P,
        decode: impl FnOnce(ResponseRef<'_>) -> Result<T, Error<A>>,
    ) -> Result<T, Error<A>> {
        // The request goes into the exchange's buffer, the response is
        // decoded where it was received (ADR 0021).
        let too_large = std::cell::Cell::new(false);
        let result = self.exchange.exchange(
            |frame| {
                let header = RequestFrame::begin(frame);
                mesa_proto::payload::encode_into(args, frame);
                header.finish(frame, method, request_id).ok_or_else(|| {
                    too_large.set(true);
                    io::Error::new(io::ErrorKind::InvalidInput, "die Anfrage ist zu groß")
                })
            },
            |bytes| {
                let response = parse(bytes).map_err(Error::BadResponse)?;
                match response.status {
                    Status::Ok => decode(response),
                    Status::Abort => Err(abort(response.code)),
                    Status::Error => Err(Error::Protocol {
                        code: ErrorCode::from_code(response.code).ok_or_else(|| {
                            Error::<A>::BadResponse(format!(
                                "unbekannter Fehlercode {}",
                                response.code
                            ))
                        })?,
                        message: String::from_utf8_lossy(response.payload).into_owned(),
                    }),
                }
            },
        );
        match result {
            Ok(r) => r,
            Err(_) if too_large.get() => Err(Error::BadResponse("die Anfrage ist zu groß".into())),
            Err(e) => Err(Error::Io(e)),
        }
    }

    /// A query returning `Option<T>`.
    pub fn query_one<P: Serialize, T: DeserializeOwned>(
        &self,
        method: u32,
        args: &P,
    ) -> Result<Option<T>, Error<NoAbort>> {
        self.call(method, RequestId::NONE, args, |r| decode(r.payload))
    }

    /// A query returning `Seq<T>`.
    pub fn query_seq<P: Serialize, T: DeserializeOwned>(
        &self,
        method: u32,
        args: &P,
    ) -> Result<Rows<T>, Error<NoAbort>> {
        self.call(method, RequestId::NONE, args, |r| {
            Ok(Rows {
                rows: decode(r.payload)?,
                truncated: r.flags & FLAG_TRUNCATED != 0,
            })
        })
    }

    /// A query returning `Option<T>`, decoded straight into `T` without
    /// serde (ADR 0018). Whatever that refuses, serde decodes and reports,
    /// so errors read as with [`Client::query_one`].
    pub fn query_one_wire<P: Serialize, T: Wire + DeserializeOwned>(
        &self,
        method: u32,
        args: &P,
    ) -> Result<Option<T>, Error<NoAbort>> {
        self.call(method, RequestId::NONE, args, |r| {
            match wire::exact(r.payload, wire::read_option::<T>) {
                Some(v) => Ok(v),
                None => decode(r.payload),
            }
        })
    }

    /// A query returning `Seq<T>`, decoded as [`Client::query_one_wire`].
    pub fn query_seq_wire<P: Serialize, T: Wire + DeserializeOwned>(
        &self,
        method: u32,
        args: &P,
    ) -> Result<Rows<T>, Error<NoAbort>> {
        self.call(method, RequestId::NONE, args, |r| {
            let rows = match wire::exact(r.payload, wire::read_seq::<T>) {
                Some(rows) => rows,
                None => decode(r.payload)?,
            };
            Ok(Rows {
                rows,
                truncated: r.flags & FLAG_TRUNCATED != 0,
            })
        })
    }

    /// A transaction under `request_id`. Calling it again with the same ID
    /// and arguments returns the same result and has no second effect.
    pub fn txn<P: Serialize, T: DeserializeOwned, A: Aborts>(
        &self,
        method: u32,
        request_id: RequestId,
        args: &P,
    ) -> Result<T, Error<A>> {
        self.call(method, request_id, args, |r| decode(r.payload))
    }
}

fn abort<A: Aborts>(code: u32) -> Error<A> {
    match A::from_code(code) {
        Some(a) => Error::Abort(a),
        None => Error::UnknownAbort(code),
    }
}

fn decode<T: DeserializeOwned, A>(payload: &[u8]) -> Result<T, Error<A>> {
    mesa_proto::payload::decode(payload).map_err(Error::BadResponse)
}

/// A response frame, read in place.
struct ResponseRef<'a> {
    status: Status,
    flags: u16,
    code: u32,
    payload: &'a [u8],
}

fn parse(bytes: &[u8]) -> Result<ResponseRef<'_>, String> {
    let head: &[u8; RESPONSE_HEADER_LEN] = bytes
        .get(..RESPONSE_HEADER_LEN)
        .and_then(|h| h.try_into().ok())
        .ok_or("die Antwort ist kürzer als ihr Kopf")?;
    let header = ResponseHeader::decode(head).map_err(|e| e.to_string())?;
    let payload = &bytes[RESPONSE_HEADER_LEN..];
    if payload.len() != header.len as usize {
        return Err("die Länge der Antwort stimmt nicht".into());
    }
    Ok(ResponseRef {
        status: header.status,
        flags: header.flags,
        code: header.code,
        payload,
    })
}

/// The codes of the built-in aborts, for generated `Aborts` impls.
pub mod codes {
    pub use mesa_proto::ids::{CONFLICT, REFERENCE_IN_USE, REFERENCE_MISSING};
}
