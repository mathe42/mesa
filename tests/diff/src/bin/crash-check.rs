//! Checks after a hard stop of `todo-server` (examples/todo/README.md).
//!
//! - `crash-check --data-dir <pfad> --journal <datei>`: with the server
//!   stopped, the invariants of the store against the journal.
//! - `crash-check --replay --socket <pfad> --journal <datei>`: with the
//!   server restarted, every request of the journal again; a confirmed
//!   one must get the same response byte for byte.

use std::collections::HashMap;
use std::path::Path;
use std::process::ExitCode;

use mesa_diff::crash::{Journal, check_store, replay};

const USAGE: &str = "Aufruf: crash-check --data-dir <pfad> --journal <datei>\n       \
                     crash-check --replay --socket <pfad> --journal <datei>";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let Some(journal) = value("--journal") else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let journal = match Journal::read(Path::new(&journal)) {
        Ok(j) if !j.entries.is_empty() => j,
        Ok(_) => {
            eprintln!("crash-check: das Journal {journal} ist leer");
            return ExitCode::from(1);
        }
        Err(e) => {
            eprintln!("crash-check: {e}");
            return ExitCode::from(1);
        }
    };
    let result = if args.iter().any(|a| a == "--replay") {
        let Some(socket) = value("--socket") else {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        };
        replay(Path::new(&socket), &journal, &HashMap::new()).map(|r| {
            format!(
                "ok: {} bestätigte Vorgänge liefern dieselbe Antwort Byte für Byte, \
                 {} offene wurden gespeichert beantwortet oder jetzt ausgeführt",
                r.confirmed, r.open
            )
        })
    } else {
        let Some(dir) = value("--data-dir") else {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        };
        check_store(Path::new(&dir), &journal).map(|r| {
            format!(
                "ok: {} bestätigt, {} offen (davon {} übernommen); {} Listen, {} Aufgaben. \
                 Indizes passen zu den Tabellen, keine halben Transaktionen, \
                 Zähler und Zeit passen zu _requests.",
                r.confirmed, r.open, r.open_committed, r.lists, r.todos
            )
        })
    };
    match result {
        Ok(text) => {
            println!("{text}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("crash-check: VERLETZT: {e}");
            ExitCode::from(1)
        }
    }
}
