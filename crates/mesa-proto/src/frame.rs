//! Frame headers (`spec/protocol.md`, section 2). All numbers big-endian.
//!
//! Request, 40 bytes:
//!
//! | bytes  | field                                  |
//! | ------ | -------------------------------------- |
//! | 0–3    | magic `MESA`                           |
//! | 4–5    | protocol version, 1                    |
//! | 6–9    | method ID                              |
//! | 10–11  | flags, reserved, always 0              |
//! | 12–19  | session ID, reserved, always 0         |
//! | 20–35  | request ID; 0 for a query              |
//! | 36–39  | payload length                         |
//!
//! Response, 18 bytes: magic, version, status (1 byte), a reserved byte
//! (0), flags (2 bytes, bit 0 `truncated`), code (4 bytes), payload
//! length (4 bytes).
//!
//! The session ID has no field in [`RequestHeader`]: the encoder always
//! writes 0 and the decoder rejects anything else. It is reserved for
//! sessions and roles after the MVP (concept, sections 8 and 10).

use std::fmt;

/// The first four bytes of every frame.
pub const MAGIC: [u8; 4] = *b"MESA";
/// The protocol version this crate speaks.
pub const VERSION: u16 = 1;
/// Length of a request header.
pub const REQUEST_HEADER_LEN: usize = 40;
/// Length of a response header.
pub const RESPONSE_HEADER_LEN: usize = 18;

/// Response flag: a `Seq` result was cut at its `limit`.
pub const FLAG_TRUNCATED: u16 = 0x0001;

/// The 16-byte request ID (Vorgangs-ID) of a transaction. The client
/// creates it; the server treats it as opaque bytes. All zeros means "no
/// request ID" and is what a query carries.
#[derive(Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequestId(pub [u8; 16]);

impl RequestId {
    /// The request ID of a query.
    pub const NONE: RequestId = RequestId([0; 16]);

    /// A new request ID: a UUID version 7 (RFC 9562), 48 bits of Unix
    /// milliseconds and 74 random bits. Never all zeros.
    ///
    /// # Panics
    ///
    /// If the system has no random source.
    #[allow(clippy::new_without_default)]
    pub fn new() -> RequestId {
        let millis = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let mut b = [0u8; 16];
        getrandom::fill(&mut b[6..]).expect("a random source for request IDs");
        b[..6].copy_from_slice(&millis.to_be_bytes()[2..]);
        b[6] = 0x70 | (b[6] & 0x0f);
        b[8] = 0x80 | (b[8] & 0x3f);
        RequestId(b)
    }

    pub fn is_none(&self) -> bool {
        self.0 == [0; 16]
    }

    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }
}

impl fmt::Debug for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "RequestId({self})")
    }
}

/// Lower-case hex in UUID layout: `8-4-4-4-12`.
impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (i, b) in self.0.iter().enumerate() {
            if matches!(i, 4 | 6 | 8 | 10) {
                f.write_str("-")?;
            }
            write!(f, "{b:02x}")?;
        }
        Ok(())
    }
}

/// Reads the text form of [`fmt::Display`]: 32 hex digits in UUID layout
/// `8-4-4-4-12`, upper or lower case. All zeros is refused: it is the
/// request ID of a query, never one of a transaction.
impl std::str::FromStr for RequestId {
    type Err = String;

    fn from_str(s: &str) -> Result<RequestId, String> {
        let bad =
            || format!("`{s}` ist keine Vorgangs-ID wie 0190c2a4-7b1e-7c3d-8e5f-0123456789ab");
        let b = s.as_bytes();
        if b.len() != 36 {
            return Err(bad());
        }
        let mut out = [0u8; 16];
        let mut digits = Vec::with_capacity(32);
        for (i, &c) in b.iter().enumerate() {
            if matches!(i, 8 | 13 | 18 | 23) {
                if c != b'-' {
                    return Err(bad());
                }
                continue;
            }
            digits.push(char::from(c).to_digit(16).ok_or_else(bad)? as u8);
        }
        for (i, pair) in digits.chunks(2).enumerate() {
            out[i] = pair[0] << 4 | pair[1];
        }
        let id = RequestId(out);
        if id.is_none() {
            return Err(
                "die Vorgangs-ID 00000000-0000-0000-0000-000000000000 ist Abfragen vorbehalten"
                    .into(),
            );
        }
        Ok(id)
    }
}

