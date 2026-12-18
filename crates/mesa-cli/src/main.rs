//! The `mesa` command line tool: `mesa check`, `mesa explain` and
//! `mesa build`.

mod build;

use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use codespan_reporting::diagnostic as cs;
use codespan_reporting::files::SimpleFiles;
use codespan_reporting::term::termcolor::{ColorChoice, StandardStream};
use codespan_reporting::term::{self, Chars, Config, Styles, StylesWriter};
use mesa_ir::{lir, pir};
use mesa_syntax::{Diagnostic, Severity};
use serde::Deserialize;

pub(crate) const USAGE: &str = "\
Aufruf: mesa <Befehl> [Argumente]

Befehle:
  check <pfad>                    prüft ein Projekt (Verzeichnis mit mesa.toml) oder eine .mesa-Datei
  explain <op> [<pfad>] [--json]  zeigt L-IR und P-IR einer Abfrage oder Transaktion
                                  (mit --json nur die L-IR); <pfad> ist standardmäßig
                                  das aktuelle Verzeichnis
  build [<pfad>] [--release]      erzeugt Server, Client und api.json unter
                                  target/mesa/<name>/ (im aktuellen Verzeichnis)
                                  und übersetzt sie

Optionen:
  -h, --help                      zeigt diese Hilfe
  -V, --version                   zeigt die Version";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args
        .iter()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .as_slice()
    {
        ["check", path] => check(Path::new(path)),
        ["explain", rest @ ..] => explain(rest),
        ["build", rest @ ..] => build::build(rest),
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

/// A project to check: its name and its source files.
pub(crate) struct Project {
    pub(crate) name: String,
    sources: Vec<SourceFile>,
}

struct SourceFile {
    /// The name as listed in `mesa.toml` (or the file name of a single file).
    name: String,
    /// The path shown in diagnostics.
    display: String,
    path: PathBuf,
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
            .map(|s| SourceFile {
                name: s.clone(),
                display: format!("{base}/{s}"),
                path: path.join(s),
            })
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
        let file_name = path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        Ok(Project {
            name,
            sources: vec![SourceFile {
                name: file_name,
                display: path.to_string_lossy().into_owned(),
                path: path.to_path_buf(),
            }],
        })
    } else {
        Err(format!(
            "{} ist weder ein Verzeichnis mit mesa.toml noch eine .mesa-Datei",
            path.display()
        ))
    }
}

/// Parses, checks and lowers a project. On failure the diagnostics are
/// printed and the exit code is returned.
pub(crate) fn compile(path: &Path) -> Result<(Project, lir::Module), ExitCode> {
    let project = match load_project(path) {
        Ok(p) => p,
        Err(msg) => {
            eprintln!("fehler: {msg}");
            return Err(ExitCode::from(2));
        }
    };

    let mut files = SimpleFiles::new();
    let mut parsed = Vec::new();
    let mut diags = Vec::new();
    for source in &project.sources {
        let text = match std::fs::read_to_string(&source.path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("fehler: {} lässt sich nicht lesen: {e}", source.display);
                return Err(ExitCode::from(2));
            }
        };
        let id = files.add(source.display.clone(), text);
        match mesa_syntax::parse(id, files.get(id).expect("just added").source()) {
            Ok(file) => parsed.push(file),
            Err(d) => diags.push(d),
        }
    }

    if diags.is_empty() {
        match mesa_check::check(parsed) {
            Ok(program) => {
                let sources: Vec<mesa_check::Source<'_>> = project
                    .sources
                    .iter()
                    .enumerate()
                    .map(|(id, s)| mesa_check::Source {
                        name: &s.name,
                        text: files.get(id).expect("added above").source(),
                    })
                    .collect();
                let module = mesa_check::lower(&program, &project.name, &sources);
                // Warnings do not stop the build (ADR 0020).
                if !program.warnings.is_empty() {
                    emit(&files, &program.warnings);
                    let n = program.warnings.len();
                    let noun = if n == 1 { "Warnung" } else { "Warnungen" };
                    eprintln!("mesa check: {n} {noun} in {}", project.name);
                }
                return Ok((project, module));
            }
            Err(d) => diags = d,
        }
    }
    emit(&files, &diags);
    eprintln!("mesa check: {} Fehler in {}", diags.len(), project.name);
    Err(ExitCode::from(1))
}

fn check(path: &Path) -> ExitCode {
    match compile(path) {
        Ok((project, module)) => {
            let queries = module
                .ops
                .iter()
                .filter(|o| matches!(o, lir::Op::Query(_)))
                .count();
            println!(
                "ok: {} – {} Tabellen, {} Abfragen, {} Transaktionen",
                project.name,
                module.schema.tables.len(),
                queries,
                module.ops.len() - queries
            );
            ExitCode::SUCCESS
        }
        Err(code) => code,
    }
}

/// `mesa explain <op> [<pfad>] [--json]`: the L-IR and the P-IR of one
/// operation; with `--json` the L-IR only (its JSON form is the boundary).
fn explain(args: &[&str]) -> ExitCode {
    let json = args.contains(&"--json");
    let rest: Vec<&str> = args.iter().copied().filter(|a| *a != "--json").collect();
    let (op, path) = match rest.as_slice() {
        [op] if !op.starts_with('-') => (*op, "."),
        [op, path] if !op.starts_with('-') && !path.starts_with('-') => (*op, *path),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    let (project, module) = match compile(Path::new(path)) {
        Ok(m) => m,
        Err(code) => return code,
    };
    let Some(found) = module.op(op) else {
        let known: Vec<String> = module
            .ops
            .iter()
            .map(|o| format!("`{}`", o.name()))
            .collect();
        eprintln!(
            "fehler: {} hat keine Operation `{op}`; bekannt sind {}",
            project.name,
            known.join(", ")
        );
        return ExitCode::from(2);
    };
    if json {
        print!("{}", found.to_json());
        return ExitCode::SUCCESS;
    }
    let plans = match pir::lower(&module) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("fehler: {e}");
            return ExitCode::from(1);
        }
    };
    print!("{found}");
    if let Some(plan) = plans.plan(op) {
        print!("{plan}");
    }
    ExitCode::SUCCESS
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
    let diagnostic = match d.severity {
        Severity::Error => cs::Diagnostic::error(),
        Severity::Warning => cs::Diagnostic::warning(),
    };
    diagnostic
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
