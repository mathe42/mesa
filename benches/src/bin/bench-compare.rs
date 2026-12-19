//! Compares two states measured by `ab.sh` in one session (ADR 0017):
//! `<dir>/a/runN` (the older state) and `<dir>/b/runN` (the newer), each
//! with `criterion/`, `load.tsv` and, from O3 on, `write.tsv` (the write
//! series of `bench-stages`, ADR 0020). Prints Markdown tables with the
//! median over the runs of each side and the ratio new / old, and checks
//! the acceptance criteria of O1.
//!
//! In the tables, the new `mesa_socket_nospin` (no spin before blocking)
//! is compared with the old `mesa_socket_nospin` if the old side measured
//! it, else with the old `mesa_socket` (a state before O1, which never
//! spun). The new `mesa_shm` (shared memory, ADR 0022) is compared with the
//! old `mesa_socket`, `mesa_shm_nospin` with the old `mesa_socket_nospin`.
//! If the new side measured `mesa_shm` and the old did not, the acceptance
//! criteria of O4 follow.
//!
//! `bench-compare --dir <ergebnisverzeichnis>`

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mesa_bench::{Args, run_main};

const CASES: [&str; 3] = ["get_todo", "open_todos_klein", "open_todos_gross"];
/// The criterion systems of the new side and the system of the old side
/// each is compared with.
const CRITERION_SYSTEMS: [(&str, &str); 4] = [
    ("mesa_socket", "mesa_socket"),
    ("mesa_shm", "mesa_socket"),
    ("mesa_inproc", "mesa_inproc"),
    ("sqlite", "sqlite"),
];
/// The systems of the new side and the system of the old side each is
/// compared with.
const PAIRS: [(&str, &str); 7] = [
    ("mesa_socket", "mesa_socket"),
    ("mesa_socket_nospin", "mesa_socket"),
    ("mesa_shm", "mesa_socket"),
    ("mesa_shm_nospin", "mesa_socket_nospin"),
    ("mesa_shm_200", "mesa_socket"),
    ("mesa_inproc", "mesa_inproc"),
    ("sqlite", "sqlite"),
];

fn runs(side: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(side)
        .map_err(|e| format!("{}: {e}", side.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    out.sort();
    if out.is_empty() {
        return Err(format!("{}: keine Läufe", side.display()));
    }
    Ok(out)
}

fn median(values: &[f64]) -> f64 {
    let mut v: Vec<f64> = values.iter().copied().filter(|x| x.is_finite()).collect();
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    }
}

fn fmt(x: f64, digits: usize) -> String {
    if x.is_finite() {
        format!("{x:.digits$}")
    } else {
        "–".into()
    }
}

/// The median of criterion in one run, in µs.
fn criterion(run: &Path, case: &str, system: &str) -> Result<f64, String> {
    let file = run
        .join("criterion")
        .join(case)
        .join(system)
        .join("new/estimates.json");
    let Ok(text) = std::fs::read_to_string(&file) else {
        return Ok(f64::NAN);
    };
    let v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(v["median"]["point_estimate"].as_f64().unwrap_or(f64::NAN) / 1000.0)
}

/// One line of `bench-load`: calls/s, p50, p99, CPU µs per call.
#[derive(Clone, Copy)]
struct Load {
    cps: f64,
    p50: f64,
    p99: f64,
    cpu: f64,
}

type Loads = BTreeMap<(String, String, usize), Vec<Load>>;

fn loads(runs: &[PathBuf]) -> Result<Loads, String> {
    let mut all = Loads::new();
    for run in runs {
        let file = run.join("load.tsv");
        let text =
            std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        for line in text
            .lines()
            .filter(|l| !l.is_empty() && !l.starts_with("system"))
        {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() < 8 {
                return Err(format!("{}: Zeile `{line}` unlesbar", file.display()));
            }
            let num = |s: &str| s.parse::<f64>().unwrap_or(f64::NAN);
            let clients = f[2]
                .parse()
                .map_err(|_| format!("{}: Zeile `{line}` unlesbar", file.display()))?;
            all.entry((f[0].to_string(), f[1].to_string(), clients))
                .or_default()
                .push(Load {
                    cps: num(f[5]),
                    p50: num(f[6]),
                    p99: num(f[7]),
                    cpu: f.get(8).map_or(f64::NAN, |c| num(c)),
                });
        }
    }
    Ok(all)
}

/// The median of each value over the runs.
fn med(all: &Loads, system: &str, case: &str, clients: usize) -> Option<Load> {
    let v = all.get(&(system.to_string(), case.to_string(), clients))?;
    let m = |f: fn(&Load) -> f64| median(&v.iter().map(f).collect::<Vec<_>>());
    Some(Load {
        cps: m(|l| l.cps),
        p50: m(|l| l.p50),
        p99: m(|l| l.p99),
        cpu: m(|l| l.cpu),
    })
}

fn verdict(ok: bool) -> &'static str {
    if ok { "erfüllt" } else { "verfehlt" }
}

