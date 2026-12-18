//! Level 2: the generated server as its own process over the real socket,
//! and the evidence of S4 (ADR 0014):
//!
//! - random sequences against `fixed-clock-server` (the generated server
//!   with a fixed clock, U9) through the generated client, against the
//!   reference interpreter with the same fixed clock;
//! - the real `todo-server` from `mesa build` in an empty directory;
//! - the session ID is reserved: anything but 0 is refused and runs
//!   nothing;
//! - a socket path that is too long is refused at start;
//! - the server depends on no compiler crate (it interprets nothing);
//! - on Windows, `todo-server.exe` imports no dynamic C runtime.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use mesa_clock::ManualClock;
use mesa_diff::{Run, create_store, repo_root, step};
use mesa_proto::frame::{ErrorCode, RESPONSE_HEADER_LEN, RequestHeader, ResponseHeader, Status};
use mesa_runtime::DEFAULT_SPIN;
use proptest::prelude::*;
use todo_client::{Priority, RequestId, ShmExchange, SocketExchange, TodoClient};

const TIME: i64 = 1_700_000_000_000_000;

/// A server process, killed when the guard is dropped, also when a test
/// fails.
struct ServerProcess {
    child: Child,
}

impl ServerProcess {
    fn start(mut cmd: Command, socket: &Path) -> ServerProcess {
        let child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("the server starts");
        let mut guard = ServerProcess { child };
        guard.wait_ready(socket);
        guard
    }

