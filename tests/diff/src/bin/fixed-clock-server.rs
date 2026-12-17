//! The generated TODO server with a fixed clock, for the differential test
//! over the socket (ADR 0014, U9). Only `main` differs from `todo-server`:
//! the clock always reads `--time`, so the times of the server are those
//! of the reference interpreter with the same fixed clock.
//!
//! `fixed-clock-server --socket <pfad> --data-dir <pfad> --time <µs>`

use std::process::ExitCode;

use mesa_clock::ManualClock;
use mesa_runtime::{DEFAULT_MAX_REQUEST, ServerConfig};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .unwrap_or_else(|| panic!("{name} fehlt"))
            .clone()
    };
    let config = ServerConfig {
        socket: value("--socket").into(),
        data_dir: value("--data-dir").into(),
        map_size: mesa_diff::MAP_SIZE,
        max_request: DEFAULT_MAX_REQUEST,
    };
    let time: i64 = value("--time").parse().expect("--time in µs");
    match mesa_runtime::run::<todo_server::Server, _>(&config, ManualClock::new(time)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(m) => {
            eprintln!("fixed-clock-server: {m}");
            ExitCode::from(1)
        }
    }
}