fn main() -> std::process::ExitCode {
    run_main("bench-compare", || {
        let args = Args::parse(&["dir"])?;
        let dir = PathBuf::from(args.get("dir").ok_or("--dir fehlt")?);
        let (a_runs, b_runs) = (runs(&dir.join("a"))?, runs(&dir.join("b"))?);

        println!("### Latenz eines Clients (criterion)");
        println!();
        println!(
            "Median von criterion je Lauf, darüber Median über {} (alt) und {} (neu) Läufe, in µs. \
             Neu / alt < 1: schneller.",
            a_runs.len(),
            b_runs.len()
        );
        println!();
        println!("| Fall | System (neu) | alt | neu | neu / alt |");
        println!("| --- | --- | ---: | ---: | ---: |");
        for case in CASES {
            for (system, old_system) in CRITERION_SYSTEMS {
                let side = |runs: &[PathBuf], system: &str| -> Result<f64, String> {
                    let v = runs
                        .iter()
                        .map(|r| criterion(r, case, system))
                        .collect::<Result<Vec<_>, _>>()?;
                    Ok(median(&v))
                };
                let b = side(&b_runs, system)?;
                if !b.is_finite() {
                    continue;
                }
                let a = side(&a_runs, old_system)?;
                println!(
                    "| {case} | {system} | {} | {} | {} |",
                    fmt(a, 2),
                    fmt(b, 2),
                    fmt(b / a, 2)
                );
            }
        }
        println!();

        let (a, b) = (loads(&a_runs)?, loads(&b_runs)?);
        let mut clients: Vec<usize> = b.keys().map(|k| k.2).collect();
        clients.sort_unstable();
        clients.dedup();
        println!("### Durchsatz, Perzentile und CPU-Zeit (bench-load)");
        println!();
        println!(
            "Median über die Läufe. Aufrufe/s, p50 und p99 in µs, CPU in µs CPU-Zeit je Aufruf \
             (Client- und Serverprozess). `mesa_socket_nospin` (neu) steht gegen `mesa_socket` (alt)."
        );
        println!();
        println!(
            "| Fall | Clients | System (neu) | Aufrufe/s alt | neu | neu / alt | p50 alt | neu | p99 alt | neu | CPU alt | neu |"
        );
        println!(
            "| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
        );
        for case in CASES {
            for &n in &clients {
                for (new, old) in PAIRS {
                    // The same system on the old side if it was measured
                    // there (an old state with spin), else the pair.
                    let old = if a.contains_key(&(new.to_string(), case.to_string(), n)) {
                        new
                    } else {
                        old
                    };
                    let (Some(lb), Some(la)) = (med(&b, new, case, n), med(&a, old, case, n))
                    else {
                        continue;
                    };
                    println!(
                        "| {case} | {n} | {new} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                        fmt(la.cps, 0),
                        fmt(lb.cps, 0),
                        fmt(lb.cps / la.cps, 2),
                        fmt(la.p50, 2),
                        fmt(lb.p50, 2),
                        fmt(la.p99, 2),
                        fmt(lb.p99, 2),
                        fmt(la.cpu, 2),
                        fmt(lb.cpu, 2)
                    );
                }
            }
        }
        println!();

        write_table(&a_runs, &b_runs)?;

        if b.keys().any(|k| k.0 == "mesa_shm") && !a.keys().any(|k| k.0 == "mesa_shm") {
            o4_acceptance(&a, &b);
        }

        // The criteria of O1 compare a state before O1 (no spin on the old
        // side); for later states the ADR of the step names its own.
        if a.keys().any(|k| k.0 == "mesa_socket_nospin") {
            return Ok(());
        }
        println!("### Abnahme von O1 (ADR 0017)");
        println!();
        let get = |side: &Loads, s: &str, c: &str, n: usize| med(side, s, c, n);
        if let (Some(spin), Some(block)) = (
            get(&b, "mesa_socket", "get_todo", 1),
            get(&b, "mesa_socket_nospin", "get_todo", 1),
        ) {
            let r = spin.p50 / block.p50;
            println!(
                "- Socket, get_todo, 1 Client: p50 mit aktivem Warten {} µs = {} % der blockierenden Variante ({} µs), Grenze 20 %: **{}**",
                fmt(spin.p50, 2),
                fmt(100.0 * r, 1),
                fmt(block.p50, 2),
                verdict(r <= 0.20)
            );
        }
        if let (Some(block), Some(old)) = (
            get(&b, "mesa_socket_nospin", "get_todo", 1),
            get(&a, "mesa_socket", "get_todo", 1),
        ) {
            let r = block.p50 / old.p50;
            println!(
                "- Socket ohne aktives Warten, get_todo, 1 Client: p50 neu / alt = {}, verlangt ≤ 0.90: **{}**",
                fmt(r, 2),
                verdict(r <= 0.90)
            );
        }
        for case in CASES {
            if let (Some(new), Some(old)) = (
                get(&b, "mesa_socket", case, 8),
                get(&a, "mesa_socket", case, 8),
            ) {
                let ok = new.cps >= old.cps && new.p99 <= 2.0 * old.p99;
                println!(
                    "- Socket mit aktivem Warten, {case}, 8 Clients: Durchsatz neu / alt = {}, p99 neu / alt = {} (verlangt ≥ 1 und ≤ 2): **{}**",
                    fmt(new.cps / old.cps, 2),
                    fmt(new.p99 / old.p99, 2),
                    verdict(ok)
                );
            }
        }
        if let (Some(new), Some(old)) = (
            get(&b, "mesa_socket", "open_todos_gross", 1),
            get(&a, "mesa_socket", "open_todos_gross", 1),
        ) {
            let r = new.cps / old.cps;
            println!(
                "- Socket, open_todos_gross, 1 Client: Durchsatz neu / alt = {}, verlangt ≥ 1.05: **{}**",
                fmt(r, 2),
                verdict(r >= 1.05)
            );
        }
        if let (Some(new), Some(old)) = (
            get(&b, "sqlite", "get_todo", 1),
            get(&a, "sqlite", "get_todo", 1),
        ) {
            println!(
                "- Vergleichsgröße SQLite (unverändert), get_todo, 1 Client: Durchsatz neu / alt = {} (Abweichung von 1 zeigt die Drift der Sitzung)",
                fmt(new.cps / old.cps, 2)
            );
        }
        Ok(())
    })
}

