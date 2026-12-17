//! `mesa build examples/todo` end to end, in one test because every step
//! needs the one before (ADR 0014, U11):
//!
//! 1. `mesa build` writes `target/mesa/todo/` and builds it;
//! 2. the generated files match the snapshot in `tests/gen/todo/`
//!    (`MESA_BLESS=1` rewrites it);
//! 3. the differential test in `tests/diff` runs against the generated
//!    server and client.
//!
//! It runs in the repository root, so the generated project shares the
//! workspace target directory.

use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("the repository root exists")
}

/// The generated files under snapshot, relative to `target/mesa/todo/`.
const SNAPSHOT: &[&str] = &[
    "server/src/lib.rs",
    "server/src/main.rs",
    "client/src/lib.rs",
    "api.json",
];

fn check_snapshot(root: &Path) {
    let generated = root.join("target/mesa/todo");
    let snapshot = root.join("tests/gen/todo");
    let bless = std::env::var_os("MESA_BLESS").is_some();
    let mut stale = Vec::new();
    for file in SNAPSHOT {
        let actual = std::fs::read_to_string(generated.join(file)).expect("generated");
        let path = snapshot.join(file);
        if bless {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &actual).unwrap();
            continue;
        }
        let expected = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if expected != actual {
            stale.push(*file);
        }
    }
    assert!(
        stale.is_empty(),
        "das Generat weicht vom Schnappschuss in tests/gen/todo ab: {stale:?}; \
         prüfen und mit MESA_BLESS=1 übernehmen"
    );
}

#[test]
fn build_todo_and_run_the_differential_test() {
    let root = repo_root();
    let out = Command::new(env!("CARGO_BIN_EXE_mesa"))
        .args(["build", "examples/todo"])
        .current_dir(&root)
        .env("NO_COLOR", "1")
        .output()
        .expect("mesa runs");
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "mesa build: {stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.starts_with("ok: todo"), "{stdout}");
    let exe = root
        .join("target/debug")
        .join(format!("todo-server{}", std::env::consts::EXE_SUFFIX));
    assert!(exe.is_file(), "{} fehlt", exe.display());
    check_snapshot(&root);

    // The differential test, in its own workspace next to the generat.
    // Run from its directory: cargo reads `.cargo/config.toml` (the
    // shared target directory) from the working directory.
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(cargo)
        .arg("test")
        .current_dir(root.join("tests/diff"))
        .output()
        .expect("cargo runs");
    assert!(
        out.status.success(),
        "tests/diff ist gescheitert:\n{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    for line in stdout.lines().filter(|l| l.starts_with("test result")) {
        eprintln!("tests/diff: {line}");
    }
}
