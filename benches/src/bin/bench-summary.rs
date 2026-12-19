//! Summarizes the raw results of one or more runs as Markdown tables, so
//! no number in the report is copied by hand (ADR 0016):
//!
//! - `--criterion a,b,c`: directories with the estimates of criterion
//!   (`<fall>/<system>/new/estimates.json`, as under `target/criterion`);
//!   per case and system the median of the run medians and their range;
//! - `--load a.tsv,b.tsv`: the output of `bench-load` (and of the
//!   `pgbench` lines in the same format); per system, case and number of
//!   clients the median of the throughputs and their range, and the median
//!   of p50, p99 and, where `bench-load` measured it, of the CPU time per
//!   call (ADR 0017).
//!
//! - `--write a.tsv,b.tsv`: the output of `bench-load --write`; per system,
//!   case and number of clients as `--load`, with the median of
//!   `txns_per_commit`; then the Schreibhypothese: the throughput of each
//!   Mesa system divided by that of `postgres`, against the threshold 0.80
//!   (Bauplan), and the effect of the group commit against `_g1` (ADR
//!   0023).
//!
//! Each table is followed by the ratio to `mesa_socket`.
//!
//! `bench-summary [--criterion <dirs>] [--load <files>] [--write <files>]`

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mesa_bench::{Args, run_main};

const CASES: [&str; 3] = ["get_todo", "open_todos_klein", "open_todos_gross"];
const SYSTEMS: [&str; 7] = [
    "mesa_socket",
    "mesa_socket_nospin",
    "mesa_inproc",
    "sqlite",
    "postgres",
    "postgres_keyed",
    "pgbench",
];

fn number(v: &serde_json::Value, path: &[&str], file: &Path) -> Result<f64, String> {
    let mut v = v;
    for p in path {
        v = &v[p];
    }
    v.as_f64()
        .ok_or_else(|| format!("{}: `{}` fehlt", file.display(), path.join(".")))
}

/// The median of criterion in one run, in nanoseconds.
fn criterion_median(dir: &Path, case: &str, system: &str) -> Result<Option<f64>, String> {
    let file = dir.join(case).join(system).join("new/estimates.json");
    let Ok(text) = std::fs::read_to_string(&file) else {
        return Ok(None);
    };
    let v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    number(&v, &["median", "point_estimate"], &file).map(Some)
}

/// Median, smallest and largest value.
fn spread(values: &[f64]) -> (f64, f64, f64) {
    let mut v: Vec<f64> = values.iter().copied().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return (f64::NAN, f64::NAN, f64::NAN);
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    let median = if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    };
    (median, v[0], v[n - 1])
}

fn fmt(x: f64, digits: usize) -> String {
    if x.is_finite() {
        format!("{x:.digits$}")
    } else {
        "–".into()
    }
}

fn criterion_tables(dirs: &[PathBuf]) -> Result<(), String> {
    println!("### Latenz eines Clients (criterion)");
    println!();
    println!(
        "Median von criterion je Lauf, darüber Median und Spannweite über {} Läufe, in µs.",
        dirs.len()
    );
    println!();
    println!("| Fall | System | Median | Spannweite |");
    println!("| --- | --- | ---: | ---: |");
    let mut medians: BTreeMap<(&str, &str), f64> = BTreeMap::new();
    for case in CASES {
        for system in SYSTEMS {
            let mut runs = Vec::new();
            for dir in dirs {
                if let Some(m) = criterion_median(dir, case, system)? {
                    runs.push(m / 1000.0);
                }
            }
            if runs.is_empty() {
                continue;
            }
            let (m, lo, hi) = spread(&runs);
            medians.insert((case, system), m);
            println!(
                "| {case} | {system} | {} | {} – {} |",
                fmt(m, 2),
                fmt(lo, 2),
                fmt(hi, 2)
            );
        }
    }
    if medians.is_empty() {
        return Err("keine Schätzungen von criterion gefunden".into());
    }
    println!();
    println!("Latenz des Systems geteilt durch die von mesa_socket (> 1: Mesa schneller):");
    println!();
    println!("| Fall | System | Verhältnis |");
    println!("| --- | --- | ---: |");
    for case in CASES {
        let Some(&mesa) = medians.get(&(case, "mesa_socket")) else {
            continue;
        };
        for system in SYSTEMS.iter().skip(1) {
            if let Some(&m) = medians.get(&(case, *system)) {
                println!("| {case} | {system} | {} |", fmt(m / mesa, 2));
            }
        }
    }
    println!();
    Ok(())
}

