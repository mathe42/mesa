//! The crash test (MVP concept, sections 9 and 13): the real `todo-server`
//! under write load, killed hard (TerminateProcess on Windows, SIGKILL on
//! Unix, both `Child::kill`), restarted, and checked:
//!
//! - the store opens; indexes match their tables, references hold;
//! - no half transactions: the store is exactly the effect of the
//!   requests in `_requests`, every confirmed request is there with its
//!   response;
//! - the `auto` counters and the last time fit the stored requests;
//! - after the restart, every confirmed request repeated gets the same
//!   response byte for byte, an open one that ran its stored response;
//! - a new transaction gets a later time than any before.
//!
//! Several rounds on the same data. The data lies under `target/crash/`;
//! if a check fails, it stays there with the journal for inspection.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mesa_diff::crash::{Journal, call_recorded, check_store, load, ok_payload, replay, seed};
use mesa_diff::repo_root;
use mesa_proto::payload::decode;
use todo_client::{Priority, TodoClient, TodosId, method as m};

const ROUNDS: u32 = 3;
/// Eight writers, so the writer thread commits in groups (ADR 0023).
const THREADS: u32 = 8;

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

/// A `todo-server` process, killed when the guard is dropped, also when a
/// test fails.
struct Server(Child);

impl Server {
    fn start(dir: &Path) -> Server {
        let socket = dir.join("t.sock");
        let child = Command::new(todo_server_exe())
            .arg("--socket")
            .arg(&socket)
            .arg("--data-dir")
            .arg(dir.join("data"))
            .arg("--map-size")
            .arg("64MiB")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("todo-server starts");
        let mut server = Server(child);
        let start = Instant::now();
        loop {
            if let Ok(Some(status)) = server.0.try_wait() {
                panic!("todo-server endete beim Start: {status}");
            }
            if TodoClient::connect(&socket).all_lists().is_ok() {
                return server;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "todo-server lauscht nach 20 s nicht"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Kills the process hard and waits until it is gone.
    fn kill(mut self) {
        self.0.kill().expect("the server can be killed");
        self.0.wait().expect("the server ends");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The working directory under `target/crash/`, removed only on success.
struct Workdir {
    path: PathBuf,
    passed: bool,
}

impl Drop for Workdir {
    fn drop(&mut self) {
        if self.passed {
            let _ = std::fs::remove_dir_all(&self.path);
        } else {
            eprintln!(
                "Absturztest: Daten und Journal bleiben in {}",
                self.path.display()
            );
        }
    }
}

#[test]
fn a_hard_kill_under_write_load_leaves_no_half_state() {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .subsec_nanos();
    let mut work = Workdir {
        path: repo_root()
            .join("target/crash")
            .join(format!("auto-{}-{nanos}", std::process::id())),
        passed: false,
    };
    std::fs::create_dir_all(&work.path).unwrap();
    let dir = work.path.clone();
    let socket = dir.join("t.sock");
    let journal_path = dir.join("journal.txt");
    let mut journal = Journal::default();
    let mut rng = seed(0, 99);

    for round in 0..ROUNDS {
        let server = Server::start(&dir);
        let stop = AtomicBool::new(false);
        // The load runs until the kill breaks every connection.
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let delay = Duration::from_millis(300 + rng % 700);
        let entries = std::thread::scope(|s| {
            let worker = s.spawn(|| load(&socket, round, THREADS, &stop, Duration::from_secs(60)));
            std::thread::sleep(delay);
            server.kill();
            // A thread that was between two calls ends at its next one.
            stop.store(true, Ordering::SeqCst);
            worker.join().expect("the load")
        });
        let confirmed = entries.iter().filter(|e| e.response.is_some()).count();
        let open = entries.len() - confirmed;
        journal.entries.extend(entries);
        journal.write(&journal_path).unwrap();
        assert!(confirmed > 0, "Runde {round}: nichts wurde bestätigt");

        // With the server stopped: the invariants of the store.
        let report = check_store(&dir.join("data"), &journal)
            .unwrap_or_else(|e| panic!("Runde {round}: {e}"));
        let ran = journal
            .entries
            .iter()
            .filter(|e| e.round == round && report.stored_open.contains_key(&e.request_id()))
            .count();
        eprintln!(
            "Absturztest Runde {round}: nach {delay:?} beendet; {confirmed} bestätigt, {open} offen, \
             davon {ran} übernommen ohne Antwort; {} Listen, {} Aufgaben",
            report.lists, report.todos
        );

        // Restarted: every request again, then a new transaction.
        let server = Server::start(&dir);
        replay(&socket, &journal, &report.stored_open)
            .unwrap_or_else(|e| panic!("Runde {round}: {e}"));
        // A new list and todo, recorded like the load so the next check
        // knows their entries in `_requests`.
        let outside = THREADS + 100;
        let title = format!("nach Runde {round}");
        let list = call_recorded(&socket, round, outside, m::CREATE_LIST, &(title,)).unwrap();
        let list_id: u64 = decode(&ok_payload(list.response.as_ref().unwrap()).unwrap()).unwrap();
        let args = (list_id, "neu", Priority::Normal, None::<i64>);
        let todo = call_recorded(&socket, round, outside, m::ADD_TODO, &args).unwrap();
        let todo_id: u64 = decode(&ok_payload(todo.response.as_ref().unwrap()).unwrap()).unwrap();
        journal.entries.extend([list, todo]);
        journal.write(&journal_path).unwrap();
        let created = TodoClient::connect(&socket)
            .get_todo(TodosId(todo_id))
            .unwrap()
            .unwrap()
            .created;
        assert!(
            report.last_time.is_none_or(|last| created > last),
            "Runde {round}: die Zeit springt nach dem Neustart zurück"
        );
        server.kill();
    }
    work.passed = true;
}
