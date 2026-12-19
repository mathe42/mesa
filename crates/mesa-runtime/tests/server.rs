//! The server below generated code: header checks, method table, the
//! writer thread and the socket, with a hand-written `Service` over the
//! hand-written functions of S3 (`spec/protocol.md`, section 2).

mod hand;

use std::io::{Read, Write as _};
use std::path::Path;
use std::time::Duration;

use hand::*;
use mesa_clock::ManualClock;
use mesa_codec::key::KeyBuf;
use mesa_proto::frame::{
    ErrorCode, REQUEST_HEADER_LEN, RESPONSE_HEADER_LEN, RequestHeader, RequestId, Response,
    ResponseHeader, Status,
};
use mesa_proto::ids::abort_code;
use mesa_proto::payload;
use mesa_runtime::service::{self, check_str};
use mesa_runtime::{
    AbortCode, After, Args, Dispatcher, IdKeys, MethodKind, Outcome, RoTxn, RtError, Service,
    Store, StoreSpec, UnixSocket, Write, prefix_scan,
};
use serde::{Deserialize, Serialize};

const CREATE_LIST: u32 = 0xf152_2acd;
const SET_DONE: u32 = 0x1623_4a48;
const OPEN_TODOS: u32 = 0x6b66_db27;
const MAP_SIZE: usize = 10 << 20;

struct Todo;

#[derive(Serialize, Deserialize)]
struct CreateListArgs {
    title: String,
}

impl Args for CreateListArgs {
    fn check(&self) -> Result<(), String> {
        check_str("title", &self.title, 80)
    }
}

#[derive(Serialize, Deserialize)]
struct SetDoneArgs {
    todo: u64,
    done: bool,
}