/// One line of `bench-load`.
struct Load {
    calls_per_s: f64,
    p50: f64,
    p99: f64,
    cpu: f64,
}

type LoadKey = (String, String, usize);

fn read_load(file: &Path, into: &mut BTreeMap<LoadKey, Vec<Load>>) -> Result<(), String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("system"))
    {
        let f: Vec<&str> = line.split('\t').collect();
        let bad = || format!("{}: Zeile `{line}` unlesbar", file.display());
        // 8 columns, or 9 with the CPU time per call (ADR 0017).
        if f.len() != 8 && f.len() != 9 {
            return Err(bad());
        }
        let num = |s: &str| -> f64 { s.parse().unwrap_or(f64::NAN) };
        let clients = f[2].parse().map_err(|_| bad())?;
        into.entry((f[0].to_string(), f[1].to_string(), clients))
            .or_default()
            .push(Load {
                calls_per_s: num(f[5]),
                p50: num(f[6]),
                p99: num(f[7]),
                cpu: f.get(8).map_or(f64::NAN, |c| num(c)),
            });
    }
    Ok(())
}

fn rank(system: &str) -> usize {
    SYSTEMS
        .iter()
        .position(|s| *s == system)
        .unwrap_or(SYSTEMS.len())
}

fn load_tables(files: &[PathBuf]) -> Result<(), String> {
    let mut all: BTreeMap<LoadKey, Vec<Load>> = BTreeMap::new();
    for f in files {
        read_load(f, &mut all)?;
    }
    if all.is_empty() {
        return Err("keine Zeilen von bench-load gefunden".into());
    }
    let mut keys: Vec<&LoadKey> = all.keys().collect();
    let case_rank = |c: &str| CASES.iter().position(|x| *x == c).unwrap_or(CASES.len());
    keys.sort_by_key(|(s, c, n)| (case_rank(c), *n, rank(s)));

    println!("### Durchsatz und Perzentile (bench-load, pgbench)");
    println!();
    println!(
        "Aufrufe/s: Median und Spannweite über die Läufe; p50 und p99 in µs: Median über die Läufe. \
         pgbench meldet keine Perzentile. CPU: µs CPU-Zeit je Aufruf (Client- und Serverprozess), \
         Median über die Läufe."
    );
    println!();
    println!("| Fall | Clients | System | Aufrufe/s | Spannweite | p50 | p99 | CPU |");
    println!("| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: |");
    let mut through: BTreeMap<(&str, usize, &str), f64> = BTreeMap::new();
    for key in &keys {
        let runs = &all[*key];
        let (cps, lo, hi) = spread(&runs.iter().map(|r| r.calls_per_s).collect::<Vec<_>>());
        let (p50, _, _) = spread(&runs.iter().map(|r| r.p50).collect::<Vec<_>>());
        let (p99, _, _) = spread(&runs.iter().map(|r| r.p99).collect::<Vec<_>>());
        let (cpu, _, _) = spread(&runs.iter().map(|r| r.cpu).collect::<Vec<_>>());
        through.insert((key.1.as_str(), key.2, key.0.as_str()), cps);
        println!(
            "| {} | {} | {} | {} | {} – {} | {} | {} | {} |",
            key.1,
            key.2,
            key.0,
            fmt(cps, 0),
            fmt(lo, 0),
            fmt(hi, 0),
            fmt(p50, 2),
            fmt(p99, 2),
            fmt(cpu, 2)
        );
    }
    println!();
    println!("Durchsatz von mesa_socket geteilt durch den des Systems (> 1: Mesa schneller):");
    println!();
    println!("| Fall | Clients | System | Verhältnis |");
    println!("| --- | ---: | --- | ---: |");
    for key in &keys {
        let (system, case, n) = (key.0.as_str(), key.1.as_str(), key.2);
        if system == "mesa_socket" {
            continue;
        }
        if let (Some(&mesa), Some(&other)) = (
            through.get(&(case, n, "mesa_socket")),
            through.get(&(case, n, system)),
        ) {
            println!("| {case} | {n} | {system} | {} |", fmt(mesa / other, 2));
        }
    }
    println!();
    Ok(())
}

