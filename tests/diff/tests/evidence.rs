//! Evidence about the generated server that is not about behaviour
//! (ADR 0014):
//!
//! - it interprets nothing: no compiler crate and no parser of a text
//!   format is in its dependency graph;
//! - on Windows, `todo-server.exe` imports no dynamic C runtime
//!   (`vcruntime140.dll`, UCRT), because it is linked with `+crt-static`.

use std::collections::{BTreeSet, HashMap};
use std::process::Command;

use mesa_diff::repo_root;
use serde_json::Value;

/// The Mesa crates the server may depend on: runtime building blocks only;
/// `mesa-lmdb` is the LMDB binding that replaced heed (ADR 0019),
/// `mesa-shm` the shared memory of a connection (ADR 0022). Neither parses
/// nor interprets anything.
const MESA_ALLOWED: &[&str] = &[
    "mesa-runtime",
    "mesa-codec",
    "mesa-clock",
    "mesa-proto",
    "mesa-lmdb",
    "mesa-shm",
];

/// Crates that would mean the server parses, checks, plans or interprets.
const FORBIDDEN: &[&str] = &[
    "mesa-syntax",
    "mesa-check",
    "mesa-ir",
    "mesa-ref",
    "mesa-codegen",
    "mesa-cli",
    "serde_json",
    "toml",
    "codespan-reporting",
];

/// The packages linked into `todo-server`: normal dependencies, without
/// descending into proc-macro crates (they run at compile time only).
fn server_dependencies() -> BTreeSet<String> {
    let manifest = repo_root().join("target/mesa/todo/Cargo.toml");
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let out = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--manifest-path"])
        .arg(&manifest)
        .output()
        .expect("cargo metadata runs");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let meta: Value = serde_json::from_slice(&out.stdout).expect("JSON");
    let mut names = HashMap::new();
    let mut proc_macro = BTreeSet::new();
    let mut root = None;
    for p in meta["packages"].as_array().unwrap() {
        let id = p["id"].as_str().unwrap().to_string();
        let name = p["name"].as_str().unwrap().to_string();
        if name == "todo-server" {
            root = Some(id.clone());
        }
        let is_macro = p["targets"].as_array().unwrap().iter().any(|t| {
            t["kind"]
                .as_array()
                .unwrap()
                .iter()
                .any(|k| k == "proc-macro")
        });
        if is_macro {
            proc_macro.insert(id.clone());
        }
        names.insert(id, name);
    }
    let nodes: HashMap<String, &Value> = meta["resolve"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| (n["id"].as_str().unwrap().to_string(), n))
        .collect();
    let mut seen = BTreeSet::new();
    let mut todo = vec![root.expect("todo-server is a package")];
    while let Some(id) = todo.pop() {
        if !seen.insert(id.clone()) || proc_macro.contains(&id) {
            continue;
        }
        for dep in nodes[&id]["deps"].as_array().unwrap() {
            let normal = dep["dep_kinds"]
                .as_array()
                .unwrap()
                .iter()
                .any(|k| k["kind"].is_null());
            if normal {
                todo.push(dep["pkg"].as_str().unwrap().to_string());
            }
        }
    }
    seen.iter().map(|id| names[id].clone()).collect()
}

#[test]
fn the_server_depends_on_no_compiler_crate() {
    let deps = server_dependencies();
    eprintln!("Abhängigkeiten von todo-server: {deps:?}");
    for forbidden in FORBIDDEN {
        assert!(
            !deps.contains(*forbidden),
            "todo-server hängt von {forbidden} ab"
        );
    }
    for dep in deps.iter().filter(|d| d.starts_with("mesa-")) {
        assert!(
            MESA_ALLOWED.contains(&dep.as_str()),
            "todo-server hängt von {dep} ab, erlaubt sind {MESA_ALLOWED:?}"
        );
    }
    assert!(deps.contains("mesa-runtime"));
}

#[cfg(windows)]
#[test]
fn todo_server_exe_imports_no_c_runtime_dll() {
    use object::Object;

    let exe = repo_root().join("target/debug/todo-server.exe");
    let data = std::fs::read(&exe).expect("todo-server.exe exists after mesa build");
    let file = object::File::parse(&*data).expect("a PE file");
    let dlls: BTreeSet<String> = file
        .imports()
        .expect("an import table")
        .map(|i| {
            let i = i.expect("a readable import");
            String::from_utf8_lossy(i.library()).to_ascii_lowercase()
        })
        .collect();
    eprintln!("Importierte DLLs von todo-server.exe: {dlls:?}");
    for dll in &dlls {
        assert!(
            !(dll.starts_with("vcruntime")
                || dll.starts_with("msvcp")
                || dll.starts_with("ucrtbase")
                || dll.starts_with("api-ms-win-crt-")),
            "todo-server.exe importiert die C-Laufzeit {dll}"
        );
    }
    assert!(dlls.contains("kernel32.dll"), "{dlls:?}");
}
