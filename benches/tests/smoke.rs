//! The bench harness on the tiny data set (ADR 0016): Mesa over the socket,
//! Mesa in the same process and SQLite return the same rows for every key,
//! and the check finds a difference. PostgreSQL is compared by
//! `bench-check --pg`, which CI and `run.sh` call explicitly.

use std::path::PathBuf;

use mesa_bench::data::{self, Prepared, TINY};
use mesa_bench::mesa::{self, ServerProcess};
use mesa_bench::sqlite::Sqlite;
use mesa_bench::{Backend, LIMIT, Page, Row, check, repo_root};

/// The server of the profile these tests are built in (`cargo test` in the
/// repository root builds the debug one).
fn server() -> PathBuf {
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    repo_root()
        .join("target")
        .join(profile)
        .join(format!("todo-server{}", std::env::consts::EXE_SUFFIX))
}

fn prepared() -> (tempfile::TempDir, Prepared) {
    let dir = tempfile::tempdir().unwrap();
    let data = data::prepare(&dir.path().join("tiny"), TINY).unwrap();
    (dir, data)
}

#[test]
fn all_systems_return_the_same_rows() {
    let (_dir, data) = prepared();
    assert_eq!(data.keys.todos.len(), TINY.todos());
    assert_eq!(data.keys.small.len(), TINY.small_lists);
    assert_eq!(data.keys.large.len(), TINY.large_lists);

    let server = ServerProcess::start(&server(), &data).unwrap();
    let mut socket = mesa::over_socket(server.socket());
    let dispatcher = mesa::open_in_process(&data).unwrap();
    let mut inproc = mesa::in_process(&dispatcher);
    let mut lite = Sqlite::open(&data.sqlite_path()).unwrap();

    // The shape the benchmark relies on.
    let small = socket.open_todos(data.keys.small[0]).unwrap();
    assert_eq!(small.rows.len(), TINY.small_size - TINY.small_size / 4);
    assert!(!small.truncated);
    let large = socket.open_todos(data.keys.large[0]).unwrap();
    assert_eq!(large.rows.len(), LIMIT);
    assert!(large.truncated);
    assert!(large.rows.windows(2).all(|w| w[0].created < w[1].created));

    let lists: Vec<u64> = data
        .keys
        .small
        .iter()
        .chain(&data.keys.large)
        .copied()
        .collect();
    let mut systems: Vec<(&str, &mut dyn Backend)> = vec![
        ("Mesa (Socket)", &mut socket),
        ("Mesa (im Prozess)", &mut inproc),
        ("SQLite", &mut lite),
    ];
    let calls = check(&mut systems, &data.keys.todos, &lists).unwrap();
    assert_eq!(calls, data.keys.todos.len() + lists.len());
    // A key nobody has.
    for (_, s) in &mut systems {
        assert_eq!(s.get_todo(0x1234).unwrap(), None);
        assert_eq!(s.open_todos(0x1234).unwrap().rows, vec![]);
    }
}

#[test]
fn preparing_again_keeps_the_data() {
    let (dir, data) = prepared();
    let again = data::prepare(&dir.path().join("tiny"), TINY).unwrap();
    assert_eq!(again.keys.todos, data.keys.todos);
    assert_eq!(again.rows().unwrap(), data.rows().unwrap());
}

/// SQLite with one title changed.
struct Tampered(Sqlite);

impl Backend for Tampered {
    fn get_todo(&mut self, id: u64) -> Result<Option<Row>, String> {
        let mut r = self.0.get_todo(id)?;
        if let Some(r) = r.as_mut() {
            r.title.push('x');
        }
        Ok(r)
    }

    fn open_todos(&mut self, list: u64) -> Result<Page, String> {
        self.0.open_todos(list)
    }
}

#[test]
fn the_check_finds_a_difference() {
    let (_dir, data) = prepared();
    let mut lite = Sqlite::open(&data.sqlite_path()).unwrap();
    let mut tampered = Tampered(Sqlite::open(&data.sqlite_path()).unwrap());
    let mut systems: Vec<(&str, &mut dyn Backend)> =
        vec![("SQLite", &mut lite), ("verändert", &mut tampered)];
    let e = check(&mut systems, &data.keys.todos[..1], &[]).unwrap_err();
    assert!(e.contains("verändert"), "{e}");
}

/// `bench-stages` runs every series on the tiny data set (ADR 0017).
#[test]
fn every_stage_runs() {
    let (_dir, data) = prepared();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_bench-stages"))
        .args(["--size", "tiny", "--calls", "20", "--dir"])
        .arg(data.mesa_dir().parent().unwrap())
        .arg("--server")
        .arg(server())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    for series in [
        "direkt_get_todo",
        "direkt_open_todos_gross",
        "leer_im_prozess",
        "im_prozess_open_todos_klein",
        "server_get_todo",
        "verbindung_open_todos_gross",
        "leer_socket",
        "leer_socket_nospin",
    ] {
        assert!(stdout.contains(&format!("{series}\t20\t")), "{stdout}");
    }
}

/// `bench-compare` reads both sides and checks the criteria of O1.
#[test]
fn compare_reads_both_sides() {
    let dir = tempfile::tempdir().unwrap();
    let side = |name: &str, lines: &str| {
        let run = dir.path().join(name).join("run1");
        std::fs::create_dir_all(&run).unwrap();
        std::fs::write(
            run.join("load.tsv"),
            format!("system\tcase\tclients\tcalls\tseconds\tcalls_per_s\tp50_us\tp99_us\n{lines}"),
        )
        .unwrap();
    };
    side("a", "mesa_socket\tget_todo\t1\t100\t1\t100\t20.00\t40.00\n");
    side(
        "b",
        "mesa_socket\tget_todo\t1\t500\t1\t500\t3.00\t9.00\t6.00\n\
         mesa_socket_nospin\tget_todo\t1\t110\t1\t110\t17.00\t30.00\t20.00\n",
    );
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_bench-compare"))
        .arg("--dir")
        .arg(dir.path())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{stdout}");
    assert!(
        stdout.contains("| get_todo | 1 | mesa_socket | 100 | 500 | 5.00 |"),
        "{stdout}"
    );
    assert!(
        stdout.contains("17.6 % der blockierenden Variante"),
        "{stdout}"
    );
    assert!(
        stdout.contains("neu / alt = 0.85, verlangt ≤ 0.90: **erfüllt**"),
        "{stdout}"
    );
}
