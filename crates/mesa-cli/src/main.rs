//! The `mesa` command line tool. In S1 it offers `mesa check`.

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use codespan_reporting::diagnostic as cs;
use codespan_reporting::files::SimpleFiles;
use codespan_reporting::term::termcolor::{ColorChoice, StandardStream};
use codespan_reporting::term::{self, Chars, Config, Styles, StylesWriter};
use mesa_syntax::Diagnostic;
use serde::Deserialize;

const USAGE: &str = "\
Aufruf: mesa <Befehl> [Argumente]

Befehle:
  check <pfad>   prüft ein Projekt (Verzeichnis mit mesa.toml) oder eine .mesa-Datei

Optionen:
  -h, --help     zeigt diese Hilfe
  -V, --version  zeigt die Version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["check", path] => check(Path::new(path)),
        ["-h" | "--help"] => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        ["-V" | "--version"] => {
            println!("mesa {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

#[derive(Deserialize)]
struct Manifest {
    project: ProjectSection,
}

#[derive(Deserialize)]
struct ProjectSection {
    name: String,
    sources: Vec<String>,
}

/// A project to check: its name and its source files with display names.
struct Project {
    name: String,
    sources: Vec<(String, PathBuf)>,
}

fn load_project(path: &Path) -> Result<Project, String> {
    if path.is_dir() {
        let manifest_path = path.join("mesa.toml");
        let text = std::fs::read_to_string(&manifest_path)
            .map_err(|e| format!("{} lässt sich nicht lesen: {e}", manifest_path.display()))?;
        let manifest: Manifest = toml::from_str(&text)
            .map_err(|e| format!("{} ist ungültig: {e}", manifest_path.display()))?;
        if manifest.project.sources.is_empty() {
            return Err(format!("{}: `sources` ist leer", manifest_path.display()));
        }
        let base = path.to_string_lossy();
        let base = base.trim_end_matches(['/', '\\']);
        let sources = manifest
            .project
            .sources
            .iter()
            .map(|s| (format!("{base}/{s}"), path.join(s)))
            .collect();
        Ok(Project {
            name: manifest.project.name,
            sources,
        })
    } else if path.extension().is_some_and(|e| e == "mesa") {
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Project {
            name,
            sources: vec![(path.to_string_lossy().into_owned(), path.to_path_buf())],
        })
    } else {
        Err(format!(
            "{} ist weder ein Verzeichnis mit mesa.toml noch eine .mesa-Datei",
            path.display()
        ))
    }
}

fn check(path: &Path) -> ExitCode {
    let project = match load_project(path) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("fehler: {msg}");
            return ExitCode::from(2);
        }
    };

    let mut files = SimpleFiles::new();
    let mut parsed = Vec::new();
    let mut diags = Vec::new();
    for (display, file_path) in &project.sources {
        let text = match std::fs::read_to_string(file_path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("fehler: {display} lässt sich nicht lesen: {e}");
                return ExitCode::from(2);
            }
        };
        let id = files.add(display.clone(), text);
        match mesa_syntax::parse(id, files.get(id).expect("just added").source()) {
            Ok(file) => parsed.push(file),
            Err(d) => diags.push(d),
        }
    }

    let program = if diags.is_empty() {
        match mesa_check::check(parsed) {
            Ok(p) => Some(p),
            Err(d) => {
                diags = d;
                None
            }
        }
    } else {
        None
    };

    match program {
        Some(p) => {
            println!(
                "ok: {} – {} Tabellen, {} Abfragen, {} Transaktionen",
                project.name,
                p.schema.tables.len(),
                p.queries().count(),
                p.txns().count()
            );
            ExitCode::SUCCESS
        }
        None => {
            emit(&files, &diags);
            eprintln!("mesa check: {} Fehler in {}", diags.len(), project.name);
            ExitCode::from(1)
        }
    }
}

fn to_codespan(d: &Diagnostic) -> cs::Diagnostic<usize> {
    let mut labels = vec![
        cs::Label::primary(d.primary.span.file, d.primary.span.range())
            .with_message(&d.primary.message),
    ];
    labels.extend(
        d.secondary
            .iter()
            .map(|l| cs::Label::secondary(l.span.file, l.span.range()).with_message(&l.message)),
    );
    cs::Diagnostic::error()
        .with_code(d.code.to_string())
        .with_message(&d.message)
        .with_labels(labels)
        .with_notes(vec![format!("hinweis: {}", d.hint)])
}

fn emit(files: &SimpleFiles<String, String>, diags: &[Diagnostic]) {
    let config = Config {
        chars: Chars::ascii(),
        ..Config::default()
    };
    if std::io::stderr().is_terminal() {
        let stream = StandardStream::stderr(ColorChoice::Auto);
        let styles = Styles::default();
        let mut writer = StylesWriter::new(stream.lock(), &styles);
        for d in diags {
            term::emit_to_write_style(&mut writer, &config, files, &to_codespan(d))
                .expect("diagnostic spans lie within their files");
        }
    } else {
        let mut out = String::new();
        for d in diags {
            term::emit_to_string(&mut out, &config, files, &to_codespan(d))
                .expect("diagnostic spans lie within their files");
        }
        eprint!("{out}");
    }
}