impl Args for SetDoneArgs {
    fn check(&self) -> Result<(), String> {
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
struct OpenTodosArgs {
    list: u64,
}

impl Args for OpenTodosArgs {
    fn check(&self) -> Result<(), String> {
        Ok(())
    }
}

enum Call {
    CreateList(CreateListArgs),
    SetDone(SetDoneArgs),
}

struct Code<E>(E);

impl<E: std::fmt::Debug> AbortCode for Code<E> {
    fn code(&self) -> u32 {
        abort_code(&format!("{:?}", self.0))
    }
}

fn codes<T, E>(
    r: Result<T, mesa_runtime::TxnError<E>>,
) -> Result<T, mesa_runtime::TxnError<Code<E>>> {
    r.map_err(|e| match e {
        mesa_runtime::TxnError::Abort(a) => mesa_runtime::TxnError::Abort(Code(a)),
        mesa_runtime::TxnError::Rt(e) => mesa_runtime::TxnError::Rt(e),
    })
}

#[derive(Serialize)]
struct Row {
    id: u64,
    title: String,
}

impl Service for Todo {
    type Dbs = Dbs;
    type TxnCall = Call;
    const SPEC: StoreSpec = SPEC;

    fn dbs<C: mesa_clock::Clock>(store: &Store<C>) -> Dbs {
        Dbs::new(store)
    }

    fn method(id: u32) -> Option<MethodKind> {
        match id {
            CREATE_LIST | SET_DONE => Some(MethodKind::Txn),
            OPEN_TODOS => Some(MethodKind::Query),
            _ => None,
        }
    }

    fn run_query(
        dbs: &Dbs,
        txn: &RoTxn,
        method: u32,
        payload: &[u8],
        out: &mut Vec<u8>,
    ) -> Result<(), RtError> {
        match method {
            OPEN_TODOS => service::query_seq(payload, out, |a: OpenTodosArgs| {
                prefix_scan(
                    txn,
                    &dbs.todos_by_list,
                    &dbs.todos,
                    &KeyBuf::new().id(a.list).bool(false),
                    2,
                    |_, _: &TodosRow| true,
                    |id, r: TodosRow| Row { id, title: r.title },
                )
            }),
            _ => service::respond(out, &service::unknown_method(method)),
        }
    }

    fn decode_txn(method: u32, payload: &[u8]) -> Result<(Call, Vec<u8>), String> {
        match method {
            CREATE_LIST => service::txn_args(payload).map(|(a, c)| (Call::CreateList(a), c)),
            SET_DONE => service::txn_args(payload).map(|(a, c)| (Call::SetDone(a), c)),
            _ => Err("keine Transaktion".into()),
        }
    }

    fn run_txn(dbs: &Dbs, w: &mut Write<'_>, call: &Call) -> Result<Outcome, RtError> {
        match call {
            Call::CreateList(a) => service::outcome(codes(create_list(w, dbs, &a.title))),
            Call::SetDone(a) => service::outcome(codes(set_done(w, dbs, a.todo, a.done))),
        }
    }
}

fn keys(table: &str) -> [u8; 16] {
    let mut k = [9u8; 16];
    k[..table.len()].copy_from_slice(table.as_bytes());
    k
}

fn start(dir: &Path, max_request: u32) -> Dispatcher<Todo> {
    let store = Store::open(
        dir,
        MAP_SIZE,
        &SPEC,
        ManualClock::new(1),
        IdKeys::Fixed(&keys),
    )
    .unwrap();
    Dispatcher::<Todo>::start(store, max_request).0
}

fn rid(n: u8) -> RequestId {
    let mut id = [0u8; 16];
    id[0] = n;
    RequestId(id)
}

fn frame(method: u32, request_id: RequestId, payload: &[u8]) -> Vec<u8> {
    let mut f = RequestHeader {
        method,
        request_id,
        len: payload.len() as u32,
    }
    .encode()
    .to_vec();
    f.extend_from_slice(payload);
    f
}

fn parse(bytes: &[u8]) -> Response {
    let h = ResponseHeader::decode(bytes[..RESPONSE_HEADER_LEN].try_into().unwrap()).unwrap();
    let payload = bytes[RESPONSE_HEADER_LEN..].to_vec();
    assert_eq!(payload.len(), h.len as usize);
    Response {
        status: h.status,
        flags: h.flags,
        code: h.code,
        payload,
    }
}

fn exchange(d: &Dispatcher<Todo>, f: &[u8]) -> (Response, After) {
    let (bytes, after) = d.exchange(f);
    (parse(&bytes), after)
}

/// `exchange_into` writes what `exchange` returns, into a buffer that is
/// cleared and used again (ADR 0021).
#[test]
fn exchange_into_reuses_the_buffer() {
    let dir = tempfile::tempdir().unwrap();
    let d = start(dir.path(), 1 << 20);
    let mut out = vec![9; 3];
    for f in [
        frame(CREATE_LIST, rid(1), &payload::encode(&("A",))),
        frame(OPEN_TODOS, RequestId::NONE, &payload::encode(&(1u64,))),
        frame(0xdead_beef, RequestId::NONE, &[]),
    ]
    .iter()
    {
        let after = d.exchange_into(f, &mut out);
        // The second call of the transaction replays its stored answer,
        // byte for byte the same.
        let (expected, expected_after) = d.exchange(f);
        assert_eq!(out, expected);
        assert_eq!(after, expected_after);
    }
    // Nothing to answer: the buffer is empty afterwards.
    assert_eq!(d.exchange_into(b"MES", &mut out), After::Close);
    assert!(out.is_empty());
}

fn error_code(r: &Response) -> Option<ErrorCode> {
    (r.status == Status::Error).then(|| ErrorCode::from_code(r.code).unwrap())
}

fn create(d: &Dispatcher<Todo>, id: RequestId, title: &str) -> Response {
    exchange(d, &frame(CREATE_LIST, id, &payload::encode(&(title,)))).0
}

fn open_todos(d: &Dispatcher<Todo>, list: u64) -> Response {
    exchange(
        d,
        &frame(OPEN_TODOS, RequestId::NONE, &payload::encode(&(list,))),
    )
    .0
}

#[test]
fn calls_run_and_answer() {
    let dir = tempfile::tempdir().unwrap();
    let d = start(dir.path(), 1 << 20);
    let ok = create(&d, rid(1), "Einkauf");
    assert_eq!(ok.status, Status::Ok);
    let list: u64 = payload::decode(&ok.payload).unwrap();

    let empty = create(&d, rid(2), "");
    assert_eq!(empty, Response::abort(abort_code("EmptyTitle")));
    let conflict = create(&d, rid(3), "Einkauf");
    assert_eq!(conflict, Response::abort(1));

    let rows = open_todos(&d, list);
    assert_eq!(rows.status, Status::Ok);
    assert_eq!(rows.flags, 0);
    let none: Vec<(u64, String)> = payload::decode(&rows.payload).unwrap();
    assert!(none.is_empty());

    // Repetition: the same response, no second list.
    assert_eq!(create(&d, rid(1), "Einkauf"), ok);
    assert_eq!(create(&d, rid(4), "Zwei").status, Status::Ok);
}

/// The session ID is reserved: any value but 0 is refused before anything
/// runs, and the connection is closed.
#[test]
fn nonzero_session_id_is_refused_and_runs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let d = start(dir.path(), 1 << 20);
    for session in [1u64, 0x8000_0000_0000_0000, u64::MAX] {
        let mut f = frame(CREATE_LIST, rid(1), &payload::encode(&("A",)));
        f[12..20].copy_from_slice(&session.to_be_bytes());
        let (r, after) = exchange(&d, &f);
        assert_eq!(error_code(&r), Some(ErrorCode::BadHeader), "{session}");
        assert!(
            String::from_utf8(r.payload)
                .unwrap()
                .contains("Sitzungs-ID")
        );
        assert_eq!(after, After::Close);
    }
    // Nothing ran and nothing was stored under the request ID: the same
    // request with session 0 runs now, as the first list.
    let ok = create(&d, rid(1), "A");
    assert_eq!(ok.status, Status::Ok);
    let id: u64 = payload::decode(&ok.payload).unwrap();
    assert_eq!(id, mesa_codec::ids::IdPermutation::new(keys("lists")).id(1));
}

#[test]
fn header_errors() {
    let dir = tempfile::tempdir().unwrap();
    let d = start(dir.path(), 1 << 20);
    let good = frame(CREATE_LIST, rid(1), &payload::encode(&("A",)));

    let mut f = good.clone();
    f[0] = b'X';
    assert_eq!(
        d.exchange(&f),
        (Vec::new(), After::Close),
        "no answer to non-Mesa"
    );

    let mut f = good.clone();
    f[5] = 2;
    let (r, after) = exchange(&d, &f);
    assert_eq!(error_code(&r), Some(ErrorCode::BadHeader));
    assert_eq!(after, After::Close);

    let mut f = good.clone();
    f[10] = 0x80;
    assert_eq!(error_code(&exchange(&d, &f).0), Some(ErrorCode::BadHeader));

    // A transaction without, a query with request ID.
    let (r, after) = exchange(&d, &frame(CREATE_LIST, RequestId::NONE, &good[40..]));
    assert_eq!(error_code(&r), Some(ErrorCode::BadHeader));
    assert_eq!(after, After::Continue);
    let r = exchange(&d, &frame(OPEN_TODOS, rid(5), &payload::encode(&(1u64,)))).0;
    assert_eq!(error_code(&r), Some(ErrorCode::BadHeader));

    let r = exchange(&d, &frame(0xdead_beef, RequestId::NONE, &[])).0;
    assert_eq!(error_code(&r), Some(ErrorCode::UnknownMethod));
}

#[test]
fn bad_payloads_run_nothing_and_store_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let d = start(dir.path(), 1 << 20);
    let long = "x".repeat(81);
    let r = create(&d, rid(1), &long);
    assert_eq!(error_code(&r), Some(ErrorCode::BadPayload));
    assert_eq!(
        String::from_utf8(r.payload).unwrap(),
        "`title` ist 81 Bytes lang, erlaubt sind 80"
    );
    let mut trailing = payload::encode(&("A",));
    trailing.push(0);
    let r = exchange(&d, &frame(CREATE_LIST, rid(1), &trailing)).0;
    assert_eq!(error_code(&r), Some(ErrorCode::BadPayload));
    let r = exchange(&d, &frame(CREATE_LIST, rid(1), &[0x05, 0xff])).0;
    assert_eq!(error_code(&r), Some(ErrorCode::BadPayload));
    let r = exchange(&d, &frame(SET_DONE, rid(1), &[0x01, 0x02])).0;
    assert_eq!(
        error_code(&r),
        Some(ErrorCode::BadPayload),
        "bool must be 0 or 1"
    );
    // The request ID was not used up.
    assert_eq!(create(&d, rid(1), "A").status, Status::Ok);
}

