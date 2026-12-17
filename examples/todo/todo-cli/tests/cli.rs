//! `todo` against the real `todo-server` from `mesa build examples/todo`:
//! every command, the German messages and exit codes, and the replay
//! protection over the command line, also across a restart of the server.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use todo_client::TodoClient;

/// The server binary from `mesa build examples/todo`.
fn todo_server_exe() -> PathBuf {
    let exe = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../target/debug")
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
struct Server {
    child: Child,
}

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
        let mut server = Server { child };
        let start = Instant::now();
        loop {
            if let Ok(Some(status)) = server.child.try_wait() {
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
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Runs `todo --socket <dir>/t.sock <args>`.
fn todo(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_todo"))
        .arg("--socket")
        .arg(dir.join("t.sock"))
        .args(args)
        .stdin(Stdio::null())
        .output()
        .expect("todo runs")
}

/// Runs `todo` and expects success; returns stdout.
fn ok(dir: &Path, args: &[&str]) -> String {
    let out = todo(dir, args);
    assert!(
        out.status.success(),
        "todo {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

/// Runs `todo` and expects failure with `code`; returns stderr.
fn fails(dir: &Path, code: i32, args: &[&str]) -> String {
    let out = todo(dir, args);
    assert_eq!(
        out.status.code(),
        Some(code),
        "todo {args:?}: {}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stderr).unwrap()
}

fn id(stdout: &str) -> String {
    let id = stdout.trim().to_string();
    assert_eq!(id.len(), 16, "eine ID aus 16 Hexziffern: {stdout:?}");
    assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
    id
}

#[test]
fn every_command_works() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let _server = Server::start(d);

    assert_eq!(ok(d, &["lists"]), "Keine Listen.\n");
    let list = id(&ok(d, &["new-list", "Einkauf"]));
    assert_eq!(ok(d, &["lists"]), format!("{list}  Einkauf\n"));

    // <liste> by title or by ID.
    let milk = id(&ok(
        d,
        &[
            "add",
            "Einkauf",
            "Milch",
            "--prio",
            "high",
            "--due",
            "2026-12-24",
        ],
    ));
    let bread = id(&ok(d, &["add", &list, "Brot"]));
    let open = ok(d, &["ls", "Einkauf"]);
    assert_eq!(
        open,
        format!(
            "{milk}  [ ]  hoch     2026-12-24  Milch\n\
             {bread}  [ ]  normal   -           Brot\n"
        )
    );
    assert_eq!(
        ok(d, &["ls", &list, "--urgent"]),
        format!("{milk}  [ ]  hoch     2026-12-24  Milch\n")
    );
    assert_eq!(ok(d, &["ls", &list, "--done"]), "Noch nichts erledigt.\n");

    assert_eq!(ok(d, &["done", &milk]), "");
    assert_eq!(
        ok(d, &["ls", &list, "--done"]),
        format!("{milk}  [x]  hoch     2026-12-24  Milch\n")
    );
    assert_eq!(
        ok(d, &["ls", &list, "--urgent"]),
        "Keine dringenden Aufgaben.\n"
    );
    assert_eq!(ok(d, &["undo", &milk]), "");
    assert_eq!(ok(d, &["rename", &milk, "Hafermilch"]), "");
    assert!(ok(d, &["ls", &list]).contains("Hafermilch"));

    let err = fails(d, 1, &["rm-list", "Einkauf"]);
    assert_eq!(
        err,
        "todo: die Liste ist nicht leer; lösche zuerst ihre Aufgaben\n"
    );
    assert_eq!(ok(d, &["rm", &milk]), "");
    assert_eq!(ok(d, &["rm", &bread]), "");
    assert_eq!(ok(d, &["ls", &list]), "Keine offenen Aufgaben.\n");
    assert_eq!(ok(d, &["rm-list", &list]), "");
    assert_eq!(ok(d, &["lists"]), "Keine Listen.\n");

    // Without arguments and with --help: the usage.
    assert!(ok(d, &[]).starts_with("Aufruf: todo"));
    assert!(ok(d, &["--help"]).contains("rm-list"));
}

#[test]
fn errors_are_german_with_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let _server = Server::start(d);
    let list = id(&ok(d, &["new-list", "Arbeit"]));
    let unknown = "0123456789abcdef";

    let cases: &[(&[&str], &str)] = &[
        (&["new-list", ""], "todo: der Titel darf nicht leer sein\n"),
        (
            &["new-list", "Arbeit"],
            "todo: eine Liste „Arbeit“ gibt es schon\n",
        ),
        (
            &["add", &list, ""],
            "todo: der Titel darf nicht leer sein\n",
        ),
        (
            &["add", unknown, "x"],
            "todo: die Liste 0123456789abcdef gibt es nicht\n",
        ),
        (
            &["add", "Freizeit", "x"],
            "todo: eine Liste „Freizeit“ gibt es nicht\n",
        ),
        (
            &["done", unknown],
            "todo: die Aufgabe 0123456789abcdef gibt es nicht\n",
        ),
        (
            &["undo", unknown],
            "todo: die Aufgabe 0123456789abcdef gibt es nicht\n",
        ),
        (
            &["rename", unknown, "y"],
            "todo: die Aufgabe 0123456789abcdef gibt es nicht\n",
        ),
        (
            &["rm", unknown],
            "todo: die Aufgabe 0123456789abcdef gibt es nicht\n",
        ),
        (
            &["rm-list", unknown],
            "todo: die Liste 0123456789abcdef gibt es nicht\n",
        ),
        (
            &["ls", "Freizeit"],
            "todo: eine Liste „Freizeit“ gibt es nicht\n",
        ),
    ];
    for (args, expected) in cases {
        assert_eq!(&fails(d, 1, args), expected, "{args:?}");
    }
    // Byte limits are checked by the server: 101 × "ä" are 202 bytes.
    let long = "ä".repeat(101);
    let err = fails(d, 1, &["add", &list, &long]);
    assert!(
        err.contains("BadPayload") && err.contains("`title` ist 202 Bytes lang, erlaubt sind 200"),
        "{err}"
    );
    assert_eq!(ok(d, &["ls", &list]), "Keine offenen Aufgaben.\n");

    // Wrong use: exit code 2 with the usage.
    let usage: &[&[&str]] = &[
        &["ls"],
        &["frobnicate"],
        &["add", &list, "x", "--due", "24.12.2026"],
        &["add", &list, "x", "--due", "2026-02-30"],
        &["add", &list, "x", "--prio", "urgent"],
        &["ls", &list, "--done", "--urgent"],
        &["ls", &list, "--prio", "high"],
        &["new-list", "x", "--done"],
        &[
            "lists",
            "--request-id",
            "0190c2a4-7b1e-7c3d-8e5f-0123456789ab",
        ],
        &["new-list", "x", "--request-id", "keine-uuid"],
        &["done", "123"],
        &["lists", "--wie-bitte"],
        &["lists", "--socket"],
    ];
    for args in usage {
        let err = fails(d, 2, args);
        assert!(err.contains("Aufruf: todo"), "{args:?}: {err}");
    }
    assert!(fails(d, 2, &["add", &list, "x", "--due", "2026-02-30"]).contains("kein Datum"));
}

#[test]
fn without_a_server() {
    let dir = tempfile::tempdir().unwrap();
    let err = fails(dir.path(), 1, &["lists"]);
    assert!(
        err.contains("kein Server auf") && err.contains("läuft todo-server?"),
        "{err}"
    );
    let err = fails(dir.path(), 1, &["new-list", "x"]);
    assert!(err.contains("kein Server auf"), "{err}");
}

/// The same request ID twice, with a restart in between: one effect, the
/// same answer. Another call under the same ID is refused.
#[test]
fn a_repetition_has_no_second_effect_also_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();
    let rid = "0190c2a4-7b1e-7c3d-8e5f-0123456789ab";
    let other = "0190c2a4-7b1e-7c3d-8e5f-0123456789ac";
    let (list, milk) = {
        let _server = Server::start(d);
        let list = id(&ok(d, &["--request-id", other, "new-list", "Einkauf"]));
        let milk = id(&ok(d, &["--request-id", rid, "add", "Einkauf", "Milch"]));
        assert_eq!(
            id(&ok(d, &["add", "Einkauf", "Milch", "--request-id", rid])),
            milk
        );
        (list, milk)
    }; // the server is killed here
    let _server = Server::start(d);
    assert_eq!(
        id(&ok(d, &["--request-id", rid, "add", "Einkauf", "Milch"])),
        milk
    );
    assert_eq!(
        id(&ok(d, &["--request-id", other, "new-list", "Einkauf"])),
        list
    );
    let open = ok(d, &["ls", "Einkauf"]);
    assert_eq!(open.lines().count(), 1, "genau eine Aufgabe: {open}");

    let err = fails(d, 1, &["--request-id", rid, "add", "Einkauf", "Hafermilch"]);
    assert_eq!(
        err,
        format!("todo: die Vorgangs-ID {rid} wurde schon für einen anderen Aufruf benutzt\n")
    );
    let err = fails(d, 1, &["--request-id", rid, "rm", &milk]);
    assert!(err.contains("schon für einen anderen Aufruf"), "{err}");
    assert_eq!(ok(d, &["ls", "Einkauf"]).lines().count(), 1);

    // An abort is stored and repeated as well.
    let gone = "0123456789abcdef";
    let abort = "0190c2a4-7b1e-7c3d-8e5f-0000000000aa";
    let first = fails(d, 1, &["--request-id", abort, "rm", gone]);
    assert_eq!(fails(d, 1, &["--request-id", abort, "rm", gone]), first);
}
