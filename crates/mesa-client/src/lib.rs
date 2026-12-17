//! The runtime of generated Mesa clients (`spec/protocol.md`).
//!
//! A generated client is a thin typed layer over [`Client`]: one method per
//! operation that encodes its arguments, calls [`Client::query_one`],
//! [`Client::query_seq`] or [`Client::txn`] with the method ID, and gets
//! typed results and errors back. The bytes travel over an [`Exchange`]:
//! a Unix socket ([`SocketExchange`]) or anything else that turns a request
//! frame into a response frame, such as a server in the same process.

use std::fmt;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mesa_proto::frame::{
    FLAG_TRUNCATED, RESPONSE_HEADER_LEN, RequestHeader, Response, ResponseHeader, Status,
};
use serde::Serialize;
use serde::de::DeserializeOwned;

pub use mesa_proto::frame::{ErrorCode, RequestId};

/// The largest response payload the client accepts: 16 MiB.
pub const MAX_RESPONSE: u32 = 16 << 20;

/// Turns a request frame into a response frame.
pub trait Exchange: Send + Sync {
    /// Sends one request frame and returns the response frame. After a
    /// refusal (`BadHeader`, `LimitExceeded`) the implementation must not
    /// use the connection again.
    fn exchange(&self, request: &[u8]) -> io::Result<Vec<u8>>;
}

#[cfg(unix)]
use std::os::unix::net::UnixStream;
#[cfg(windows)]
use uds_windows::UnixStream;

/// A connection over a Unix socket, opened on first use and opened again
/// after an error. One call at a time; the lock serialises them.
pub struct SocketExchange {
    path: PathBuf,
    conn: Mutex<Option<UnixStream>>,
}

impl SocketExchange {
    /// Does not connect yet: the first call does.
    pub fn new(path: impl AsRef<Path>) -> SocketExchange {
        SocketExchange {
            path: path.as_ref().to_path_buf(),
            conn: Mutex::new(None),
        }
    }

    fn round_trip(conn: &mut UnixStream, request: &[u8]) -> io::Result<(Vec<u8>, bool)> {
        conn.write_all(request)?;
        conn.flush()?;
        let mut head = [0u8; RESPONSE_HEADER_LEN];
        conn.read_exact(&mut head)?;
        let header = ResponseHeader::decode(&head)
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
        let mut frame = head.to_vec();
        frame.resize(RESPONSE_HEADER_LEN + header.len as usize, 0);
        conn.read_exact(&mut frame[RESPONSE_HEADER_LEN..])?;
        let finished = header.status == Status::Error
            && matches!(
                ErrorCode::from_code(header.code),
                Some(ErrorCode::BadHeader | ErrorCode::LimitExceeded)
            );
        Ok((frame, finished))
    }
}

impl Exchange for SocketExchange {
    fn exchange(&self, request: &[u8]) -> io::Result<Vec<u8>> {
        let mut guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let conn = match guard.as_mut() {
            Some(conn) => conn,
            None => guard.insert(UnixStream::connect(&self.path)?),
        };
        match Self::round_trip(conn, request) {
            Ok((frame, finished)) => {
                if finished {
                    *guard = None;
                }
                Ok(frame)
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

    /// One call: the response, or the protocol error it carries.
    fn call<A: Aborts, P: Serialize>(
        &self,
        method: u32,
        request_id: RequestId,
        args: &P,
    ) -> Result<Response, Error<A>> {
        let payload = mesa_proto::payload::encode(args);
        let len = u32::try_from(payload.len())
            .map_err(|_| Error::BadResponse("die Anfrage ist zu groß".into()))?;
        let mut frame = RequestHeader {
            method,
            request_id,
            len,
        }
        .encode()
        .to_vec();
        frame.extend_from_slice(&payload);
        let bytes = self.exchange.exchange(&frame)?;
        let response = parse(&bytes).map_err(Error::BadResponse)?;
        match response.status {
            Status::Ok => Ok(response),
            Status::Abort => Err(abort(response.code)),
            Status::Error => Err(Error::Protocol {
                code: ErrorCode::from_code(response.code).ok_or_else(|| {
                    Error::<A>::BadResponse(format!("unbekannter Fehlercode {}", response.code))
                })?,
                message: String::from_utf8_lossy(&response.payload).into_owned(),
            }),
        }
    }

    /// A query returning `Option<T>`.
    pub fn query_one<P: Serialize, T: DeserializeOwned>(
        &self,
        method: u32,
        args: &P,
    ) -> Result<Option<T>, Error<NoAbort>> {
        let r = self.call(method, RequestId::NONE, args)?;
        decode(&r.payload)
    }

    /// A query returning `Seq<T>`.
    pub fn query_seq<P: Serialize, T: DeserializeOwned>(
        &self,
        method: u32,
        args: &P,
    ) -> Result<Rows<T>, Error<NoAbort>> {
        let r = self.call(method, RequestId::NONE, args)?;
        Ok(Rows {
            rows: decode(&r.payload)?,
            truncated: r.flags & FLAG_TRUNCATED != 0,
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
        let r = self.call(method, request_id, args)?;
        decode(&r.payload)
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

fn parse(bytes: &[u8]) -> Result<Response, String> {
    let head: &[u8; RESPONSE_HEADER_LEN] = bytes
        .get(..RESPONSE_HEADER_LEN)
        .and_then(|h| h.try_into().ok())
        .ok_or("die Antwort ist kürzer als ihr Kopf")?;
    let header = ResponseHeader::decode(head).map_err(|e| e.to_string())?;
    let payload = &bytes[RESPONSE_HEADER_LEN..];
    if payload.len() != header.len as usize {
        return Err("die Länge der Antwort stimmt nicht".into());
    }
    Ok(Response {
        status: header.status,
        flags: header.flags,
        code: header.code,
        payload: payload.to_vec(),
    })
}

/// The codes of the built-in aborts, for generated `Aborts` impls.
pub mod codes {
    pub use mesa_proto::ids::{CONFLICT, REFERENCE_IN_USE, REFERENCE_MISSING};
}