#[test]
fn payload_over_the_limit_is_refused_unread() {
    let dir = tempfile::tempdir().unwrap();
    let d = start(dir.path(), 16);
    let mut f = frame(CREATE_LIST, rid(1), &payload::encode(&("A".repeat(20),)));
    let (r, after) = exchange(&d, &f);
    assert_eq!(error_code(&r), Some(ErrorCode::LimitExceeded));
    assert_eq!(after, After::Close);
    // Only the header counts: a length of 4 GiB is refused just the same.
    f.truncate(REQUEST_HEADER_LEN);
    f[36..40].copy_from_slice(&u32::MAX.to_be_bytes());
    let (r, _) = exchange(&d, &f);
    assert_eq!(error_code(&r), Some(ErrorCode::LimitExceeded));
}

// ----- over the socket --------------------------------------------------

struct Conn(mesa_runtime_conn::Stream);

mod mesa_runtime_conn {
    #[cfg(unix)]
    pub type Stream = std::os::unix::net::UnixStream;
    #[cfg(windows)]
    pub type Stream = uds_windows::UnixStream;
}

impl Conn {
    fn connect(path: &Path) -> Conn {
        Conn(mesa_runtime::connect(path).unwrap())
    }

    fn call(&mut self, f: &[u8]) -> Option<Response> {
        self.0.write_all(f).ok()?;
        let mut head = [0u8; RESPONSE_HEADER_LEN];
        self.0.read_exact(&mut head).ok()?;
        let h = ResponseHeader::decode(&head).unwrap();
        let mut payload = vec![0u8; h.len as usize];
        self.0.read_exact(&mut payload).ok()?;
        Some(Response {
            status: h.status,
            flags: h.flags,
            code: h.code,
            payload,
        })
    }

