//! The first performance signal (MVP concept, section 9; ADR 0016):
//! latency of `get_todo` and `open_todos` with one client, on Mesa over
//! the socket, Mesa in the same process, SQLite in the same process and
//! PostgreSQL over a Unix socket.
//!
//! Needs a prepared data set (`bench-prepare`) and the release server.
//! Settings from the environment:
//!
//! - `MESA_BENCH_SIZE`: `full` (default) or `tiny`;
//! - `MESA_BENCH_DIR`: the prepared directory (default `target/bench/<size>`);
//! - `MESA_BENCH_SERVER`: the server (default `target/release/todo-server`);
//! - `MESA_BENCH_PG`: the conninfo of PostgreSQL; without it (or empty)
//!   PostgreSQL is not measured, and the run says so.

use std::hint::black_box;
use std::path::PathBuf;
use std::time::Duration;

use criterion::{Criterion, criterion_group, criterion_main};
use mesa_bench::data::{Prepared, Spec};
use mesa_bench::mesa::{self, ServerProcess};
use mesa_bench::sqlite::Sqlite;
use mesa_bench::{Backend, check, key_order, pg, server_exe};

/// The three cases: which keys, which query.
#[derive(Clone, Copy)]
enum Case {
    GetTodo,
    OpenSmall,
    OpenLarge,
}

impl Case {
    const ALL: [Case; 3] = [Case::GetTodo, Case::OpenSmall, Case::OpenLarge];

    fn name(self) -> &'static str {
        match self {
            Case::GetTodo => "get_todo",
            Case::OpenSmall => "open_todos_klein",
            Case::OpenLarge => "open_todos_gross",
        }
    }

    fn keys(self, data: &Prepared) -> Vec<u64> {
        let keys = match self {
            Case::GetTodo => &data.keys.todos,
            Case::OpenSmall => &data.keys.small,
            Case::OpenLarge => &data.keys.large,
        };
        key_order(keys, 0xC0FFEE)
    }

    fn call(self, system: &mut dyn Backend, key: u64) {
        match self {
            Case::GetTodo => {
                black_box(system.get_todo(black_box(key)).expect("get_todo"));
            }
            Case::OpenSmall | Case::OpenLarge => {
                black_box(system.open_todos(black_box(key)).expect("open_todos"));
            }
        }
    }
}

fn data() -> Prepared {
    let size = std::env::var("MESA_BENCH_SIZE").unwrap_or_else(|_| "full".into());
    let spec = Spec::by_name(&size).expect("MESA_BENCH_SIZE ist full oder tiny");
    let dir = std::env::var_os("MESA_BENCH_DIR").map_or_else(|| spec.default_dir(), PathBuf::from);
    Prepared::open(&dir, spec).unwrap_or_else(|e| panic!("{e}"))
}

fn read(c: &mut Criterion) {
    let data = data();
    let server = ServerProcess::start(&server_exe(), &data).unwrap_or_else(|e| panic!("{e}"));
    let dispatcher = mesa::open_in_process(&data).unwrap_or_else(|e| panic!("{e}"));

    let mut systems: Vec<(&str, Box<dyn Backend>)> = vec![
        ("mesa_socket", Box::new(mesa::over_socket(server.socket()))),
        #[cfg(feature = "shm")]
        ("mesa_shm", Box::new(mesa::over_shm(server.socket()))),
        ("mesa_inproc", Box::new(mesa::in_process(&dispatcher))),
        (
            "sqlite",
            Box::new(Sqlite::open(&data.sqlite_path()).unwrap_or_else(|e| panic!("{e}"))),
        ),
    ];
    match std::env::var("MESA_BENCH_PG")
        .ok()
        .filter(|s| !s.is_empty())
    {
        Some(conninfo) => systems.push((
            "postgres",
            Box::new(pg::Pg::connect(&conninfo).unwrap_or_else(|e| panic!("{e}"))),
        )),
        None => eprintln!("bench: PostgreSQL wird nicht gemessen (MESA_BENCH_PG fehlt)"),
    }

    // Same results before anything is measured (a sample; `bench-check`
    // compares everything), and every key touched once on every system.
    {
        let mut refs: Vec<(&str, &mut dyn Backend)> = systems
            .iter_mut()
            .map(|(n, s)| (*n, s.as_mut() as &mut dyn Backend))
            .collect();
        let lists: Vec<u64> = data
            .keys
            .large
            .iter()
            .chain(&data.keys.small)
            .copied()
            .collect();
        check(
            &mut refs,
            &data.keys.todos[..data.keys.todos.len().min(500)],
            &lists,
        )
        .unwrap_or_else(|e| panic!("die Systeme liefern Verschiedenes: {e}"));
    }
    for case in Case::ALL {
        let keys = case.keys(&data);
        for (_, system) in &mut systems {
            for &k in &keys {
                case.call(system.as_mut(), k);
            }
        }
    }

    for case in Case::ALL {
        let keys = case.keys(&data);
        let mut group = c.benchmark_group(case.name());
        for (name, system) in &mut systems {
            let mut i = 0;
            group.bench_function(*name, |b| {
                b.iter(|| {
                    case.call(system.as_mut(), keys[i]);
                    i = (i + 1) % keys.len();
                })
            });
        }
        group.finish();
    }
    drop(server);
}

criterion_group! {
    name = benches;
    config = Criterion::default()
        .warm_up_time(Duration::from_secs(3))
        .measurement_time(Duration::from_secs(5));
    targets = read
}
criterion_main!(benches);
