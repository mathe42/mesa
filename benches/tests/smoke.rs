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