    /// Whether the server answers nothing more. With a timeout: on
    /// Windows, the end of an AF_UNIX connection does not always reach a
    /// blocked reader (ADR 0014).
    fn answers_nothing(&mut self) -> bool {
        self.0
            .set_read_timeout(Some(std::time::Duration::from_secs(3)))
            .unwrap();
        let mut b = [0u8; 1];
        matches!(self.0.read(&mut b), Ok(0) | Err(_))
    }
}

#[test]
fn over_the_socket_spinning() {
    over_the_socket(mesa_runtime::DEFAULT_SPIN);
}

#[test]
fn over_the_socket_blocking() {
    over_the_socket(Duration::ZERO);
}

/// A server on a socket in `dir`, with this spin budget.
fn serve_in(dir: &Path, spin: Duration) -> std::path::PathBuf {
    let d = start(&dir.join("data"), 1 << 20);
    let sock = dir.join("t.sock");
    let socket = UnixSocket::bind(&sock).unwrap();
    std::thread::spawn(move || mesa_runtime::serve(&socket, &d, spin));
    sock
}

fn over_the_socket(spin: Duration) {
    let dir = tempfile::tempdir().unwrap();
    let sock = serve_in(dir.path(), spin);

    let mut c = Conn::connect(&sock);
    let ok = c
        .call(&frame(CREATE_LIST, rid(1), &payload::encode(&("A",))))
        .unwrap();
    assert_eq!(ok.status, Status::Ok);
    // Two calls back to back on one connection, answers in order.
    let mut two = frame(CREATE_LIST, rid(1), &payload::encode(&("A",)));
    two.extend(frame(CREATE_LIST, rid(2), &payload::encode(&("",))));
    let first = c.call(&two).unwrap();
    assert_eq!(first, ok);
    let mut head = [0u8; RESPONSE_HEADER_LEN];
    c.0.read_exact(&mut head).unwrap();
    let second = ResponseHeader::decode(&head).unwrap();
    assert_eq!(second.status, Status::Abort);
    assert_eq!(second.code, abort_code("EmptyTitle"));

    // A session ID other than 0: BadHeader, then the server closes.
    let mut f = frame(CREATE_LIST, rid(3), &payload::encode(&("B",)));
    f[19] = 1;
    let r = c.call(&f).unwrap();
    assert_eq!(error_code(&r), Some(ErrorCode::BadHeader));
    // A valid call after it is not run: the connection is finished.
    let _ =
        c.0.write_all(&frame(CREATE_LIST, rid(4), &payload::encode(&("C",))));
    assert!(c.answers_nothing());

    // Another connection works; neither B nor C was created.
    let mut c = Conn::connect(&sock);
    let b = c
        .call(&frame(CREATE_LIST, rid(3), &payload::encode(&("B",))))
        .unwrap();
    assert_eq!(b.status, Status::Ok);
    let c2 = c
        .call(&frame(CREATE_LIST, rid(5), &payload::encode(&("C",))))
        .unwrap();
    assert_eq!(c2.status, Status::Ok, "C did not exist yet");

    // A second server on the same socket is refused while this one runs.
    let err = UnixSocket::bind(&sock).err().unwrap();
    assert!(err.contains("antwortet schon"), "{err}");
}

/// The read transaction a connection keeps between queries is renewed for
/// each: a write is visible to the next read of the same connection
/// (ADR 0019), with and without the spin before blocking.
#[test]
fn a_write_is_seen_by_the_next_read_of_the_connection() {
    for spin in [mesa_runtime::DEFAULT_SPIN, Duration::ZERO] {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(
            &dir.path().join("data"),
            MAP_SIZE,
            &SPEC,
            ManualClock::new(1),
            IdKeys::Fixed(&keys),
        )
        .unwrap();
        let db = Dbs::new(&store);
        let list = store.write(|w| create_list(w, &db, "L")).unwrap().unwrap();
        let todo = store
            .write(|w| add_todo(w, &db, list, "T", Priority::Normal, None))
            .unwrap()
            .unwrap();
        let d = Dispatcher::<Todo>::start(store, 1 << 20).0;
        let sock = dir.path().join("t.sock");
        let socket = UnixSocket::bind(&sock).unwrap();
        std::thread::spawn(move || mesa_runtime::serve(&socket, &d, spin));

        let mut c = Conn::connect(&sock);
        let open = |c: &mut Conn| -> usize {
            let r = c
                .call(&frame(
                    OPEN_TODOS,
                    RequestId::NONE,
                    &payload::encode(&(list,)),
                ))
                .unwrap();
            assert_eq!(r.status, Status::Ok);
            payload::decode::<Vec<(u64, String)>>(&r.payload)
                .unwrap()
                .len()
        };
        assert_eq!(open(&mut c), 1);
        for i in 0..100u8 {
            let done = i % 2 == 0;
            let r = c
                .call(&frame(
                    SET_DONE,
                    rid(i + 1),
                    &payload::encode(&(todo, done)),
                ))
                .unwrap();
            assert_eq!(r.status, Status::Ok, "{r:?}");
            assert_eq!(open(&mut c), usize::from(!done), "after write {i}");
        }
    }
}

