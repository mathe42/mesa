//! A small HTTP/1.1 server for one purpose: one request per connection,
//! bodies only with `Content-Length`, every response with
//! `Connection: close`. Request line and headers are parsed by
//! `httparse` (ADR 0015).

use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

/// The largest request head (request line and headers).
const MAX_HEAD: usize = 16 << 10;
/// The largest request body: a title has at most 200 bytes.
const MAX_BODY: usize = 64 << 10;
/// How long a connection may take to send its request. Browsers open
/// connections in advance and may leave them idle.
const READ_TIMEOUT: Duration = Duration::from_secs(5);

/// A request as the routes need it.
pub struct Request {
    pub method: String,
    /// The path without the query.
    pub path: String,
    pub query: Option<String>,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    /// A header by name, ignoring case.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    /// A parameter of the query, without percent decoding: the values of
    /// this API are plain words.
    pub fn param(&self, name: &str) -> Option<&str> {
        self.query
            .as_deref()?
            .split('&')
            .find_map(|kv| kv.strip_prefix(name)?.strip_prefix('='))
    }
}

/// A response.
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

impl Response {
    pub fn json(status: u16, value: &serde_json::Value) -> Response {
        Response {
            status,
            content_type: "application/json",
            body: value.to_string().into_bytes(),
        }
    }

    pub fn empty(status: u16) -> Response {
        Response {
            status,
            content_type: "application/json",
            body: Vec::new(),
        }
    }
}

/// Why a request could not be read.
pub enum ReadError {
    /// The connection ended or timed out: nobody to answer.
    Gone,
    /// The request is not acceptable: answer with 400 and this message.
    Bad(String),
}

impl From<io::Error> for ReadError {
    fn from(_: io::Error) -> Self {
        ReadError::Gone
    }
}

/// Reads one request.
pub fn read_request(conn: &mut TcpStream) -> Result<Request, ReadError> {
    conn.set_read_timeout(Some(READ_TIMEOUT))?;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = conn.read(&mut chunk)?;
        if n == 0 {
            return Err(ReadError::Gone);
        }
        buf.extend_from_slice(&chunk[..n]);
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut req = httparse::Request::new(&mut headers);
        match req.parse(&buf) {
            Ok(httparse::Status::Complete(head_len)) => {
                let method = req.method.unwrap_or_default().to_string();
                let target = req.path.unwrap_or_default();
                let (path, query) = match target.split_once('?') {
                    Some((p, q)) => (p.to_string(), Some(q.to_string())),
                    None => (target.to_string(), None),
                };
                let mut list = Vec::new();
                for h in req.headers.iter() {
                    let value = std::str::from_utf8(h.value).map_err(|_| {
                        ReadError::Bad(format!("der Kopf {} ist kein UTF-8", h.name))
                    })?;
                    list.push((h.name.to_string(), value.trim().to_string()));
                }
                let mut request = Request {
                    method,
                    path,
                    query,
                    headers: list,
                    body: Vec::new(),
                };
                if request.header("Transfer-Encoding").is_some() {
                    return Err(ReadError::Bad(
                        "Transfer-Encoding wird nicht unterstützt; sende Content-Length".into(),
                    ));
                }
                let len = match request.header("Content-Length") {
                    None => 0,
                    Some(v) => v.parse::<usize>().map_err(|_| {
                        ReadError::Bad(format!("Content-Length `{v}` ist keine Zahl"))
                    })?,
                };
                if len > MAX_BODY {
                    return Err(ReadError::Bad(format!(
                        "der Rumpf hat {len} Bytes, erlaubt sind {MAX_BODY}"
                    )));
                }
                let mut body = buf[head_len..].to_vec();
                if body.len() > len {
                    return Err(ReadError::Bad(
                        "nach dem Rumpf folgen weitere Bytes; eine Anfrage je Verbindung".into(),
                    ));
                }
                let have = body.len();
                body.resize(len, 0);
                conn.read_exact(&mut body[have..])?;
                request.body = body;
                return Ok(request);
            }
            Ok(httparse::Status::Partial) if buf.len() <= MAX_HEAD => {}
            Ok(httparse::Status::Partial) => {
                return Err(ReadError::Bad("der Kopf der Anfrage ist zu lang".into()));
            }
            Err(e) => return Err(ReadError::Bad(format!("keine gültige HTTP-Anfrage: {e}"))),
        }
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        422 => "Unprocessable Content",
        _ => "Internal Server Error",
    }
}

/// Writes a response and ends the connection.
pub fn write_response(conn: &mut TcpStream, r: &Response) -> io::Result<()> {
    let mut out = format!("HTTP/1.1 {} {}\r\n", r.status, reason(r.status));
    if r.status != 204 {
        out.push_str(&format!(
            "Content-Type: {}\r\nContent-Length: {}\r\n",
            r.content_type,
            r.body.len()
        ));
    }
    out.push_str("Cache-Control: no-store\r\nConnection: close\r\n\r\n");
    let mut bytes = out.into_bytes();
    if r.status != 204 {
        bytes.extend_from_slice(&r.body);
    }
    conn.write_all(&bytes)?;
    conn.flush()?;
    conn.shutdown(std::net::Shutdown::Write)
}
