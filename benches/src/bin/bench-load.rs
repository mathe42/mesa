//! Throughput and latency percentiles with several clients (ADR 0016).
//!
//! For each system, case and number of clients: every client is a thread
//! with its own connection (SQLite: its own connection in this process;
//! Mesa in the same process: its own client on a shared dispatcher). All
//! clients call as fast as they can, first `--warmup` seconds without
//! counting, then `--secs` seconds counted. Each call is timed; the
//! percentiles come from a histogram with buckets 1 % wide.
//!
//! `postgres_keyed` runs the statements of the `pgbench` scripts (the key
//! by its number in `bench_keys_*`) through the Rust client, for the
//! cross-check with libpq.
//!
//! `mesa_socket_nospin` is Mesa over the socket without the spin before
//! blocking, on client and server (`--spin-us 0`; ADR 0017). `mesa_shm`
//! is Mesa over shared memory next to the socket, `mesa_shm_nospin` the
//! same without the spin, every wait through the bell, `mesa_shm_200`
//! with a client that spins 200 µs instead of 50 (feature `shm`,
//! ADR 0022). Each socket system gets its own server process, started
//! before its measurements and stopped after them.
//!
//! The CPU time of a measurement is that of this process and, over the
//! socket, of the server process, from the system ([`cpu_seconds`]), taken
//! while the clients wait before and after the counted seconds. For
//! PostgreSQL the backends of the connections count too, where this
//! process can see them (same machine or container; ADR 0022, E11);
//! otherwise the column holds only the client.
//!
//! Prints one tab-separated line per measurement:
//! `system case clients calls seconds calls_per_s p50_us p99_us cpu_us_per_call`.
//!
//! `bench-load [--size full|tiny] [--dir <pfad>] [--server <exe>]
//!  [--pg <conninfo>] [--systems a,b] [--cases a,b] [--clients 1,4,8]
//!  [--warmup 5] [--secs 10]`

use std::path::Path;
use std::sync::Barrier;
use std::time::{Duration, Instant};

use mesa_bench::data::Prepared;
use mesa_bench::mesa::{self, ServerProcess};
use mesa_bench::sqlite::Sqlite;
use mesa_bench::{Args, Backend, cpu_seconds, key_order, pg, run_main};
use mesa_runtime::Dispatcher;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Case {
    GetTodo,
    OpenSmall,
    OpenLarge,
}

impl Case {
    fn parse(s: &str) -> Result<Case, String> {
        match s {
            "get_todo" => Ok(Case::GetTodo),
            "open_todos_klein" => Ok(Case::OpenSmall),
            "open_todos_gross" => Ok(Case::OpenLarge),
            _ => Err(format!("unbekannter Fall `{s}`")),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Case::GetTodo => "get_todo",
            Case::OpenSmall => "open_todos_klein",
            Case::OpenLarge => "open_todos_gross",
        }
    }

    fn keys(self, data: &Prepared) -> &[u64] {
        match self {
            Case::GetTodo => &data.keys.todos,
            Case::OpenSmall => &data.keys.small,
            Case::OpenLarge => &data.keys.large,
        }
    }

    /// The table of numbered keys in PostgreSQL for `open_todos`.
    fn key_table(self) -> &'static str {
        match self {
            Case::OpenLarge => "large",
            _ => "small",
        }
    }

    fn call(self, system: &mut dyn Backend, key: u64) -> Result<(), String> {
        match self {
            Case::GetTodo => {
                std::hint::black_box(system.get_todo(key)?);
            }
            Case::OpenSmall | Case::OpenLarge => {
                std::hint::black_box(system.open_todos(key)?);
            }
        }
        Ok(())
    }
}

/// What a client thread connects to.
struct Targets<'a> {
    socket: Option<&'a Path>,
    dispatcher: &'a Dispatcher<todo_server::Server>,
    sqlite: &'a Path,
    pg: Option<&'a str>,
}

impl Targets<'_> {
    fn connect(&self, system: &str, case: Case) -> Result<Box<dyn Backend>, String> {
        let pg = || {
            self.pg
                .ok_or_else(|| format!("`{system}` braucht --pg <conninfo>"))
        };
        let socket = || {
            self.socket
                .ok_or_else(|| format!("`{system}` hat keinen Server"))
        };
        Ok(match system {
            "mesa_socket" => Box::new(mesa::over_socket(socket()?)),
            #[cfg(feature = "spin")]
            "mesa_socket_nospin" => Box::new(mesa::over_socket_blocking(socket()?)),
            "mesa_inproc" => Box::new(mesa::in_process(self.dispatcher)),
            #[cfg(feature = "shm")]
            "mesa_shm" => Box::new(mesa::over_shm(socket()?)),
            #[cfg(feature = "shm")]
            "mesa_shm_nospin" => Box::new(mesa::over_shm_blocking(socket()?)),
            #[cfg(feature = "shm")]
            "mesa_shm_200" => Box::new(mesa::over_shm_spinning(
                socket()?,
                Duration::from_micros(200),
            )),
            "sqlite" => Box::new(Sqlite::open(self.sqlite)?),
            "postgres" => Box::new(pg::Pg::connect(pg()?)?),
            "postgres_keyed" => Box::new(pg::PgKeyed::connect(pg()?, case.key_table())?),
            _ => return Err(format!("unbekanntes System `{system}`")),
        })
    }
}