/// Frames that arrive in pieces, and payloads larger than the read
/// buffer, are put together; the connection stays usable.
#[test]
fn frames_in_pieces_and_large_payloads() {
    for spin in [mesa_runtime::DEFAULT_SPIN, Duration::ZERO] {
        let dir = tempfile::tempdir().unwrap();
        let sock = serve_in(dir.path(), spin);
        let mut c = Conn::connect(&sock);
        let f = frame(CREATE_LIST, rid(1), &payload::encode(&("Stück für Stück",)));
        for b in &f {
            c.0.write_all(std::slice::from_ref(b)).unwrap();
            c.0.flush().unwrap();
        }
        let mut head = [0u8; RESPONSE_HEADER_LEN];
        c.0.read_exact(&mut head).unwrap();
        let h = ResponseHeader::decode(&head).unwrap();
        assert_eq!(h.status, Status::Ok);
        let mut rest = vec![0u8; h.len as usize];
        c.0.read_exact(&mut rest).unwrap();
        // 200 KiB of payload: more than the read buffer, below the limit.
        // The title is too long, so BadPayload, and the connection stays.
        let big = payload::encode(&("x".repeat(200 << 10),));
        let r = c.call(&frame(CREATE_LIST, rid(2), &big)).unwrap();
        assert_eq!(error_code(&r), Some(ErrorCode::BadPayload));
        let r = c
            .call(&frame(CREATE_LIST, rid(3), &payload::encode(&("B",))))
            .unwrap();
        assert_eq!(r.status, Status::Ok);
    }
}

#[test]
fn stale_socket_file_is_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let sock = dir.path().join("s.sock");
    drop(UnixSocket::bind(&sock).unwrap());
    let again = UnixSocket::bind(&sock);
    assert!(again.is_ok(), "{:?}", again.err());
}

#[test]
fn socket_path_length_is_checked_at_start() {
    let long = Path::new("r").join("x".repeat(mesa_runtime::MAX_SOCKET_PATH));
    let err = UnixSocket::bind(&long).err().unwrap();
    assert!(err.contains("Bytes lang"), "{err}");
    let ok = "y".repeat(mesa_runtime::MAX_SOCKET_PATH);
    assert!(mesa_runtime::check_socket_path(Path::new(&ok)).is_ok());

    let config = mesa_runtime::ServerConfig {
        socket: long,
        data_dir: "unused".into(),
        map_size: MAP_SIZE,
        max_request: 1 << 20,
        spin: mesa_runtime::DEFAULT_SPIN,
        group: mesa_runtime::GroupLimit::DEFAULT,
    };
    let err = mesa_runtime::run::<Todo, _>(&config, ManualClock::new(0)).unwrap_err();
    assert!(err.contains("Socketpfad"), "{err}");
    assert!(!Path::new("unused").exists(), "nothing was opened");
}

#[test]
fn command_line_overrides_the_defaults() {
    let defaults = mesa_runtime::ServerConfig {
        socket: "./run/todo.sock".into(),
        data_dir: "./data".into(),
        map_size: 1 << 30,
        max_request: mesa_runtime::DEFAULT_MAX_REQUEST,
        spin: mesa_runtime::DEFAULT_SPIN,
        group: mesa_runtime::GroupLimit::DEFAULT,
    };
    let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let c = mesa_runtime::parse_args(defaults.clone(), &args(&[]))
        .unwrap()
        .unwrap();
    assert_eq!(c, defaults);
    let c = mesa_runtime::parse_args(
        defaults.clone(),
        &args(&[
            "--socket",
            "s.sock",
            "--map-size",
            "64MiB",
            "--data-dir",
            "d",
        ]),
    )
    .unwrap()
    .unwrap();
    assert_eq!(c.socket, Path::new("s.sock"));
    assert_eq!(c.data_dir, Path::new("d"));
    assert_eq!(c.map_size, 64 << 20);
    assert_eq!(c.spin, mesa_runtime::DEFAULT_SPIN);
    let c = mesa_runtime::parse_args(defaults.clone(), &args(&["--spin-us", "0"]))
        .unwrap()
        .unwrap();
    assert_eq!(c.spin, Duration::ZERO);
    assert!(mesa_runtime::parse_args(defaults.clone(), &args(&["--spin-us", "-1"])).is_err());
    let c = mesa_runtime::parse_args(
        defaults.clone(),
        &args(&["--group-max", "1", "--group-bytes", "64KiB"]),
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        c.group,
        mesa_runtime::GroupLimit {
            max_txns: 1,
            max_bytes: 64 << 10
        }
    );
    assert_eq!(defaults.group.max_txns, 64);
    assert_eq!(defaults.group.max_bytes, 4 << 20);
    for bad in [
        ["--group-max", "0"],
        ["--group-max", "x"],
        ["--group-bytes", "0"],
    ] {
        assert!(mesa_runtime::parse_args(defaults.clone(), &args(&bad)).is_err());
    }
    assert_eq!(
        mesa_runtime::parse_args(defaults.clone(), &args(&["--help"])).unwrap(),
        None
    );
    assert!(mesa_runtime::parse_args(defaults.clone(), &args(&["--socket"])).is_err());
    assert!(mesa_runtime::parse_args(defaults.clone(), &args(&["--map-size", "1TB"])).is_err());
    assert!(mesa_runtime::parse_args(defaults, &args(&["--port", "1"])).is_err());
    assert_eq!(mesa_runtime::parse_size("1GiB"), Some(1 << 30));
    assert_eq!(mesa_runtime::parse_size("4096"), Some(4096));
    assert_eq!(mesa_runtime::parse_size("0"), None);
}

