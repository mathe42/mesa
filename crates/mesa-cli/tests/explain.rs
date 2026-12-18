//! `mesa explain`: the L-IR of every TODO operation must match
//! `tests/explain/todo.expected`. Set `MESA_BLESS=1` to rewrite it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use mesa_ir::lir;

const OPS: &[&str] = &[
    "all_lists",
    "open_todos",
    "done_todos",
    "urgent_todos",
    "get_todo",
    "create_list",
    "add_todo",
    "set_done",
    "rename_todo",
    "delete_todo",
    "delete_list",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn mesa(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mesa"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("mesa runs")
}

fn stdout(out: &Output) -> String {
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout.clone())
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn explain_matches_expected() {
    let mut text = String::new();
    for op in OPS {
        text.push_str(&stdout(&mesa(
            &repo_root(),
            &["explain", op, "examples/todo"],
        )));
        text.push('\n');
    }
    let path = repo_root().join("tests/explain/todo.expected");
    if std::env::var_os("MESA_BLESS").is_some() {
        std::fs::write(&path, &text).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_default()
        .replace("\r\n", "\n");
    assert!(
        expected == text,
        "--- erwartet\n{expected}\n--- erhalten\n{text}"
    );
}

#[test]
fn explain_json_matches_golden_lir() {
    let golden = std::fs::read_to_string(repo_root().join("tests/lir/todo.lir.json")).unwrap();
    let module = lir::Module::from_json(&golden).expect("golden L-IR loads");
    let dir = repo_root().join("examples/todo");
    for op in OPS {
        let out = stdout(&mesa(&dir, &["explain", op, "--json"]));
        assert_eq!(out, module.op(op).expect("op in golden").to_json(), "{op}");
    }
}

#[test]
fn explain_errors() {
    let out = mesa(&repo_root(), &["explain", "nope", "examples/todo"]);
    assert_eq!(out.status.code(), Some(2));
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.contains("keine Operation `nope`"), "{stderr}");
    assert!(stderr.contains("`open_todos`"), "{stderr}");

    let out = mesa(&repo_root(), &["explain"]);
    assert_eq!(out.status.code(), Some(2));

    let out = mesa(
        &repo_root(),
        &["explain", "get_todo", "tests/fail/m2207-ohne-get.mesa"],
    );
    assert_eq!(out.status.code(), Some(1));
}

/// `explain` shows the warning M2501 on stderr and the plan that fetches
/// each row; with the suggested `include`, no warning and `IndexOnly`
/// (ADR 0020).
#[test]
fn explain_shows_the_covering_index() {
    let dir = repo_root().join("tests/warn");
    let out = mesa(&dir, &["explain", "open_todos", "m2501-abdeckend.mesa"]);
    let plan = stdout(&out);
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert!(stderr.starts_with("warning[M2501]"), "{stderr}");
    assert!(plan.contains("  FetchRow    table=todos\n"), "{plan}");

    let out = mesa(
        &dir,
        &["explain", "open_todos", "m2501-abdeckend-behoben.mesa"],
    );
    let plan = stdout(&out);
    assert!(
        out.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        plan.contains(
            "  IndexOnly   index=todos.by_list  key=[id($list), bool(false)]\n  Entry       [id = rowkey, title = include(0), done = key(1, bool), priority = include(1), due = include(2), created = key(2, timestamp)]\n"
        ),
        "{plan}"
    );
    assert!(!plan.contains("FetchRow"), "{plan}");
}
