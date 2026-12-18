//! Diagnostic tests: every `tests/fail/<code>-<name>.mesa` must fail with
//! exactly the output in the matching `.expected` file, and its first
//! diagnostic must carry the code from the file name. Every
//! `tests/warn/<code>-<name>.mesa` must pass `mesa check` with exactly the
//! output on stderr in its `.expected` file: the warnings of that code, or
//! nothing (ADR 0020).
//!
//! Set `MESA_BLESS=1` to (re)write the `.expected` files.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use mesa_syntax::diag::codes;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fail_dir() -> PathBuf {
    repo_root().join("tests/fail")
}

fn warn_dir() -> PathBuf {
    repo_root().join("tests/warn")
}

fn mesa(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mesa"))
        .args(args)
        .current_dir(dir)
        .env("NO_COLOR", "1")
        .output()
        .expect("mesa runs")
}

fn cases() -> Vec<PathBuf> {
    cases_in(&fail_dir())
}

fn cases_in(dir: &Path) -> Vec<PathBuf> {
    let mut cases: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("the case directory exists")
        .map(|e| e.expect("readable entry").path())
        .filter(|p| p.extension().is_some_and(|e| e == "mesa"))
        .collect();
    cases.sort();
    cases
}

fn code_of(case: &Path) -> String {
    let stem = case.file_stem().unwrap().to_string_lossy();
    stem.split('-').next().unwrap().to_uppercase()
}

#[test]
fn fail_cases_match_expected_output() {
    let bless = std::env::var_os("MESA_BLESS").is_some();
    let mut failures = Vec::new();
    let cases = cases();
    assert!(!cases.is_empty(), "keine Fehlfälle gefunden");

    for case in &cases {
        let name = case.file_name().unwrap().to_string_lossy().into_owned();
        let out = mesa(&fail_dir(), &["check", &name]);
        let stderr = String::from_utf8(out.stderr).unwrap().replace("\r\n", "\n");
        if out.status.code() != Some(1) {
            failures.push(format!(
                "{name}: Exit-Code {:?} statt 1\n{stderr}",
                out.status.code()
            ));
            continue;
        }
        let first = stderr.lines().next().unwrap_or_default();
        let code = code_of(case);
        if !first.starts_with(&format!("error[{code}]")) {
            failures.push(format!("{name}: erste Diagnose ist nicht {code}: {first}"));
        }
        let expected_path = case.with_extension("expected");
        if bless {
            std::fs::write(&expected_path, &stderr).unwrap();
            continue;
        }
        let expected = std::fs::read_to_string(&expected_path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if expected != stderr {
            failures.push(format!(
                "{name}: Ausgabe weicht ab\n--- erwartet\n{expected}\n--- erhalten\n{stderr}"
            ));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
}

#[test]
fn warn_cases_match_expected_output() {
    let bless = std::env::var_os("MESA_BLESS").is_some();
    let mut failures = Vec::new();
    let cases = cases_in(&warn_dir());
    assert!(!cases.is_empty(), "keine Warnfälle gefunden");
    let (mut warned, mut clean) = (0, 0);

    for case in &cases {
        let name = case.file_name().unwrap().to_string_lossy().into_owned();
        let out = mesa(&warn_dir(), &["check", &name]);
        let stderr = String::from_utf8(out.stderr).unwrap().replace("\r\n", "\n");
        if out.status.code() != Some(0) {
            failures.push(format!(
                "{name}: Exit-Code {:?} statt 0\n{stderr}",
                out.status.code()
            ));
            continue;
        }
        let code = code_of(case);
        let warnings: Vec<&str> = stderr
            .lines()
            .filter(|l| l.starts_with("warning["))
            .collect();
        if warnings.is_empty() {
            clean += 1;
        } else {
            warned += 1;
        }
        if let Some(other) = warnings
            .iter()
            .find(|l| !l.starts_with(&format!("warning[{code}]")))
        {
            failures.push(format!("{name}: Warnung ist nicht {code}: {other}"));
        }
        if stderr.lines().any(|l| l.starts_with("error[")) {
            failures.push(format!("{name}: enthält einen Fehler\n{stderr}"));
        }
        let expected_path = case.with_extension("expected");
        if bless {
            std::fs::write(&expected_path, &stderr).unwrap();
            continue;
        }
        let expected = std::fs::read_to_string(&expected_path)
            .unwrap_or_default()
            .replace("\r\n", "\n");
        if expected != stderr {
            failures.push(format!(
                "{name}: Ausgabe weicht ab\n--- erwartet\n{expected}\n--- erhalten\n{stderr}"
            ));
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n\n"));
    assert!(
        bless || (warned > 0 && clean > 0),
        "Warnfälle brauchen einen Fall mit Warnung und einen ohne"
    );
}

#[test]
fn every_code_has_a_fail_case() {
    let covered: Vec<String> = cases().iter().map(|c| code_of(c)).collect();
    let warned: Vec<String> = cases_in(&warn_dir()).iter().map(|c| code_of(c)).collect();
    let missing: Vec<String> = codes::ALL
        .iter()
        .map(|(code, _)| code)
        .filter(|code| {
            let have = if codes::WARNINGS.contains(code) {
                &warned
            } else {
                &covered
            };
            !have.contains(&code.to_string())
        })
        .map(|code| code.to_string())
        .collect();
    assert!(missing.is_empty(), "ohne Fehl- oder Warnfall: {missing:?}");
}

#[test]
fn todo_example_checks_clean() {
    let out = mesa(&repo_root(), &["check", "examples/todo"]);
    let stdout = String::from_utf8(out.stdout).unwrap();
    let stderr = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(0), "{stderr}");
    assert_eq!(
        stdout.trim_end(),
        "ok: todo – 2 Tabellen, 5 Abfragen, 6 Transaktionen"
    );
    // Without warnings, M2501 included (ADR 0020).
    assert!(stderr.is_empty(), "{stderr}");
}

#[test]
fn usage_errors() {
    let out = mesa(&repo_root(), &["check"]);
    assert_eq!(out.status.code(), Some(2));
    let out = mesa(&repo_root(), &["check", "does-not-exist"]);
    assert_eq!(out.status.code(), Some(2));
}
