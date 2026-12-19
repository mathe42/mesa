//! The performance signal of S6 (MVP concept, sections 9 and 13; ADR 0016).
//!
//! The same data set and the same two queries of the TODO app on four
//! systems:
//!
//! - **Mesa over the socket:** the release `todo-server` from
//!   `mesa build examples/todo --release` as its own process, through the
//!   generated client (the measurement that counts);
//! - **Mesa in the same process:** the server's dispatcher through the
//!   generated client, frames and all, but without a socket; the difference
//!   to the socket is the share of the transport;
//! - **SQLite** in the same process (rusqlite, SQLite compiled in);
//! - **PostgreSQL** over a Unix socket with prepared statements.
//!
//! Every system returns the same [`Row`]s; [`check`] compares them before
//! anything is measured.

pub mod data;
pub mod mesa;
pub mod pg;
pub mod sqlite;
pub mod write;

use std::path::{Path, PathBuf};

/// One row of `get_todo` and `open_todos`: `record TodoRow` of
/// `todo.mesa`, the same on every system. `priority` is the variant number
/// (`low` = 0, `normal` = 1, `high` = 2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub id: u64,
    pub title: String,
    pub done: bool,
    pub priority: u8,
    pub due: Option<i64>,
    pub created: i64,
}

/// The result of `open_todos`: at most [`LIMIT`] rows in index order and
/// whether more matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub rows: Vec<Row>,
    pub truncated: bool,
}

/// The `limit` of `open_todos` in `todo.mesa`.
pub const LIMIT: usize = 500;

/// A system under measurement. Errors are messages; a benchmark stops on
/// the first.
pub trait Backend {
    /// `query get_todo(todo: Id<todos>) -> Option<TodoRow>`
    fn get_todo(&mut self, id: u64) -> Result<Option<Row>, String>;
    /// `query open_todos(list: Id<lists>) -> Seq<TodoRow>`, `limit 500`
    fn open_todos(&mut self, list: u64) -> Result<Page, String>;
    /// The process that serves this connection on the server's side, if it
    /// has one of its own (a PostgreSQL backend): its CPU time counts too
    /// (ADR 0022, E11).
    fn server_pid(&mut self) -> Option<u32> {
        None
    }
}

/// The root of the Mesa repository.
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("benches/ lies in the repository")
        .to_path_buf()
}

/// The release server from `mesa build examples/todo --release`, unless
/// `MESA_BENCH_SERVER` names another.
pub fn server_exe() -> PathBuf {
    match std::env::var_os("MESA_BENCH_SERVER") {
        Some(p) => PathBuf::from(p),
        None => repo_root()
            .join("target/release")
            .join(format!("todo-server{}", std::env::consts::EXE_SUFFIX)),
    }
}

/// A small, fixed pseudo-random generator (SplitMix64): the data set and
/// the order of the keys are the same on every run and every platform.
#[derive(Clone, Debug)]
pub struct SplitMix64(u64);