/// Latencies in buckets 1 % wide: bucket `i` holds `1.01^i` ns up to the
/// next.
struct Histogram {
    counts: Vec<u64>,
}

const BUCKETS: usize = 2600; // 1.01^2600 ns is far beyond any call

impl Histogram {
    fn new() -> Histogram {
        Histogram {
            counts: vec![0; BUCKETS],
        }
    }

    fn record(&mut self, d: Duration) {
        let ns = d.as_nanos().max(1) as f64;
        let i = (ns.ln() / 1.01f64.ln()) as usize;
        self.counts[i.min(BUCKETS - 1)] += 1;
    }

    fn merge(&mut self, other: &Histogram) {
        for (a, b) in self.counts.iter_mut().zip(&other.counts) {
            *a += b;
        }
    }

    fn total(&self) -> u64 {
        self.counts.iter().sum()
    }

    /// The upper bound of the bucket holding the `q` quantile, in µs.
    fn quantile_us(&self, q: f64) -> f64 {
        let target = (self.total() as f64 * q).ceil().max(1.0) as u64;
        let mut seen = 0;
        for (i, &c) in self.counts.iter().enumerate() {
            seen += c;
            if seen >= target {
                return 1.01f64.powi(i as i32 + 1) / 1000.0;
            }
        }
        f64::NAN
    }
}

struct Settings {
    warmup: Duration,
    secs: Duration,
}

/// One measurement: `clients` threads on `system` with `case`. Returns
/// the latencies, the counted seconds and the CPU seconds of `pids` in
/// that time (NaN if unknown).
fn measure(
    targets: &Targets,
    data: &Prepared,
    system: &str,
    case: Case,
    clients: usize,
    settings: &Settings,
    pids: &[u32],
) -> Result<(Histogram, f64, f64), String> {
    let keys: Vec<u64> = if system == "postgres_keyed" {
        (1..=case.keys(data).len() as u64).collect()
    } else {
        case.keys(data).to_vec()
    };
    let barrier = Barrier::new(clients);
    // The clients and this thread: after the warm-up, the CPU time is
    // taken while the clients wait; then they count; after counting it is
    // taken again before they disconnect (a PostgreSQL backend ends with
    // its connection).
    let warm = Barrier::new(clients + 1);
    let go = Barrier::new(clients + 1);
    let counted = Barrier::new(clients + 1);
    let leave = Barrier::new(clients + 1);
    let backends = std::sync::Mutex::new(Vec::new());
    let mut cpu_before = f64::NAN;
    let mut cpu_after = f64::NAN;
    let results: Vec<Result<(Histogram, f64), String>> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..clients)
            .map(|c| {
                let (barrier, warm, go) = (&barrier, &warm, &go);
                let (counted, leave, backends) = (&counted, &leave, &backends);
                let keys = &keys;
                s.spawn(move || -> Result<(Histogram, f64), String> {
                    let connected = targets.connect(system, case).map(|mut b| {
                        if let Some(pid) = b.server_pid() {
                            backends.lock().unwrap().push(pid);
                        }
                        b
                    });
                    barrier.wait();
                    let order = key_order(keys, 0xC11E_0000 + c as u64);
                    let mut i = 0;
                    // Every client passes both barriers, also after an
                    // error, so that nobody waits forever.
                    let warmed = connected.and_then(|mut backend| {
                        let warm_until = Instant::now() + settings.warmup;
                        while Instant::now() < warm_until {
                            case.call(backend.as_mut(), order[i])?;
                            i = (i + 1) % order.len();
                        }
                        Ok(backend)
                    });
                    warm.wait();
                    go.wait();
                    let result = warmed.and_then(|mut backend| {
                        let mut hist = Histogram::new();
                        let start = Instant::now();
                        let until = start + settings.secs;
                        loop {
                            let t = Instant::now();
                            if t >= until {
                                break;
                            }
                            case.call(backend.as_mut(), order[i])?;
                            hist.record(t.elapsed());
                            i = (i + 1) % order.len();
                        }
                        Ok((hist, start.elapsed().as_secs_f64(), backend))
                    });
                    counted.wait();
                    leave.wait();
                    result.map(|(hist, secs, _backend)| (hist, secs))
                })
            })
            .collect();
        warm.wait();
        let mut all_pids = pids.to_vec();
        // Only backends this process can see; others would make the sum
        // unknown.
        all_pids.extend(
            backends
                .lock()
                .unwrap()
                .iter()
                .filter(|&&pid| cpu_seconds(&[pid]).is_some()),
        );
        cpu_before = cpu_seconds(&all_pids).unwrap_or(f64::NAN);
        go.wait();
        counted.wait();
        cpu_after = cpu_seconds(&all_pids).unwrap_or(f64::NAN);
        leave.wait();
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err("ein Client ist abgestürzt".into()))
            })
            .collect()
    });
    let cpu = cpu_after - cpu_before;
    let mut all = Histogram::new();
    let mut secs: f64 = 0.0;
    for r in results {
        let (h, s) = r?;
        all.merge(&h);
        secs = secs.max(s);
    }
    Ok((all, secs, cpu))
}