/// The threshold of the Schreibhypothese: Mesa at least 80 % of the
/// throughput of PostgreSQL with `synchronous_commit = on` (Bauplan).
const WRITE_THRESHOLD: f64 = 0.80;

const WRITE_CASES: [&str; 4] = ["add_todo", "set_done", "rename_todo", "delete_todo"];

/// One line of `bench-load --write`.
struct Write {
    calls_per_s: f64,
    p50: f64,
    p99: f64,
    cpu: f64,
    per_commit: f64,
}

fn read_write(file: &Path, into: &mut BTreeMap<LoadKey, Vec<Write>>) -> Result<(), String> {
    let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    for line in text
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with("system"))
    {
        let f: Vec<&str> = line.split('\t').collect();
        let bad = || format!("{}: Zeile `{line}` unlesbar", file.display());
        if f.len() != 10 {
            return Err(bad());
        }
        let num = |s: &str| -> f64 { s.parse().unwrap_or(f64::NAN) };
        let clients = f[2].parse().map_err(|_| bad())?;
        into.entry((f[0].to_string(), f[1].to_string(), clients))
            .or_default()
            .push(Write {
                calls_per_s: num(f[5]),
                p50: num(f[6]),
                p99: num(f[7]),
                cpu: num(f[8]),
                per_commit: num(f[9]),
            });
    }
    Ok(())
}

