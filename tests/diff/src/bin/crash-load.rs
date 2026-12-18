//! Write load for the manual crash test (examples/todo/README.md): random
//! writes against a running `todo-server` until its connection breaks,
//! recorded in a journal. Each call appends a new round.
//!
//! `crash-load --socket <pfad> --journal <datei> [--threads <n>] [--seconds <n>]`

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use mesa_diff::crash::{Journal, load};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let (Some(socket), Some(journal)) = (value("--socket"), value("--journal")) else {
        eprintln!(
            "Aufruf: crash-load --socket <pfad> --journal <datei> [--threads <n>] [--seconds <n>]"
        );
        return ExitCode::from(2);
    };
    let threads = value("--threads").and_then(|v| v.parse().ok()).unwrap_or(8);
    let seconds = value("--seconds")
        .and_then(|v| v.parse().ok())
        .unwrap_or(120);
    let path = PathBuf::from(journal);
    let mut j = match Journal::read(&path) {
        Ok(j) => j,
        Err(e) => {
            eprintln!("crash-load: {e}");
            return ExitCode::from(1);
        }
    };
    let round = j.next_round();
    eprintln!(
        "crash-load: Runde {round}, {threads} Threads schreiben auf {socket} – jetzt todo-server hart beenden"
    );
    let stop = AtomicBool::new(false);
    let entries = load(
        socket.as_ref(),
        round,
        threads,
        &stop,
        Duration::from_secs(seconds),
    );
    let confirmed = entries.iter().filter(|e| e.response.is_some()).count();
    let open = entries.len() - confirmed;
    j.entries.extend(entries);
    if let Err(e) = j.write(&path) {
        eprintln!("crash-load: {e}");
        return ExitCode::from(1);
    }
    println!(
        "Runde {round}: {confirmed} Vorgänge bestätigt, {open} offen (ohne Antwort); Journal {}",
        path.display()
    );
    ExitCode::SUCCESS
}