/// The server of a socket system: its own process, with the spin of the
/// system.
fn server_for(args: &Args, data: &Prepared, system: &str) -> Result<Option<ServerProcess>, String> {
    Ok(match system {
        "mesa_socket" => Some(ServerProcess::start(&args.server(), data)?),
        #[cfg(feature = "shm")]
        "mesa_shm" | "mesa_shm_200" => Some(ServerProcess::start(&args.server(), data)?),
        #[cfg(feature = "shm")]
        "mesa_shm_nospin" => Some(ServerProcess::start_with(
            &args.server(),
            data,
            &["--spin-us", "0"],
        )?),
        #[cfg(feature = "spin")]
        "mesa_socket_nospin" => Some(ServerProcess::start_with(
            &args.server(),
            data,
            &["--spin-us", "0"],
        )?),
        _ => None,
    })
}

fn list(args: &Args, name: &str, default: &str) -> Vec<String> {
    args.get(name)
        .unwrap_or(default)
        .split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

fn seconds(args: &Args, name: &str, default: u64) -> Result<Duration, String> {
    match args.get(name) {
        None => Ok(Duration::from_secs(default)),
        Some(v) => v
            .parse::<f64>()
            .ok()
            .filter(|s| *s > 0.0)
            .map(Duration::from_secs_f64)
            .ok_or_else(|| format!("`--{name} {v}` ist keine Zeit in Sekunden")),
    }
}

fn main() -> std::process::ExitCode {
    run_main("bench-load", || {
        let args = Args::parse(&[
            "size", "dir", "server", "pg", "systems", "cases", "clients", "warmup", "secs",
        ])?;
        let spec = args.spec()?;
        let data = Prepared::open(&args.dir(&spec), spec)?;
        let mesa_systems = if cfg!(feature = "shm") {
            "mesa_socket,mesa_shm,mesa_inproc,sqlite"
        } else {
            "mesa_socket,mesa_inproc,sqlite"
        };
        let default_systems = if args.get("pg").is_some() {
            format!("{mesa_systems},postgres,postgres_keyed")
        } else {
            mesa_systems.to_string()
        };
        let systems = list(&args, "systems", &default_systems);
        let cases = list(&args, "cases", "get_todo,open_todos_klein,open_todos_gross")
            .iter()
            .map(|c| Case::parse(c))
            .collect::<Result<Vec<_>, _>>()?;
        let clients = list(&args, "clients", "1,4,8")
            .iter()
            .map(|c| {
                c.parse::<usize>()
                    .ok()
                    .filter(|&n| n > 0)
                    .ok_or_else(|| format!("`{c}` ist keine Zahl von Clients"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let settings = Settings {
            warmup: seconds(&args, "warmup", 5)?,
            secs: seconds(&args, "secs", 10)?,
        };

        let dispatcher = mesa::open_in_process(&data)?;
        let sqlite = data.sqlite_path();

        println!(
            "system\tcase\tclients\tcalls\tseconds\tcalls_per_s\tp50_us\tp99_us\tcpu_us_per_call"
        );
        for system in &systems {
            let server = server_for(&args, &data, system)?;
            let mut pids = vec![std::process::id()];
            pids.extend(server.as_ref().map(ServerProcess::pid));
            let targets = Targets {
                socket: server.as_ref().map(ServerProcess::socket),
                dispatcher: &dispatcher,
                sqlite: &sqlite,
                pg: args.get("pg"),
            };
            for &case in &cases {
                for &n in &clients {
                    let (hist, secs, cpu) =
                        measure(&targets, &data, system, case, n, &settings, &pids)?;
                    let calls = hist.total();
                    println!(
                        "{system}\t{}\t{n}\t{calls}\t{secs:.3}\t{:.0}\t{:.2}\t{:.2}\t{:.2}",
                        case.name(),
                        calls as f64 / secs,
                        hist.quantile_us(0.50),
                        hist.quantile_us(0.99),
                        cpu * 1e6 / calls as f64
                    );
                }
            }
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantiles_are_within_one_percent() {
        let mut h = Histogram::new();
        for us in 1..=100u64 {
            h.record(Duration::from_micros(us));
        }
        let p50 = h.quantile_us(0.5);
        let p99 = h.quantile_us(0.99);
        assert!((50.0..=50.0 * 1.0101).contains(&p50), "{p50}");
        assert!((99.0..=99.0 * 1.0101).contains(&p99), "{p99}");
    }
}