/// The criteria of O4 (ADR 0022): `mesa_shm` new against `mesa_socket`
/// old, and the socket not worse than before.
fn o4_acceptance(a: &Loads, b: &Loads) {
    println!("### Abnahme von O4 (ADR 0022)");
    println!();
    let shm = |case: &str, n: usize| med(b, "mesa_shm", case, n);
    let old = |case: &str, n: usize| med(a, "mesa_socket", case, n);
    if let (Some(new), Some(old)) = (shm("get_todo", 1), old("get_todo", 1)) {
        let (p50, cps, cpu) = (new.p50 / old.p50, new.cps / old.cps, new.cpu / old.cpu);
        println!(
            "- get_todo, 1 Client: p50 neu / alt = {} (≤ 0.35: **{}**), Durchsatz = {} (≥ 2.5: **{}**), CPU je Aufruf = {} (≤ 0.5: **{}**)",
            fmt(p50, 2),
            verdict(p50 <= 0.35),
            fmt(cps, 2),
            verdict(cps >= 2.5),
            fmt(cpu, 2),
            verdict(cpu <= 0.5)
        );
    }
    for (case, limit) in [("open_todos_klein", 0.85), ("open_todos_gross", 0.95)] {
        if let (Some(new), Some(old)) = (shm(case, 1), old(case, 1)) {
            let r = new.p50 / old.p50;
            println!(
                "- {case}, 1 Client: p50 neu / alt = {} (≤ {limit}: **{}**)",
                fmt(r, 2),
                verdict(r <= limit)
            );
        }
    }
    for case in CASES {
        for n in [4, 8] {
            if let (Some(new), Some(old)) = (shm(case, n), old(case, n)) {
                let ok = new.cps >= old.cps && new.p99 <= 2.0 * old.p99;
                println!(
                    "- {case}, {n} Clients: Durchsatz neu / alt = {}, p99 neu / alt = {} (≥ 1 und ≤ 2): **{}**",
                    fmt(new.cps / old.cps, 2),
                    fmt(new.p99 / old.p99, 2),
                    verdict(ok)
                );
            }
        }
    }
    for system in ["mesa_socket", "mesa_socket_nospin"] {
        for case in CASES {
            for n in [1, 4, 8] {
                if let (Some(new), Some(old)) = (med(b, system, case, n), med(a, system, case, n)) {
                    let r = new.cps / old.cps;
                    if r < 0.95 {
                        println!(
                            "- {system}, {case}, {n} Clients: Durchsatz neu / alt = {} (≥ 0.95): **verfehlt**",
                            fmt(r, 2)
                        );
                    }
                }
            }
        }
        println!(
            "- {system}: jeder Fall mit Durchsatz neu / alt ≥ 0.95, sofern oben nicht anders genannt"
        );
    }
    if let (Some(new), Some(old)) = (
        med(b, "sqlite", "get_todo", 1),
        med(a, "sqlite", "get_todo", 1),
    ) {
        println!(
            "- Vergleichsgröße SQLite, get_todo, 1 Client: Durchsatz neu / alt = {} (Drift der Sitzung)",
            fmt(new.cps / old.cps, 2)
        );
    }
    println!();
}

