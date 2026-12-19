//! The client core against a scripted server: framing, decoding of
//! results, the mapping of aborts and errors, and the socket connection.

use std::io::{self, Read, Write};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mesa_client::{
    Aborts, Client, DEFAULT_SPIN, Error, Exchange, NoAbort, RequestId, Rows, ShmExchange,
    SocketExchange,
};
use mesa_proto::frame::{ErrorCode, FLAG_TRUNCATED, REQUEST_HEADER_LEN, RequestHeader, Response};
use mesa_proto::ids::abort_code;
use mesa_proto::payload;

/// Answers with fixed responses and records the requests.
#[derive(Clone, Default)]
struct Scripted {
    responses: Arc<Mutex<Vec<Vec<u8>>>>,
    requests: Arc<Mutex<Vec<Vec<u8>>>>,
}

impl Scripted {
    fn new(responses: Vec<Response>) -> Self {
        Self::frames(responses.iter().map(Response::to_frame).collect())
    }

    fn frames(frames: Vec<Vec<u8>>) -> Self {
        Scripted {
            responses: Arc::new(Mutex::new(frames)),
            requests: Arc::default(),
        }
    }

    fn requests(&self) -> Vec<Vec<u8>> {
        self.requests.lock().unwrap().clone()
    }
}

impl Exchange for Scripted {
    fn exchange<R>(
        &self,
        request: impl FnOnce(&mut Vec<u8>) -> io::Result<()>,
        response: impl FnOnce(&[u8]) -> R,
    ) -> io::Result<R> {
        let mut frame = Vec::new();
        request(&mut frame)?;
        self.requests.lock().unwrap().push(frame);
        let answer = self.responses.lock().unwrap().remove(0);
        Ok(response(&answer))
    }
}

#[derive(Debug, PartialEq, Eq)]
enum AddAbort {
    Conflict,
    EmptyTitle,
}

impl Aborts for AddAbort {
    fn from_code(code: u32) -> Option<Self> {
        match code {
            mesa_client::codes::CONFLICT => Some(AddAbort::Conflict),
            c if c == abort_code("EmptyTitle") => Some(AddAbort::EmptyTitle),
            _ => None,
        }
    }
}

const ADD: u32 = 0xc094_4b7e;
const OPEN: u32 = 0x6b66_db27;

#[test]
fn a_transaction_is_framed_and_decoded() {
    let s = Scripted::new(vec![Response::ok(payload::encode(&7u64), 0)]);
    let c = Client::new(s.clone());
    let id = RequestId::new();
    let v: u64 = c.txn::<_, _, AddAbort>(ADD, id, &(5u64, "a")).unwrap();
    assert_eq!(v, 7);
    let req = &s.requests()[0];
    let h = RequestHeader::decode(req[..REQUEST_HEADER_LEN].try_into().unwrap()).unwrap();
    assert_eq!((h.method, h.request_id), (ADD, id));
    assert_eq!(h.len as usize, req.len() - REQUEST_HEADER_LEN);
    assert_eq!(&req[REQUEST_HEADER_LEN..], payload::encode(&(5u64, "a")));
}

#[test]
fn queries_carry_no_request_id_and_report_truncation() {
    let s = Scripted::new(vec![
        Response::ok(payload::encode(&vec![(1u64, "x")]), FLAG_TRUNCATED),
        Response::ok(payload::encode(&None::<u64>), 0),
    ]);
    let c = Client::new(s.clone());
    let rows: Rows<(u64, String)> = c.query_seq(OPEN, &(3u64,)).unwrap();
    assert!(rows.truncated());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0], (1, "x".to_string()));
    let one: Option<u64> = c.query_one(OPEN, &(3u64,)).unwrap();
    assert_eq!(one, None);
    for req in s.requests() {
        let h = RequestHeader::decode(req[..REQUEST_HEADER_LEN].try_into().unwrap()).unwrap();
        assert!(h.request_id.is_none());
    }
}