/// A client over shared memory (`spec/protocol.md`, section 7), written
/// against `mesa-shm` directly.
struct Shm {
    stream: mesa_runtime_conn::Stream,
    end: mesa_shm::ClientEnd<mesa_shm::Segment>,
    spin: Duration,
}

impl Shm {
    fn connect(path: &Path, spin: Duration) -> Shm {
        let stream = mesa_runtime::connect(path).unwrap();
        let end = mesa_shm::connect(&stream).unwrap();
        Shm { stream, end, spin }
    }

    /// One call; `None` if the server ended the connection.
    fn call(&mut self, f: &[u8]) -> Option<Response> {
        use mesa_shm::{Bell, Incoming, SocketBell};
        let mut bell = SocketBell::new(&self.stream);
        let sent = self.end.send(f);
        if sent.ring {
            bell.ring().ok()?;
        }
        if sent.on_socket {
            mesa_shm::write_frame(&self.stream, f).ok()?;
        }
        let mut out = Vec::new();
        match self.end.wait(self.spin, &mut bell).unwrap()? {
            Incoming::Slot(len) => self.end.read_response(len, &mut out),
            Incoming::OnSocket => {
                out.resize(RESPONSE_HEADER_LEN, 0);
                mesa_shm::read_frame_start(&self.stream, &mut out).unwrap();
                let h = ResponseHeader::decode(out[..].try_into().unwrap()).unwrap();
                out.resize(RESPONSE_HEADER_LEN + h.len as usize, 0);
                mesa_shm::read_frame_rest(&self.stream, &mut out[RESPONSE_HEADER_LEN..]).unwrap();
            }
        }
        Some(parse(&out))
    }
}

impl Drop for Shm {
    fn drop(&mut self) {
        if self.end.close() {
            use mesa_shm::Bell;
            let _ = mesa_shm::SocketBell::new(&self.stream).ring();
        }
    }
}

fn over_shared_memory(spin: Duration) {
    let dir = tempfile::tempdir().unwrap();
    let sock = serve_in(dir.path(), spin);

    let mut c = Shm::connect(&sock, spin);
    let ok = c
        .call(&frame(CREATE_LIST, rid(1), &payload::encode(&("A",))))
        .unwrap();
    assert_eq!(ok.status, Status::Ok);
    // The same request ID again: the stored answer.
    let again = c
        .call(&frame(CREATE_LIST, rid(1), &payload::encode(&("A",))))
        .unwrap();
    assert_eq!(again, ok);
    let abort = c
        .call(&frame(CREATE_LIST, rid(2), &payload::encode(&("",))))
        .unwrap();
    assert_eq!(abort.status, Status::Abort);
    assert_eq!(abort.code, abort_code("EmptyTitle"));
    for i in 0..200u8 {
        let r = c
            .call(&frame(
                CREATE_LIST,
                rid(10 + i),
                &payload::encode(&(format!("L{i}"),)),
            ))
            .unwrap();
        assert_eq!(r.status, Status::Ok);
    }
    // A request larger than the slot goes over the socket and is checked
    // the same way: the title is too long.
    let long = "x".repeat(70_000);
    let r = c
        .call(&frame(
            CREATE_LIST,
            rid(3),
            &payload::encode(&(long.as_str(),)),
        ))
        .unwrap();
    assert_eq!(error_code(&r), Some(ErrorCode::BadPayload));

    // A session ID other than 0: BadHeader, then the server ends.
    let mut f = frame(CREATE_LIST, rid(4), &payload::encode(&("B",)));
    f[19] = 1;
    let r = c.call(&f).unwrap();
    assert_eq!(error_code(&r), Some(ErrorCode::BadHeader));
    assert!(
        c.call(&frame(CREATE_LIST, rid(5), &payload::encode(&("C",))))
            .is_none(),
        "the connection is finished"
    );

    // Another connection works; neither B nor C was created.
    let mut c = Shm::connect(&sock, spin);
    let b = c
        .call(&frame(CREATE_LIST, rid(4), &payload::encode(&("B",))))
        .unwrap();
    assert_eq!(b.status, Status::Ok);
    // The socket path works next to it.
    let mut plain = Conn::connect(&sock);
    let r = plain
        .call(&frame(CREATE_LIST, rid(5), &payload::encode(&("C",))))
        .unwrap();
    assert_eq!(r.status, Status::Ok, "C did not exist yet");
}

