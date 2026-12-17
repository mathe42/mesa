//! Reads the estimates of the criterion benchmarks (`benches/read.rs`) and
//! prints them as Markdown tables, so no number in the report is copied by
//! hand (ADR 0016).
//!
//! `bench-summary [--criterion <pfad>]` (default `target/criterion`)

use std::path::{Path, PathBuf};

use mesa_bench::{Args, repo_root, run_main};

const CASES: [&str; 3] = ["get_todo", "open_todos_klein", "open_todos_gross"];
const SYSTEMS: [&str; 4] = ["mesa_socket", "mesa_inproc", "sqlite", "postgres"];

/// Median with its 95 % confidence interval and the mean, in nanoseconds.
struct Estimate {
    median: f64,
    lower: f64,
    upper: f64,
    mean: f64,
}

fn number(v: &serde_json::Value, path: &[&str], file: &Path) -> Result<f64, String> {
    let mut v = v;
    for p in path {
        v = &v[p];
    }
    v.as_f64()
        .ok_or_else(|| format!("{}: `{}` fehlt", file.display(), path.join(".")))
}

fn estimate(dir: &Path, case: &str, system: &str) -> Result<Option<Estimate>, String> {
    let file = dir.join(case).join(system).join("new/estimates.json");
    let Ok(text) = std::fs::read_to_string(&file) else {
        return Ok(None);
    };
    let v: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(Some(Estimate {
        median: number(&v, &["median", "point_estimate"], &file)?,
        lower: number(&v, &["median", "confidence_interval", "lower_bound"], &file)?,
        upper: number(&v, &["median", "confidence_interval", "upper_bound"], &file)?,
        mean: number(&v, &["mean", "point_estimate"], &file)?,
    }))
}

fn us(ns: f64) -> String {
    format!("{:.2}", ns / 1000.0)
}

fn main() -> std::process::ExitCode {
    run_main("bench-summary", || {
        let args = Args::parse(&["criterion"])?;
        let dir = args
            .get("criterion")
            .map_or_else(|| repo_root().join("target/criterion"), PathBuf::from);
        println!("Latenz eines Clients (criterion), in µs");
        println!();
        println!("| Fall | System | Median | 95 %-KI des Medians | Mittel |");
        println!("| --- | --- | ---: | ---: | ---: |");
        let mut found = 0;
        let mut ratios = Vec::new();
        for case in CASES {
            let mut mesa = None;
            for system in SYSTEMS {
                let Some(e) = estimate(&dir, case, system)? else {
                    continue;
                };
                found += 1;
                println!(
                    "| {case} | {system} | {} | {} – {} | {} |",
                    us(e.median),
                    us(e.lower),
                    us(e.upper),
                    us(e.mean)
                );
                match system {
                    "mesa_socket" => mesa = Some(e.median),
                    _ => {
                        if let Some(m) = mesa {
                            ratios.push((case, system, e.median / m));
                        }
                    }
                }
            }
        }
        if found == 0 {
            return Err(format!("keine Schätzungen unter {}", dir.display()));
        }
        println!();
        println!(
            "Median des Systems geteilt durch den Median von mesa_socket (> 1: Mesa schneller)"
        );
        println!();
        println!("| Fall | System | Verhältnis |");
        println!("| --- | --- | ---: |");
        for (case, system, r) in ratios {
            println!("| {case} | {system} | {r:.2} |");
        }
        Ok(())
    })
}