/// The ns per call of each write series in one run, if it was measured.
fn writes(run: &Path) -> Result<BTreeMap<String, f64>, String> {
    let file = run.join("write.tsv");
    let Ok(text) = std::fs::read_to_string(&file) else {
        return Ok(BTreeMap::new());
    };
    let mut out = BTreeMap::new();
    for line in text.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if let [series, _, ns] = cols[..] {
            let ns: f64 = ns
                .trim()
                .parse()
                .map_err(|_| format!("{}: `{line}`", file.display()))?;
            out.insert(series.to_string(), ns);
        }
    }
    Ok(out)
}

/// The write series (ADR 0020): latency per transaction with synchronous
/// commit, and the throughput of the new side relative to the old.
fn write_table(a_runs: &[PathBuf], b_runs: &[PathBuf]) -> Result<(), String> {
    let (a, b) = (
        a_runs
            .iter()
            .map(|r| writes(r))
            .collect::<Result<Vec<_>, _>>()?,
        b_runs
            .iter()
            .map(|r| writes(r))
            .collect::<Result<Vec<_>, _>>()?,
    );
    let mut series: Vec<&String> = b.iter().flat_map(|m| m.keys()).collect();
    series.sort();
    series.dedup();
    if series.is_empty() {
        return Ok(());
    }
    println!("### Schreiben (bench-stages, ADR 0020)");
    println!();
    println!(
        "Median über die Läufe, µs je Transaktion mit synchronem Commit, im selben Prozess. \
         Durchsatz neu / alt = alt / neu; die Schreibhypothese der Etappe verlangt mindestens 0,80."
    );
    println!();
    println!("| Reihe | alt | neu | Durchsatz neu / alt | |");
    println!("| --- | ---: | ---: | ---: | --- |");
    for s in series {
        let side = |runs: &[BTreeMap<String, f64>]| {
            median(
                &runs
                    .iter()
                    .filter_map(|m| m.get(s))
                    .map(|ns| ns / 1000.0)
                    .collect::<Vec<_>>(),
            )
        };
        let (old, new) = (side(&a), side(&b));
        println!(
            "| {s} | {} | {} | {} | {} |",
            fmt(old, 1),
            fmt(new, 1),
            fmt(old / new, 2),
            verdict(old / new >= 0.80)
        );
    }
    println!();
    Ok(())
}