/// A request header. Flags and session ID are reserved and have no field:
/// they are always written as 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestHeader {
    pub method: u32,
    pub request_id: RequestId,
    pub len: u32,
}

/// Why a request header was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderError {
    /// Not `MESA`: the peer does not speak this protocol. The server
    /// closes the connection without an answer.
    Magic([u8; 4]),
    Version(u16),
    /// Reserved flags are not 0.
    Flags(u16),
    /// The reserved session ID is not 0.
    Session(u64),
}

impl fmt::Display for HeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HeaderError::Magic(m) => write!(f, "kein Mesa-Rahmen (Magic {m:02x?})"),
            HeaderError::Version(v) => write!(
                f,
                "Protokollversion {v} wird nicht unterstützt, erwartet {VERSION}"
            ),
            HeaderError::Flags(x) => {
                write!(f, "reservierte Flags müssen 0 sein, erhalten {x:#06x}")
            }
            HeaderError::Session(s) => write!(
                f,
                "die Sitzungs-ID ist reserviert und muss 0 sein, erhalten {s}"
            ),
        }
    }
}

impl std::error::Error for HeaderError {}

impl RequestHeader {
    pub fn encode(&self) -> [u8; REQUEST_HEADER_LEN] {
        let mut b = [0u8; REQUEST_HEADER_LEN];
        b[0..4].copy_from_slice(&MAGIC);
        b[4..6].copy_from_slice(&VERSION.to_be_bytes());
        b[6..10].copy_from_slice(&self.method.to_be_bytes());
        // 10..12 flags and 12..20 session ID stay 0: reserved.
        b[20..36].copy_from_slice(&self.request_id.0);
        b[36..40].copy_from_slice(&self.len.to_be_bytes());
        b
    }

    /// Reads a header. Checked in this order: magic, version, flags,
    /// session ID. Whether the request ID fits the method is up to the
    /// receiver, which knows the method.
    pub fn decode(b: &[u8; REQUEST_HEADER_LEN]) -> Result<RequestHeader, HeaderError> {
        let magic: [u8; 4] = b[0..4].try_into().expect("4 bytes");
        if magic != MAGIC {
            return Err(HeaderError::Magic(magic));
        }
        let version = u16::from_be_bytes([b[4], b[5]]);
        if version != VERSION {
            return Err(HeaderError::Version(version));
        }
        let flags = u16::from_be_bytes([b[10], b[11]]);
        if flags != 0 {
            return Err(HeaderError::Flags(flags));
        }
        let session = u64::from_be_bytes(b[12..20].try_into().expect("8 bytes"));
        if session != 0 {
            return Err(HeaderError::Session(session));
        }
        Ok(RequestHeader {
            method: u32::from_be_bytes(b[6..10].try_into().expect("4 bytes")),
            request_id: RequestId(b[20..36].try_into().expect("16 bytes")),
            len: u32::from_be_bytes(b[36..40].try_into().expect("4 bytes")),
        })
    }
}

/// The status of a response.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    /// The operation ran; the payload is its result.
    Ok = 0,
    /// The transaction aborted; the code names the abort, no payload.
    Abort = 1,
    /// The call failed below the language; the code is an [`ErrorCode`],
    /// the payload a German message.
    Error = 2,
}

impl Status {
    pub fn from_byte(b: u8) -> Option<Status> {
        match b {
            0 => Some(Status::Ok),
            1 => Some(Status::Abort),
            2 => Some(Status::Error),
            _ => None,
        }
    }
}