fn write_tables(files: &[PathBuf]) -> Result<(), String> {
    let mut all: BTreeMap<LoadKey, Vec<Write>> = BTreeMap::new();
    for f in files {
        read_write(f, &mut all)?;
    }
    if all.is_empty() {
        return Err("keine Zeilen von bench-load --write gefunden".into());
    }
    let mut keys: Vec<&LoadKey> = all.keys().collect();
    let case_rank = |c: &str| {
        WRITE_CASES
            .iter()
            .position(|x| *x == c)
            .unwrap_or(WRITE_CASES.len())
    };
    keys.sort_by_key(|(s, c, n)| (case_rank(c), *n, rank(s), s.clone()));

    println!("### Schreiben (bench-load --write)");
    println!();
    println!(
        "Transaktionen/s mit synchronem Commit: Median und Spannweite über die Läufe; p50 und p99 \
         in µs, CPU in µs je Transaktion, Transaktionen je Commit (nur im Prozess): Median über \
         die Läufe. `_g1`: Mesa mit `--group-max 1`, jede Transaktion ein eigener Commit wie vor O7."
    );
    println!();
    println!(
        "| Fall | Clients | System | Transaktionen/s | Spannweite | p50 | p99 | CPU | je Commit |"
    );
    println!("| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |");
    let mut through: BTreeMap<(&str, usize, &str), f64> = BTreeMap::new();
    for key in &keys {
        let runs = &all[*key];
        let median = |f: fn(&Write) -> f64| spread(&runs.iter().map(f).collect::<Vec<_>>());
        let (tps, lo, hi) = median(|r| r.calls_per_s);
        through.insert((key.1.as_str(), key.2, key.0.as_str()), tps);
        println!(
            "| {} | {} | {} | {} | {} – {} | {} | {} | {} | {} |",
            key.1,
            key.2,
            key.0,
            fmt(tps, 0),
            fmt(lo, 0),
            fmt(hi, 0),
            fmt(median(|r| r.p50).0, 2),
            fmt(median(|r| r.p99).0, 2),
            fmt(median(|r| r.cpu).0, 2),
            fmt(median(|r| r.per_commit).0, 2)
        );
    }
    println!();

    let cases_clients: Vec<(&str, usize)> = {
        let mut v: Vec<(&str, usize)> = keys.iter().map(|k| (k.1.as_str(), k.2)).collect();
        v.dedup();
        v
    };
    let mesa: Vec<&str> = {
        let mut v: Vec<&str> = keys
            .iter()
            .map(|k| k.0.as_str())
            .filter(|s| s.starts_with("mesa_"))
            .collect();
        v.sort_by_key(|s| (rank(s), s.to_string()));
        v.dedup();
        v
    };
    if keys.iter().any(|k| k.0 == "postgres") {
        println!(
            "Schreibhypothese: Durchsatz von Mesa geteilt durch den von PostgreSQL \
             (`synchronous_commit = on`), Schwelle {WRITE_THRESHOLD:.2}:"
        );
        println!();
        println!("| Fall | Clients | System | Verhältnis | ≥ {WRITE_THRESHOLD:.2} |");
        println!("| --- | ---: | --- | ---: | --- |");
        for &(case, n) in &cases_clients {
            let Some(&pg) = through.get(&(case, n, "postgres")) else {
                continue;
            };
            for system in &mesa {
                if let Some(&m) = through.get(&(case, n, system)) {
                    let r = m / pg;
                    let verdict = if !r.is_finite() {
                        "–"
                    } else if r >= WRITE_THRESHOLD {
                        "ja"
                    } else {
                        "**nein**"
                    };
                    println!("| {case} | {n} | {system} | {} | {verdict} |", fmt(r, 2));
                }
            }
        }
        println!();
    }
    let grouped: Vec<(&str, String)> = mesa
        .iter()
        .filter(|s| !s.contains("_g"))
        .map(|s| (*s, format!("{s}_g1")))
        .filter(|(_, g1)| mesa.contains(&g1.as_str()))
        .collect();
    if !grouped.is_empty() {
        println!(
            "Gruppencommit: Durchsatz mit Standardgrenze geteilt durch den mit `--group-max 1`:"
        );
        println!();
        println!("| Fall | Clients | System | Verhältnis |");
        println!("| --- | ---: | --- | ---: |");
        for &(case, n) in &cases_clients {
            for (system, g1) in &grouped {
                if let (Some(&a), Some(&b)) = (
                    through.get(&(case, n, *system)),
                    through.get(&(case, n, g1.as_str())),
                ) {
                    println!("| {case} | {n} | {system} | {} |", fmt(a / b, 2));
                }
            }
        }
        println!();
    }
    Ok(())
}

fn paths(arg: Option<&str>) -> Vec<PathBuf> {
    arg.map(|a| {
        a.split(',')
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .collect()
    })
    .unwrap_or_default()
}

fn main() -> std::process::ExitCode {
    run_main("bench-summary", || {
        let args = Args::parse(&["criterion", "load", "write"])?;
        let criterion = paths(args.get("criterion"));
        let load = paths(args.get("load"));
        let write = paths(args.get("write"));
        if criterion.is_empty() && load.is_empty() && write.is_empty() {
            return Err(
                "nichts zu tun: --criterion <dirs>, --load <files> und/oder --write <files>".into(),
            );
        }
        if !criterion.is_empty() {
            criterion_tables(&criterion)?;
        }
        if !load.is_empty() {
            load_tables(&load)?;
        }
        if !write.is_empty() {
            write_tables(&write)?;
        }
        Ok(())
    })
}