#[test]
fn aborts_and_errors() {
    let s = Scripted::new(vec![
        Response::abort(abort_code("EmptyTitle")),
        Response::abort(1),
        Response::abort(abort_code("SomethingNew")),
        Response::error(ErrorCode::BadPayload, "`title` ist zu lang"),
    ]);
    let c = Client::new(s);
    let id = RequestId::new();
    let call = || c.txn::<_, u64, AddAbort>(ADD, id, &());
    assert!(matches!(call(), Err(Error::Abort(AddAbort::EmptyTitle))));
    assert!(matches!(call(), Err(Error::Abort(AddAbort::Conflict))));
    match call() {
        Err(Error::UnknownAbort(code)) => assert_eq!(code, abort_code("SomethingNew")),
        other => panic!("{other:?}"),
    }
    match call() {
        Err(Error::Protocol { code, message }) => {
            assert_eq!(code, ErrorCode::BadPayload);
            assert_eq!(message, "`title` ist zu lang");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn bad_responses() {
    let ok = Response::ok(payload::encode(&7u64), 0).to_frame();
    let mut short = ok.clone();
    short.pop();
    let mut magic = ok.clone();
    magic[0] = b'X';
    let trailing = Response::ok([payload::encode(&7u64), vec![0]].concat(), 0).to_frame();
    let unknown_error = Response {
        code: 99,
        ..Response::error(ErrorCode::Internal, "")
    }
    .to_frame();
    let s = Scripted::frames(vec![short, magic, trailing, unknown_error, vec![1, 2]]);
    let c = Client::new(s);
    for _ in 0..5 {
        let r = c.query_one::<_, u64>(OPEN, &());
        assert!(matches!(r, Err(Error::<NoAbort>::BadResponse(_))), "{r:?}");
    }
}

// ----- over a socket ----------------------------------------------------

#[cfg(unix)]
use std::os::unix::net::UnixListener;
#[cfg(windows)]
use uds_windows::UnixListener;

/// A server that answers each request with `Ok(Some(len of payload))` and refuses
/// a method ID of 0 with `BadHeader`, then closes, as the real one does.
/// Method [`BIG`] answers 20 000 bytes, method [`SLOW`] writes its answer
/// in pieces with pauses, longer than the spin budget of the client.
fn serve(listener: UnixListener) {
    for conn in listener.incoming() {
        let mut conn = conn.unwrap();
        std::thread::spawn(move || {
            loop {
                let mut head = [0u8; REQUEST_HEADER_LEN];
                if conn.read_exact(&mut head).is_err() {
                    return;
                }
                let h = RequestHeader::decode(&head).unwrap();
                let mut p = vec![0u8; h.len as usize];
                conn.read_exact(&mut p).unwrap();
                if h.method == 0 {
                    let r = Response::error(ErrorCode::BadHeader, "nein");
                    conn.write_all(&r.to_frame()).unwrap();
                    return;
                }
                let frame = match h.method {
                    BIG => Response::ok(payload::encode(&Some(vec![7u8; 20_000])), 0),
                    _ => Response::ok(payload::encode(&Some(p.len() as u64)), 0),
                }
                .to_frame();
                if h.method == SLOW {
                    for piece in frame.chunks(5) {
                        std::thread::sleep(std::time::Duration::from_millis(2));
                        conn.write_all(piece).unwrap();
                        conn.flush().unwrap();
                    }
                } else {
                    conn.write_all(&frame).unwrap();
                }
            }
        });
    }
}

const BIG: u32 = 0xb1b1_b1b1;
const SLOW: u32 = 0x5105_5105;

#[test]
fn over_a_socket_spinning() {
    over_a_socket_with_reconnect_after_refusal(DEFAULT_SPIN);
}

#[test]
fn over_a_socket_blocking() {
    over_a_socket_with_reconnect_after_refusal(Duration::ZERO);
}

fn over_a_socket_with_reconnect_after_refusal(spin: Duration) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("c.sock");
    let listener = UnixListener::bind(&path).unwrap();
    std::thread::spawn(move || serve(listener));

    let c = Client::new(SocketExchange::with_spin(&path, spin));
    // Larger than the read buffer of the connection, and in pieces with
    // pauses longer than the spin budget.
    let big: Option<Vec<u8>> = c.query_one(BIG, &()).unwrap();
    assert_eq!(big, Some(vec![7u8; 20_000]));
    let n: Option<u64> = c.query_one(SLOW, &("ab",)).unwrap();
    assert_eq!(n, Some(3));
    let n: Option<u64> = c.query_one(OPEN, &("abc",)).unwrap();
    assert_eq!(n, Some(4));
    let r = c.query_one::<_, u64>(0, &());
    assert!(matches!(
        r,
        Err(Error::Protocol {
            code: ErrorCode::BadHeader,
            ..
        })
    ));
    // The next call opens a new connection.
    let n: Option<u64> = c.query_one(OPEN, &("abcdef",)).unwrap();
    assert_eq!(n, Some(7));
}

#[test]
fn a_missing_server_is_an_io_error() {
    let dir = tempfile::tempdir().unwrap();
    let c = Client::new(SocketExchange::new(dir.path().join("none.sock")));
    assert!(matches!(
        c.query_one::<_, u64>(OPEN, &()),
        Err(Error::Io(_))
    ));
}

/// Shared memory is asked for explicitly: a server that does not offer it
/// is an error, and the client does not fall back to the plain socket
/// (ADR 0011, ADR 0022).
#[test]
fn shared_memory_without_a_server_that_offers_it_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("c.sock");
    let listener = UnixListener::bind(&path).unwrap();
    let seen = std::thread::spawn(move || {
        // An old server: reads a whole request header, sees no MESA,
        // closes.
        let (mut conn, _) = listener.accept().unwrap();
        let mut first = [0u8; 40];
        conn.read_exact(&mut first).unwrap();
        first
    });
    let c = Client::new(ShmExchange::new(&path));
    match c.query_one::<_, u64>(OPEN, &()) {
        Err(Error::Io(e)) => assert_eq!(e.kind(), io::ErrorKind::Unsupported, "{e}"),
        other => panic!("{other:?}"),
    }
    let seen = seen.join().unwrap();
    assert_eq!(&seen[..8], b"MSHM\x00\x01\x00\x00");
    assert!(seen[8..].iter().all(|&b| b == 0));
}