/// The codes of `Error` responses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ErrorCode {
    /// No method with this ID.
    UnknownMethod = 1,
    /// The parameters do not decode or violate their types (length,
    /// variant); nothing ran.
    BadPayload = 2,
    /// The payload is longer than the server accepts; the server closes the
    /// connection after this answer.
    LimitExceeded = 3,
    /// The request ID was used before with another method or other
    /// parameters.
    RequestIdReused = 4,
    /// The server failed (storage, corrupt data); nothing was written.
    Internal = 5,
    /// The header is not acceptable: version, reserved flags or session ID
    /// not 0, a transaction without or a query with a request ID.
    BadHeader = 6,
}

impl ErrorCode {
    pub const ALL: [ErrorCode; 6] = [
        ErrorCode::UnknownMethod,
        ErrorCode::BadPayload,
        ErrorCode::LimitExceeded,
        ErrorCode::RequestIdReused,
        ErrorCode::Internal,
        ErrorCode::BadHeader,
    ];

    pub fn from_code(code: u32) -> Option<ErrorCode> {
        ErrorCode::ALL.into_iter().find(|e| *e as u32 == code)
    }

    pub fn name(self) -> &'static str {
        match self {
            ErrorCode::UnknownMethod => "UnknownMethod",
            ErrorCode::BadPayload => "BadPayload",
            ErrorCode::LimitExceeded => "LimitExceeded",
            ErrorCode::RequestIdReused => "RequestIdReused",
            ErrorCode::Internal => "Internal",
            ErrorCode::BadHeader => "BadHeader",
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A response header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResponseHeader {
    pub status: Status,
    pub flags: u16,
    pub code: u32,
    pub len: u32,
}

/// Why a response header was rejected by the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseHeaderError {
    Magic([u8; 4]),
    Version(u16),
    Status(u8),
    Reserved(u8),
}

impl fmt::Display for ResponseHeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ResponseHeaderError::Magic(m) => write!(f, "keine Mesa-Antwort (Magic {m:02x?})"),
            ResponseHeaderError::Version(v) => {
                write!(f, "Antwort in Protokollversion {v}, erwartet {VERSION}")
            }
            ResponseHeaderError::Status(s) => write!(f, "unbekannter Status {s}"),
            ResponseHeaderError::Reserved(r) => {
                write!(f, "reserviertes Byte der Antwort ist {r}, nicht 0")
            }
        }
    }
}

impl std::error::Error for ResponseHeaderError {}

impl ResponseHeader {
    pub fn encode(&self) -> [u8; RESPONSE_HEADER_LEN] {
        let mut b = [0u8; RESPONSE_HEADER_LEN];
        b[0..4].copy_from_slice(&MAGIC);
        b[4..6].copy_from_slice(&VERSION.to_be_bytes());
        b[6] = self.status as u8;
        // b[7] reserved, 0.
        b[8..10].copy_from_slice(&self.flags.to_be_bytes());
        b[10..14].copy_from_slice(&self.code.to_be_bytes());
        b[14..18].copy_from_slice(&self.len.to_be_bytes());
        b
    }

    pub fn decode(b: &[u8; RESPONSE_HEADER_LEN]) -> Result<ResponseHeader, ResponseHeaderError> {
        let magic: [u8; 4] = b[0..4].try_into().expect("4 bytes");
        if magic != MAGIC {
            return Err(ResponseHeaderError::Magic(magic));
        }
        let version = u16::from_be_bytes([b[4], b[5]]);
        if version != VERSION {
            return Err(ResponseHeaderError::Version(version));
        }
        let status = Status::from_byte(b[6]).ok_or(ResponseHeaderError::Status(b[6]))?;
        if b[7] != 0 {
            return Err(ResponseHeaderError::Reserved(b[7]));
        }
        Ok(ResponseHeader {
            status,
            flags: u16::from_be_bytes([b[8], b[9]]),
            code: u32::from_be_bytes(b[10..14].try_into().expect("4 bytes")),
            len: u32::from_be_bytes(b[14..18].try_into().expect("4 bytes")),
        })
    }
}

/// A whole response: header fields and payload. This is also what
/// `_requests` stores for a request ID (`spec/storage.md`, section 6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: Status,
    pub flags: u16,
    pub code: u32,
    pub payload: Vec<u8>,
}