impl SplitMix64 {
    pub fn new(seed: u64) -> SplitMix64 {
        SplitMix64(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n` (`n` > 0); the tiny bias does not matter here.
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }

    /// Shuffles `items` (Fisher–Yates).
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.below(i as u64 + 1) as usize;
            items.swap(i, j);
        }
    }
}

/// `keys` in a fixed pseudo-random order: a benchmark walks through it,
/// so no single key stays hot in a cache.
pub fn key_order(keys: &[u64], seed: u64) -> Vec<u64> {
    let mut order = keys.to_vec();
    SplitMix64::new(seed).shuffle(&mut order);
    order
}

/// Compares every system with the first on all given keys: `get_todo` on
/// each todo, `open_todos` on each list. Returns the number of compared
/// calls, or the first difference.
pub fn check(
    systems: &mut [(&str, &mut dyn Backend)],
    todos: &[u64],
    lists: &[u64],
) -> Result<usize, String> {
    let Some(((first, reference), rest)) = systems.split_first_mut() else {
        return Ok(0);
    };
    let mut calls = 0;
    for &id in todos {
        let expected = reference.get_todo(id)?;
        if expected.is_none() {
            return Err(format!("{first}: get_todo({id:016x}) findet nichts"));
        }
        for (name, system) in rest.iter_mut() {
            let actual = system.get_todo(id)?;
            if actual != expected {
                return Err(format!(
                    "get_todo({id:016x}): {first} liefert {expected:?}, {name} liefert {actual:?}"
                ));
            }
        }
        calls += 1;
    }
    for &list in lists {
        let expected = reference.open_todos(list)?;
        for (name, system) in rest.iter_mut() {
            let actual = system.open_todos(list)?;
            if actual != expected {
                return Err(format!(
                    "open_todos({list:016x}): {first} liefert {} Zeilen (truncated {}), \
                     {name} liefert {} Zeilen (truncated {}){}",
                    expected.rows.len(),
                    expected.truncated,
                    actual.rows.len(),
                    actual.truncated,
                    first_difference(&expected.rows, &actual.rows)
                ));
            }
        }
        calls += 1;
    }
    Ok(calls)
}

fn first_difference(a: &[Row], b: &[Row]) -> String {
    match a.iter().zip(b).position(|(x, y)| x != y) {
        Some(i) => format!(
            "; erste Abweichung an Stelle {i}: {:?} gegen {:?}",
            a[i], b[i]
        ),
        None => String::new(),
    }
}

/// The CPU time (user and system) the processes `pids` have used so far,
/// in seconds, as the system counts it: under Linux from
/// `/proc/<pid>/stat` (in ticks of 1/100 s, `USER_HZ`), under Windows from
/// `Get-Process` (`TotalProcessorTime`, through PowerShell, which takes a
/// moment). `None` if the system does not tell.
pub fn cpu_seconds(pids: &[u32]) -> Option<f64> {
    if cfg!(windows) {
        let ids: Vec<String> = pids.iter().map(u32::to_string).collect();
        let out = std::process::Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "$t = 0; Get-Process -Id {} | ForEach-Object {{ $t += $_.TotalProcessorTime.TotalSeconds }}; \
                     [string]$t",
                    ids.join(",")
                ),
            ])
            .output()
            .ok()?;
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .replace(',', ".")
            .parse()
            .ok()
    } else {
        let mut ticks = 0u64;
        for pid in pids {
            let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            // The name in parentheses may contain spaces; fields 14 and 15
            // (utime, stime) come after it.
            let rest = &stat[stat.rfind(')')? + 2..];
            let f: Vec<&str> = rest.split(' ').collect();
            ticks += f.get(11)?.parse::<u64>().ok()? + f.get(12)?.parse::<u64>().ok()?;
        }
        Some(ticks as f64 / 100.0)
    }
}

/// The command line of the bench programs: `--name value` pairs and
/// switches without a value.
pub struct Args {
    pairs: Vec<(String, String)>,
    switches: Vec<String>,
}

impl Args {
    /// Reads `--name value` pairs; only names in `known` are allowed.
    pub fn parse(known: &[&str]) -> Result<Args, String> {
        Args::parse_with(known, &[])
    }

    /// Like [`Args::parse`], and the switches in `switches` without a
    /// value ([`Args::has`]).
    pub fn parse_with(known: &[&str], switches: &[&str]) -> Result<Args, String> {
        let mut pairs = Vec::new();
        let mut on = Vec::new();
        let mut it = std::env::args().skip(1);
        while let Some(arg) = it.next() {
            if let Some(s) = arg.strip_prefix("--").filter(|s| switches.contains(s)) {
                on.push(s.to_string());
                continue;
            }
            let name = arg
                .strip_prefix("--")
                .filter(|n| known.contains(n))
                .ok_or_else(|| format!("unbekanntes Argument `{arg}`"))?;
            let value = it
                .next()
                .ok_or_else(|| format!("`{arg}` braucht einen Wert"))?;
            pairs.push((name.to_string(), value));
        }
        Ok(Args {
            pairs,
            switches: on,
        })
    }

    /// Whether the switch `--name` was given.
    pub fn has(&self, name: &str) -> bool {
        self.switches.iter().any(|s| s == name)
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.pairs
            .iter()
            .rev()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// `--size` (default `full`).
    pub fn spec(&self) -> Result<data::Spec, String> {
        let name = self.get("size").unwrap_or("full");
        data::Spec::by_name(name).ok_or_else(|| format!("unbekannte Größe `{name}` (full, tiny)"))
    }

    /// `--dir` (default `target/bench/<size>`).
    pub fn dir(&self, spec: &data::Spec) -> PathBuf {
        self.get("dir")
            .map_or_else(|| spec.default_dir(), PathBuf::from)
    }

    /// `--server` (default [`server_exe`]).
    pub fn server(&self) -> PathBuf {
        self.get("server").map_or_else(server_exe, PathBuf::from)
    }
}

/// The `main` of a bench program: a German message and exit code 1 on
/// error.
pub fn run_main(name: &str, f: impl FnOnce() -> Result<(), String>) -> std::process::ExitCode {
    match f() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{name}: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