#[test]
fn over_shared_memory_spinning() {
    over_shared_memory(mesa_runtime::DEFAULT_SPIN);
}

#[test]
fn over_shared_memory_blocking() {
    over_shared_memory(Duration::ZERO);
}

/// A payload over the limit, over the socket of a shared-memory
/// connection: refused unread, then the server ends (section 2.1, case 3).
#[test]
fn over_shared_memory_the_limit_holds() {
    let dir = tempfile::tempdir().unwrap();
    let d = start(&dir.path().join("data"), 100_000);
    let sock = dir.path().join("t.sock");
    let socket = UnixSocket::bind(&sock).unwrap();
    std::thread::spawn(move || mesa_runtime::serve(&socket, &d, Duration::ZERO));
    let mut c = Shm::connect(&sock, Duration::ZERO);
    let long = "x".repeat(120_000);
    let r = c
        .call(&frame(
            CREATE_LIST,
            rid(1),
            &payload::encode(&(long.as_str(),)),
        ))
        .unwrap();
    assert_eq!(error_code(&r), Some(ErrorCode::LimitExceeded));
    assert!(
        c.call(&frame(CREATE_LIST, rid(2), &payload::encode(&("A",))))
            .is_none()
    );
}

/// A write is visible to the next read of the same connection over shared
/// memory too (ADR 0019): the read transaction is renewed.
#[test]
fn over_shared_memory_a_write_is_seen_by_the_next_read() {
    for spin in [mesa_runtime::DEFAULT_SPIN, Duration::ZERO] {
        let dir = tempfile::tempdir().unwrap();
        let mut store = Store::open(
            &dir.path().join("data"),
            MAP_SIZE,
            &SPEC,
            ManualClock::new(1),
            IdKeys::Fixed(&keys),
        )
        .unwrap();
        let db = Dbs::new(&store);
        let list = store.write(|w| create_list(w, &db, "L")).unwrap().unwrap();
        let todo = store
            .write(|w| add_todo(w, &db, list, "T", Priority::Normal, None))
            .unwrap()
            .unwrap();
        let d = Dispatcher::<Todo>::start(store, 1 << 20).0;
        let sock = dir.path().join("t.sock");
        let socket = UnixSocket::bind(&sock).unwrap();
        std::thread::spawn(move || mesa_runtime::serve(&socket, &d, spin));

        let mut c = Shm::connect(&sock, spin);
        let open = |c: &mut Shm| -> usize {
            let r = c
                .call(&frame(
                    OPEN_TODOS,
                    RequestId::NONE,
                    &payload::encode(&(list,)),
                ))
                .unwrap();
            assert_eq!(r.status, Status::Ok);
            payload::decode::<Vec<(u64, String)>>(&r.payload)
                .unwrap()
                .len()
        };
        assert_eq!(open(&mut c), 1);
        for i in 0..100u8 {
            let done = i % 2 == 0;
            let r = c
                .call(&frame(
                    SET_DONE,
                    rid(i + 1),
                    &payload::encode(&(todo, done)),
                ))
                .unwrap();
            assert_eq!(r.status, Status::Ok);
            assert_eq!(open(&mut c), usize::from(!done), "call {i}");
        }
    }
}

/// A hostile client writes random words over its whole segment, with
/// requests among them; the server neither crashes nor hangs, and serves
/// other connections all along.
#[test]
fn a_hostile_client_over_shared_memory_hurts_nobody_else() {
    use mesa_shm::Region;
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let sock = serve_in(dir.path(), mesa_runtime::DEFAULT_SPIN);
    for seed in 1..=4u64 {
        let hostile = Shm::connect(&sock, Duration::ZERO);
        let words = hostile.end.region().words();
        let mut x = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_millis(200) {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            let i = (x as usize >> 3) % words.len();
            let v = match x % 5 {
                0 => x,
                1 => x % 300,
                2 => u64::from_le_bytes(*b"MESA\x00\x01\x00\x00"),
                3 => u64::MAX,
                _ => 0,
            };
            words[i].store(v, Ordering::Relaxed);
            // Bump the request number (word 16) now and then.
            if x % 7 == 0 {
                words[16].fetch_add(1, Ordering::Release);
            }
        }
        let mut good = Conn::connect(&sock);
        let r = good
            .call(&frame(
                CREATE_LIST,
                rid(seed as u8),
                &payload::encode(&(format!("G{seed}"),)),
            ))
            .unwrap();
        assert_eq!(r.status, Status::Ok);
        let mut good = Shm::connect(&sock, Duration::ZERO);
        let r = good
            .call(&frame(
                CREATE_LIST,
                rid(100 + seed as u8),
                &payload::encode(&(format!("H{seed}"),)),
            ))
            .unwrap();
        assert_eq!(r.status, Status::Ok);
    }
}