impl Response {
    pub fn ok(payload: Vec<u8>, flags: u16) -> Response {
        Response {
            status: Status::Ok,
            flags,
            code: 0,
            payload,
        }
    }

    pub fn abort(code: u32) -> Response {
        Response {
            status: Status::Abort,
            flags: 0,
            code,
            payload: Vec::new(),
        }
    }

    /// An error with a German message as payload.
    pub fn error(code: ErrorCode, message: impl Into<String>) -> Response {
        Response {
            status: Status::Error,
            flags: 0,
            code: code as u32,
            payload: message.into().into_bytes(),
        }
    }

    pub fn header(&self) -> ResponseHeader {
        ResponseHeader {
            status: self.status,
            flags: self.flags,
            code: self.code,
            len: u32::try_from(self.payload.len()).expect("responses stay below 4 GiB"),
        }
    }

    /// Header and payload as one frame.
    pub fn to_frame(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(RESPONSE_HEADER_LEN + self.payload.len());
        self.write_frame(&mut out);
        out
    }

    /// Appends header and payload as one frame to `out`.
    pub fn write_frame(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.header().encode());
        out.extend_from_slice(&self.payload);
    }

    /// Status, reserved byte, flags, code and payload: the stored form of a
    /// response in `_requests`, without magic, version and length.
    pub fn to_stored(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.payload.len());
        out.push(self.status as u8);
        out.push(0);
        out.extend_from_slice(&self.flags.to_be_bytes());
        out.extend_from_slice(&self.code.to_be_bytes());
        out.extend_from_slice(&self.payload);
        out
    }

    /// Reads the stored form written by [`Response::to_stored`].
    pub fn from_stored(b: &[u8]) -> Option<Response> {
        if b.len() < 8 || b[1] != 0 {
            return None;
        }
        Some(Response {
            status: Status::from_byte(b[0])?,
            flags: u16::from_be_bytes([b[2], b[3]]),
            code: u32::from_be_bytes(b[4..8].try_into().ok()?),
            payload: b[8..].to_vec(),
        })
    }
}

/// A response frame written in place: [`ResponseFrame::begin`] reserves
/// the header in a buffer, the caller appends the payload, and
/// [`ResponseFrame::finish`] fills in the header with the length of what
/// was appended. The bytes are the same as [`Response::to_frame`].
#[derive(Clone, Copy, Debug)]
pub struct ResponseFrame {
    start: usize,
}

impl ResponseFrame {
    /// Reserves the header at the end of `out`.
    pub fn begin(out: &mut Vec<u8>) -> ResponseFrame {
        let start = out.len();
        out.resize(start + RESPONSE_HEADER_LEN, 0);
        ResponseFrame { start }
    }

    /// Writes the header; the payload is everything after it in `out`.
    pub fn finish(self, out: &mut [u8], status: Status, flags: u16, code: u32) {
        let body = self.start + RESPONSE_HEADER_LEN;
        let header = ResponseHeader {
            status,
            flags,
            code,
            len: u32::try_from(out.len() - body).expect("responses stay below 4 GiB"),
        };
        out[self.start..body].copy_from_slice(&header.encode());
    }
}

/// A request frame written in place, as [`ResponseFrame`] for responses.
#[derive(Clone, Copy, Debug)]
pub struct RequestFrame {
    start: usize,
}

impl RequestFrame {
    /// Reserves the header at the end of `out`.
    pub fn begin(out: &mut Vec<u8>) -> RequestFrame {
        let start = out.len();
        out.resize(start + REQUEST_HEADER_LEN, 0);
        RequestFrame { start }
    }

    /// Writes the header; the payload is everything after it in `out`.
    /// `None` if the payload does not fit the 4-byte length.
    pub fn finish(self, out: &mut [u8], method: u32, request_id: RequestId) -> Option<()> {
        let body = self.start + REQUEST_HEADER_LEN;
        let header = RequestHeader {
            method,
            request_id,
            len: u32::try_from(out.len() - body).ok()?,
        };
        out[self.start..body].copy_from_slice(&header.encode());
        Some(())
    }
}

#[cfg(test)]
mod tests;
