//! Prepares a data set for the benchmarks (ADR 0016): loads Mesa, copies
//! its store for the run in the same process, writes SQLite and, with
//! `--pg <conninfo>`, loads PostgreSQL. Does nothing that is already done.
//!
//! `bench-prepare [--size full|tiny] [--dir <pfad>] [--pg <conninfo>]`

use mesa_bench::{Args, data, pg, run_main};

fn main() -> std::process::ExitCode {
    run_main("bench-prepare", || {
        let args = Args::parse(&["size", "dir", "pg"])?;
        let spec = args.spec()?;
        let prepared = data::prepare(&args.dir(&spec), spec)?;
        if let Some(conninfo) = args.get("pg") {
            pg::load(&mut pg::connect(conninfo)?, &prepared)?;
        }
        println!("bereit: {} ({})", prepared.dir.display(), spec.stamp());
        Ok(())
    })
}
