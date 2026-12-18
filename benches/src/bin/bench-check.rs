//! The equality check before any measurement (ADR 0016): every system
//! returns the same rows for every todo of the data set and every list.
//! Mesa over the socket (the release server as its own process), Mesa in
//! the same process and SQLite are always compared; with `--pg <conninfo>`
//! also PostgreSQL, and then a missing connection is an error too.
//! Prints the versions of the systems and, with PostgreSQL, the plans of
//! both statements.
//!
//! `bench-check [--size full|tiny] [--dir <pfad>] [--server <exe>] [--pg <conninfo>]`

use mesa_bench::mesa::{self, ServerProcess};
use mesa_bench::sqlite::{self, Sqlite};
use mesa_bench::{Args, Backend, check, data::Prepared, pg, run_main};

fn main() -> std::process::ExitCode {
    run_main("bench-check", || {
        let args = Args::parse(&["size", "dir", "server", "pg"])?;
        let spec = args.spec()?;
        let data = Prepared::open(&args.dir(&spec), spec)?;
        let server = ServerProcess::start(&args.server(), &data)?;
        let mut socket = mesa::over_socket(server.socket());
        #[cfg(feature = "shm")]
        let mut shm = mesa::over_shm(server.socket());
        let dispatcher = mesa::open_in_process(&data)?;
        let mut inproc = mesa::in_process(&dispatcher);
        let mut lite = Sqlite::open(&data.sqlite_path())?;
        println!("SQLite {}", sqlite::version());

        let mut pg = match args.get("pg") {
            Some(conninfo) => {
                let mut client = pg::connect(conninfo)?;
                println!("{}", pg::version(&mut client)?);
                let todo = data.keys.todos[0];
                let list = data.keys.large[0];
                print!("{}", pg::explain(&mut client, todo, list)?);
                Some(pg::Pg::connect(conninfo)?)
            }
            None => None,
        };

        let mut systems: Vec<(&str, &mut dyn Backend)> = vec![
            ("Mesa (Socket)", &mut socket),
            #[cfg(feature = "shm")]
            ("Mesa (gemeinsamer Speicher)", &mut shm),
            ("Mesa (im Prozess)", &mut inproc),
            ("SQLite", &mut lite),
        ];
        if let Some(pg) = pg.as_mut() {
            systems.push(("PostgreSQL", pg));
        }
        let lists: Vec<u64> = data
            .keys
            .small
            .iter()
            .chain(&data.keys.large)
            .copied()
            .collect();
        let calls = check(&mut systems, &data.keys.todos, &lists)?;
        let names: Vec<&str> = systems.iter().map(|(n, _)| *n).collect();
        println!(
            "ok: {calls} Aufrufe gleich auf {} ({})",
            names.join(", "),
            spec.stamp()
        );
        Ok(())
    })
}
