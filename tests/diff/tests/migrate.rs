//! The migration from format version 1 (`spec/storage.md`, section 8;
//! ADR 0020) through the real `todo-server --migrate`:
//!
//! - the store written by the state with heed (format version 1) is turned
//!   into format version 2; its content is the same, every index entry
//!   carries the values of its row, a second run has nothing to do;
//! - a running server is never migrated under its feet;
//! - a migration killed at any moment leaves either format version 1
//!   unchanged byte for byte or format version 2 complete, and a new run
//!   finishes it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use mesa_clock::ManualClock;
use mesa_diff::compat::{check_values, dump};
use mesa_diff::{create_store, repo_root};
use mesa_lmdb::{Env, Read};
use todo_client::TodoClient;
use todo_server::{TodosRow, todos_by_list_key};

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

fn migrate_command(dir: &Path) -> Command {
    let mut c = Command::new(todo_server_exe());
    c.arg("--migrate")
        .arg("--socket")
        .arg(dir.join("t.sock"))
        .arg("--data-dir")
        .arg(dir.join("data"))
        .arg("--map-size")
        .arg("64MiB")
        .stdin(Stdio::null());
    c
}

fn migrate(dir: &Path) -> Output {
    migrate_command(dir).output().expect("todo-server runs")
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

fn heed_fixture(dir: &Path) {
    std::fs::create_dir_all(dir.join("data")).unwrap();
    std::fs::copy(
        repo_root().join("tests/diff/fixtures/heed-0.23/data.mdb"),
        dir.join("data/data.mdb"),
    )
    .unwrap();
}

/// Every named database with its entries.
type Content = BTreeMap<String, Vec<(Vec<u8>, Vec<u8>)>>;

/// Everything in the environment.
fn content(data: &Path) -> Content {
    let env = Env::open(data, 64 << 20, 16).unwrap();
    let mut txn = env.read_txn().unwrap();
    let main = txn.open_db(None).unwrap().unwrap();
    let names: Vec<String> = txn
        .iter(main, b"")
        .unwrap()
        .map(|e| String::from_utf8(e.unwrap().0.to_vec()).unwrap())
        .collect();
    let mut out = BTreeMap::new();
    for name in names {
        let db = txn.open_db(Some(&name)).unwrap().unwrap();
        let entries = txn
            .iter(db, b"")
            .unwrap()
            .map(|e| {
                let (k, v) = e.unwrap();
                (k.to_vec(), v.to_vec())
            })
            .collect();
        out.insert(name, entries);
    }
    out
}

fn format_of(content: &Content) -> u32 {
    let (_, v) = content["_catalog"]
        .iter()
        .find(|(k, _)| k == b"format")
        .expect("format");
    u32::from_be_bytes(v[..].try_into().unwrap())
}

#[test]
fn the_server_binary_migrates_the_old_store() {
    let dir = tempfile::tempdir().unwrap();
    heed_fixture(dir.path());
    let expected =
        std::fs::read_to_string(repo_root().join("tests/diff/fixtures/heed-0.23/expected.txt"))
            .unwrap()
            .replace("\r\n", "\n");

    let out = migrate(dir.path());
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("auf Formatversion 2 umgestellt"),
        "{}",
        stderr(&out)
    );
    let out = migrate(dir.path());
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stderr(&out).contains("nichts zu tun"), "{}", stderr(&out));

    let store = create_store(&dir.path().join("data"), ManualClock::new(0));
    assert_eq!(dump(&store), expected);
    check_values(&store).unwrap();
    drop(store);

    // Under a running server nothing happens.
    let socket = dir.path().join("t.sock");
    let mut server = Command::new(todo_server_exe())
        .arg("--socket")
        .arg(&socket)
        .arg("--data-dir")
        .arg(dir.path().join("data"))
        .arg("--map-size")
        .arg("64MiB")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while TodoClient::connect(&socket).all_lists().is_err() {
        assert!(start.elapsed() < Duration::from_secs(20), "kein Server");
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = migrate(dir.path());
    let _ = server.kill();
    let _ = server.wait();
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(
        stderr(&out).contains("antwortet ein Server"),
        "{}",
        stderr(&out)
    );

    // Nothing to migrate where there is no database; none is created.
    let empty = tempfile::tempdir().unwrap();
    let out = migrate(empty.path());
    assert_eq!(out.status.code(), Some(1), "{}", stderr(&out));
    assert!(!empty.path().join("data/data.mdb").exists());
}