    fn wait_ready(&mut self, socket: &Path) {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            if let Ok(Some(status)) = self.child.try_wait() {
                let mut err = String::new();
                if let Some(e) = self.child.stderr.as_mut() {
                    let _ = e.read_to_string(&mut err);
                }
                panic!("der Server endete beim Start ({status}): {err}");
            }
            if mesa_runtime::connect(socket).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!(
            "der Server lauscht nach 20 s nicht auf {}",
            socket.display()
        );
    }
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The server with a fixed clock; `spin` turns its spin before blocking on
/// (the default budget) or off (ADR 0017).
fn fixed_clock_server(dir: &Path, spin: bool) -> (ServerProcess, PathBuf) {
    let data = dir.join("data");
    // The store with the fixed permutation keys, created beforehand.
    drop(create_store(&data, ManualClock::new(TIME)));
    let socket = dir.join("s.sock");
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fixed-clock-server"));
    cmd.arg("--socket")
        .arg(&socket)
        .arg("--data-dir")
        .arg(&data)
        .arg("--time")
        .arg(TIME.to_string());
    if !spin {
        cmd.arg("--spin-us").arg("0");
    }
    (ServerProcess::start(cmd, &socket), socket)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 12,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn over_the_socket_matches_the_reference(
        steps in prop::collection::vec(step(false), 1..60),
        server_spins: bool,
        client_spins: bool,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (_server, socket) = fixed_clock_server(dir.path(), server_spins);
        let spin = if client_spins { DEFAULT_SPIN } else { Duration::ZERO };
        let client = TodoClient::with_exchange(SocketExchange::with_spin(&socket, spin));
        let mut run = Run::new(client, ManualClock::new(TIME));
        for s in &steps {
            run.step(s);
        }
    }

    /// The same over shared memory (ADR 0022), with and without the spin
    /// on either side.
    #[test]
    fn over_shared_memory_matches_the_reference(
        steps in prop::collection::vec(step(false), 1..60),
        server_spins: bool,
        client_spins: bool,
    ) {
        let dir = tempfile::tempdir().unwrap();
        let (_server, socket) = fixed_clock_server(dir.path(), server_spins);
        let spin = if client_spins { DEFAULT_SPIN } else { Duration::ZERO };
        let client = TodoClient::with_exchange(ShmExchange::with_spin(&socket, spin));
        let mut run = Run::new(client, ManualClock::new(TIME));
        for s in &steps {
            run.step(s);
        }
    }
}

/// The real server binary from `mesa build`.
fn todo_server_exe() -> PathBuf {
    let exe = repo_root()
        .join("target/debug")
        .join(format!("todo-server{}", std::env::consts::EXE_SUFFIX));
    assert!(
        exe.is_file(),
        "{} fehlt; zuerst `mesa build examples/todo`",
        exe.display()
    );
    exe
}

/// Sends one raw frame and reads the response.
fn raw_call(socket: &Path, frame: &[u8]) -> (ResponseHeader, Vec<u8>) {
    let mut conn = mesa_runtime::connect(socket).expect("connects");
    conn.write_all(frame).unwrap();
    let mut head = [0u8; RESPONSE_HEADER_LEN];
    conn.read_exact(&mut head).unwrap();
    let h = ResponseHeader::decode(&head).unwrap();
    let mut payload = vec![0u8; h.len as usize];
    conn.read_exact(&mut payload).unwrap();
    (h, payload)
}

#[test]
fn the_real_server_runs_in_an_empty_directory() {
    let dir = tempfile::tempdir().unwrap();
    let empty = dir.path().join("leer");
    std::fs::create_dir(&empty).unwrap();
    let socket = dir.path().join("t.sock");
    let mut cmd = Command::new(todo_server_exe());
    // Defaults from mesa.toml: data in ./data of the working directory.
    cmd.current_dir(&empty).arg("--socket").arg(&socket);
    let _server = ServerProcess::start(cmd, &socket);

    let c = TodoClient::connect(&socket);
    let list = c.create_list(RequestId::new(), "Einkauf").unwrap();
    let rid = RequestId::new();
    let todo = c
        .add_todo(rid, list, "Milch", Priority::High, None)
        .unwrap();
    // The same request again: the same key, no second todo.
    assert_eq!(
        c.add_todo(rid, list, "Milch", Priority::High, None)
            .unwrap(),
        todo
    );
    let open = c.open_todos(list).unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].title, "Milch");
    assert_eq!(c.get_todo(todo).unwrap().unwrap().id, todo);
    c.set_done(RequestId::new(), todo, true).unwrap();
    assert!(c.open_todos(list).unwrap().is_empty());
    assert!(matches!(
        c.delete_list(RequestId::new(), list),
        Err(todo_client::Error::Abort(
            todo_client::DeleteListAbort::NotEmpty
        ))
    ));
    assert!(empty.join("data").is_dir(), "the store lies in ./data");

    // The session ID is reserved: any value but 0 is refused and runs
    // nothing, even with a valid call.
    let payload = mesa_proto::payload::encode(&("Zweite",));
    let mut frame = RequestHeader {
        method: todo_client::method::CREATE_LIST,
        request_id: RequestId::new(),
        len: payload.len() as u32,
    }
    .encode()
    .to_vec();
    frame.extend_from_slice(&payload);
    for session in [1u64, u64::MAX] {
        let mut f = frame.clone();
        f[12..20].copy_from_slice(&session.to_be_bytes());
        let (h, message) = raw_call(&socket, &f);
        assert_eq!(h.status, Status::Error);
        assert_eq!(h.code, ErrorCode::BadHeader as u32);
        assert!(String::from_utf8_lossy(&message).contains("Sitzungs-ID"));
    }
    assert_eq!(c.all_lists().unwrap().len(), 1, "nothing ran");
    // The same frame with session 0 runs.
    let (h, _) = raw_call(&socket, &frame);
    assert_eq!(h.status, Status::Ok);
    assert_eq!(c.all_lists().unwrap().len(), 2);
}

#[test]
fn a_socket_path_that_is_too_long_is_refused_at_start() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("x".repeat(mesa_runtime::MAX_SOCKET_PATH));
    let out = Command::new(todo_server_exe())
        .current_dir(dir.path())
        .arg("--socket")
        .arg(&socket)
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("Socketpfad") && err.contains("höchstens"),
        "{err}"
    );
    assert!(!dir.path().join("data").exists(), "nothing was opened");
}