/// A clock that holds the writer thread at its first reading until the
/// test opens the gate: meanwhile further calls wait in the channel.
#[derive(Clone)]
struct GateClock {
    gate: std::sync::Arc<(std::sync::Mutex<bool>, std::sync::Condvar)>,
    reads: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl mesa_clock::Clock for GateClock {
    fn now(&mut self) -> i64 {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let (open, cv) = &*self.gate;
        let mut open = open.lock().unwrap();
        while !*open {
            open = cv.wait(open).unwrap();
        }
        1_000
    }
}

/// What waits while the writer thread is busy is committed as one group
/// (ADR 0023): successes, aborts and a repetition of the same request ID in
/// the same group, each with the answer serial execution gives.
#[test]
fn waiting_calls_are_committed_as_one_group() {
    use std::sync::atomic::Ordering;
    let dir = tempfile::tempdir().unwrap();
    let clock = GateClock {
        gate: Default::default(),
        reads: Default::default(),
    };
    let store = Store::open(
        dir.path(),
        MAP_SIZE,
        &SPEC,
        clock.clone(),
        IdKeys::Fixed(&keys),
    )
    .unwrap();
    let (d, writer) =
        Dispatcher::<Todo>::start_grouped(store, 1 << 20, mesa_runtime::GroupLimit::DEFAULT);
    assert_eq!(d.groups(), 0);

    let calls: &[(u8, &str)] = &[
        (2, "B"),
        (3, ""),  // EmptyTitle
        (4, "A"), // Conflict with the first group
        (2, "B"), // the same request again, in the same group
        (5, "C"),
    ];
    let (first, rest) = std::thread::scope(|s| {
        let first = s.spawn(|| create(&d, rid(1), "A"));
        // The writer thread holds in the first group.
        while clock.reads.load(Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        let rest: Vec<_> = calls
            .iter()
            .map(|&(n, t)| {
                let d = &d;
                s.spawn(move || create(d, rid(n), t))
            })
            .collect();
        // Time for every call to reach the channel.
        std::thread::sleep(Duration::from_secs(1));
        let (open, cv) = &*clock.gate;
        *open.lock().unwrap() = true;
        cv.notify_all();
        (
            first.join().unwrap(),
            rest.into_iter()
                .map(|h| h.join().unwrap())
                .collect::<Vec<_>>(),
        )
    });
    assert_eq!(first.status, Status::Ok);
    assert_eq!(d.groups(), 2, "the waiting calls form one group");
    // Five transactions ran; the repetition read no clock.
    assert_eq!(clock.reads.load(Ordering::SeqCst), 5);
    assert_eq!(rest[0].status, Status::Ok);
    assert_eq!(rest[1], Response::abort(abort_code("EmptyTitle")));
    assert_eq!(rest[2], Response::abort(abort_code("Conflict")));
    assert_eq!(rest[3], rest[0], "byte for byte the same answer");
    assert_eq!(rest[4].status, Status::Ok);
    // Each is durable and answers the same again, now from a third group.
    for (&(n, t), r) in calls.iter().zip(&rest) {
        assert_eq!(&create(&d, rid(n), t), r);
    }
    assert_eq!(clock.reads.load(Ordering::SeqCst), 5);
    drop(d);
    writer.join().unwrap();

    let store = Store::open(
        dir.path(),
        MAP_SIZE,
        &SPEC,
        ManualClock::new(1),
        IdKeys::Fixed(&keys),
    )
    .unwrap();
    let entries = store.request_entries().unwrap();
    assert_eq!(entries.len(), 5);
    assert_eq!(store.counter("lists").unwrap(), 3);
    // The times of serial execution: 1000, then last + 1 for each success;
    // an abort has the time of the next success.
    let time = |n: u8| entries.iter().find(|(id, _)| *id == rid(n)).unwrap().1.time;
    assert_eq!(time(1), 1_000);
    assert_eq!(store.last_time().unwrap(), Some(1_002));
    assert!([time(2), time(5)].contains(&1_001));
    assert!([time(2), time(5)].contains(&1_002));
}