/// A store of format version 1 with `n` todos in one list: written as
/// format version 2 without entry values, then the catalog set back.
fn format1_store(data: &Path, n: u64) {
    let mut store = create_store(data, ManualClock::new(0));
    let db = todo_server::Dbs::new(&store);
    store
        .write(|w| -> Result<(), mesa_runtime::TxnError<()>> {
            for i in 0..n {
                let id = (i + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
                let row = TodosRow {
                    list_id: 7,
                    title: format!("Aufgabe {i} – Größe"),
                    done: i % 4 == 0,
                    priority: todo_server::Priority::Normal,
                    due: (i % 3 == 0).then_some(i as i64),
                    created: i as i64,
                };
                w.put_row(&db.todos, id, &row)?;
                w.index_put(&db.todos_by_list, &todos_by_list_key(id, &row), id, &[])?;
            }
            Ok(())
        })
        .unwrap()
        .unwrap();
    drop(store);
    let env = Env::open(data, 64 << 20, 16).unwrap();
    let mut w = env.write_txn().unwrap();
    let catalog = w.open_db(Some("_catalog")).unwrap().unwrap();
    w.put(catalog, b"format", &1u32.to_be_bytes()).unwrap();
    w.put(catalog, b"schema", &todo_server::SCHEMA_DIGEST_FORMAT1)
        .unwrap();
    w.commit().unwrap();
}

#[test]
fn a_killed_migration_leaves_one_format_whole() {
    let base = tempfile::tempdir().unwrap();
    format1_store(&base.path().join("data"), 60_000);
    let before = content(&base.path().join("data"));
    assert_eq!(format_of(&before), 1);
    let original = base.path().join("data/data.mdb");

    // How long a whole run takes, on a copy.
    let probe = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(probe.path().join("data")).unwrap();
    std::fs::copy(&original, probe.path().join("data/data.mdb")).unwrap();
    let start = Instant::now();
    let out = migrate(probe.path());
    let whole = start.elapsed();
    assert!(out.status.success(), "{}", stderr(&out));

    // The kill comes later each round, from at once onwards: at least 12
    // rounds, and on until a kill came after the end of a run. How long a
    // run takes varies a lot with the machine and its disk (a CI runner
    // may need several times the probe), so the delays are not bounded by
    // a fixed multiple of it; after 60 rounds (ten times the probe) the
    // test gives up.
    let (mut old, mut new) = (0, 0);
    let mut round = 0u32;
    while round < 12 || new == 0 {
        assert!(
            round < 60,
            "nach {round} Runden kein vollständiger Lauf: {old} / {new}"
        );
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("data")).unwrap();
        std::fs::copy(&original, dir.path().join("data/data.mdb")).unwrap();
        let mut child = migrate_command(dir.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(whole.mul_f64(f64::from(round) / 6.0));
        let _ = child.kill();
        let _ = child.wait();

        let after = content(&dir.path().join("data"));
        match format_of(&after) {
            1 => {
                assert!(
                    after == before,
                    "Runde {round}: Formatversion 1, aber verändert"
                );
                old += 1;
            }
            2 => {
                let store = create_store(&dir.path().join("data"), ManualClock::new(0));
                check_values(&store).unwrap_or_else(|e| panic!("Runde {round}: {e}"));
                new += 1;
            }
            v => panic!("Runde {round}: Formatversion {v}"),
        }
        // Whatever the kill left, a new run finishes it.
        let out = migrate(dir.path());
        assert!(out.status.success(), "Runde {round}: {}", stderr(&out));
        let store = create_store(&dir.path().join("data"), ManualClock::new(0));
        check_values(&store).unwrap_or_else(|e| panic!("Runde {round}: {e}"));
        round += 1;
    }
    eprintln!(
        "Migration ({} ms), {round} Runden: {old}-mal Formatversion 1 unverändert, \
         {new}-mal Formatversion 2",
        whole.as_millis()
    );
    assert!(old > 0 && new > 0, "nur ein Ausgang: {old} / {new}");
}
