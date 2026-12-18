//! The cost of the layers of a call, separately (ADR 0017; Bauplan, "Was
//! die Schicht kostet"): for each series a fixed number of calls, timed.
//!
//! - `direkt_<fall>`: the generated function in a read transaction, no
//!   frames, no client;
//! - `leer_im_prozess`: an empty call (unknown method ID, `UnknownMethod`)
//!   through the dispatcher in this process, frames only;
//! - `im_prozess_<fall>`: the generated client in this process, frames
//!   and all (as `mesa_inproc` in `bench-load`);
//! - `server_<fall>`: the server side of a call in this process, a read
//!   transaction of its own per query (`Dispatcher::call_into`);
//! - `verbindung_<fall>`: the same as a connection of the server does it,
//!   with the read transaction kept between calls by reset/renew
//!   (`Dispatcher::call_in`, ADR 0019; feature `slot`);
//! - `leer_socket`, `leer_socket_nospin`: the empty call over the socket
//!   to the release server, with and without the spin before blocking.
//!
//! `<fall>` is `get_todo`, `open_todos_klein` or `open_todos_gross`.
//! Prints `series calls ns_per_call` per series. The same program counts
//! instructions under Valgrind in CI (`benches/instructions.sh`): the
//! difference between two runs with `--calls N` and `2N` is the cost of
//! N calls, without the start.
//!
//! `bench-stages [--size full|tiny] [--dir <pfad>] [--server <exe>]
//!  [--series a,b] [--calls 10000]`

use std::hint::black_box;
use std::time::Instant;

use mesa_bench::data::{MAP_SIZE, Prepared};
use mesa_bench::mesa::{self, ServerProcess};
use mesa_bench::{Args, Backend, key_order, run_main};
use mesa_client::Exchange;
use mesa_proto::frame::{RequestHeader, RequestId};
use mesa_runtime::{IdKeys, Service, Store, SystemClock};

const DIRECT: [&str; 3] = [
    "direkt_get_todo",
    "direkt_open_todos_klein",
    "direkt_open_todos_gross",
];
const IN_PROCESS: [&str; 10] = [
    "leer_im_prozess",
    "im_prozess_get_todo",
    "im_prozess_open_todos_klein",
    "im_prozess_open_todos_gross",
    "server_get_todo",
    "server_open_todos_klein",
    "server_open_todos_gross",
    "verbindung_get_todo",
    "verbindung_open_todos_klein",
    "verbindung_open_todos_gross",
];
const SOCKET: [&str; 2] = ["leer_socket", "leer_socket_nospin"];

/// A method ID that no operation has: the dispatcher answers
/// `UnknownMethod` without touching the store.
const NO_METHOD: u32 = 0;

fn empty_call() -> Vec<u8> {
    RequestHeader {
        method: NO_METHOD,
        request_id: RequestId::NONE,
        len: 0,
    }
    .encode()
    .to_vec()
}

/// The keys of a series: todos for `get_todo`, lists for `open_todos`.
fn keys<'a>(data: &'a Prepared, series: &str) -> &'a [u64] {
    if series.ends_with("open_todos_klein") {
        &data.keys.small
    } else if series.ends_with("open_todos_gross") {
        &data.keys.large
    } else {
        &data.keys.todos
    }
}

/// Runs `calls` calls after a tenth as many to warm up; ns per call.
fn time(
    calls: usize,
    keys: &[u64],
    mut f: impl FnMut(u64) -> Result<(), String>,
) -> Result<f64, String> {
    let order = key_order(keys, 0x57A6_E500);
    let mut i = 0;
    let mut next = || {
        i = (i + 1) % order.len();
        order[i]
    };
    for _ in 0..calls.div_ceil(10) {
        f(next())?;
    }
    let start = Instant::now();
    for _ in 0..calls {
        f(next())?;
    }
    Ok(start.elapsed().as_nanos() as f64 / calls as f64)
}

fn main() -> std::process::ExitCode {
    run_main("bench-stages", || {
        let args = Args::parse(&["size", "dir", "server", "series", "calls"])?;
        let spec = args.spec()?;
        let data = Prepared::open(&args.dir(&spec), spec)?;
        let calls: usize = match args.get("calls") {
            None => 10_000,
            Some(c) => c
                .parse()
                .ok()
                .filter(|&n| n > 0)
                .ok_or_else(|| format!("`--calls {c}` ist keine Zahl von Aufrufen"))?,
        };
        let all: Vec<&str> = DIRECT
            .iter()
            .chain(&IN_PROCESS)
            .chain(&SOCKET)
            .copied()
            .collect();
        let series: Vec<String> = match args.get("series") {
            None => all.iter().map(|s| s.to_string()).collect(),
            Some(list) => list.split(',').map(str::to_string).collect(),
        };
        for s in &series {
            if !all.contains(&s.as_str()) {
                return Err(format!(
                    "unbekannte Reihe `{s}`; bekannt: {}",
                    all.join(", ")
                ));
            }
        }
        let wanted = |names: &[&str]| {
            series
                .iter()
                .filter(|s| names.contains(&s.as_str()))
                .collect::<Vec<_>>()
        };
        println!("series\tcalls\tns_per_call");
        let report = |s: &str, ns: f64| println!("{s}\t{calls}\t{ns:.1}");

        // Direct calls first: the store is opened once and closed again
        // before the dispatcher takes the same copy.
        let direct = wanted(&DIRECT);
        if !direct.is_empty() {
            let store = Store::open(
                &data.mesa_inproc_dir(),
                MAP_SIZE,
                &<todo_server::Server as Service>::SPEC,
                SystemClock,
                IdKeys::Random,
            )
            .map_err(|e| e.to_string())?;
            let dbs = todo_server::Dbs::new(&store);
            for s in direct {
                let ns = time(calls, keys(&data, s), |k| {
                    store
                        .read(|txn| {
                            if s == "direkt_get_todo" {
                                let a = todo_server::GetTodoArgs { todo: k };
                                black_box(todo_server::get_todo(txn, &dbs, &a)?);
                            } else {
                                let a = todo_server::OpenTodosArgs { list: k };
                                black_box(todo_server::open_todos(txn, &dbs, &a)?);
                            }
                            Ok(())
                        })
                        .map_err(|e| e.to_string())
                })?;
                report(s, ns);
            }
        }

        let in_process = wanted(&IN_PROCESS);
        if !in_process.is_empty() {
            let dispatcher = mesa::open_in_process(&data)?;
            let mut client = mesa::in_process(&dispatcher);
            let empty = empty_call();
            #[cfg(feature = "slot")]
            let mut slot = mesa_runtime::ReadSlot::new();
            let mut out = Vec::with_capacity(64 << 10);
            for s in in_process {
                let method = if s.ends_with("get_todo") {
                    todo_server::method::GET_TODO
                } else {
                    todo_server::method::OPEN_TODOS
                };
                let ns = time(calls, keys(&data, s), |k| {
                    let header = |payload: &[u8]| RequestHeader {
                        method,
                        request_id: RequestId::NONE,
                        len: payload.len() as u32,
                    };
                    match s.as_str() {
                        "leer_im_prozess" => {
                            black_box(dispatcher.exchange(&empty));
                        }
                        "im_prozess_get_todo" => {
                            black_box(client.get_todo(k)?);
                        }
                        "im_prozess_open_todos_klein" | "im_prozess_open_todos_gross" => {
                            black_box(client.open_todos(k)?);
                        }
                        x if x.starts_with("server_") => {
                            let payload = mesa_proto::payload::encode(&(k,));
                            out.clear();
                            dispatcher.call_into(&header(&payload), &payload, &mut out);
                            black_box(&out);
                        }
                        _ => {
                            #[cfg(feature = "slot")]
                            {
                                let payload = mesa_proto::payload::encode(&(k,));
                                out.clear();
                                dispatcher.call_in(
                                    &header(&payload),
                                    &payload,
                                    &mut out,
                                    &mut slot,
                                );
                                black_box(&out);
                            }
                            #[cfg(not(feature = "slot"))]
                            return Err("`verbindung_*` braucht das Feature `slot`".into());
                        }
                    }
                    Ok(())
                })?;
                report(s, ns);
            }
        }

        for s in wanted(&SOCKET) {
            let blocking = s == "leer_socket_nospin";
            let ns = socket_series(&args, &data, calls, blocking)?;
            report(s, ns);
        }
        Ok(())
    })
}

/// The empty call over the socket, to a server of its own.
fn socket_series(
    args: &Args,
    data: &Prepared,
    calls: usize,
    blocking: bool,
) -> Result<f64, String> {
    let extra: &[&str] = if blocking { &["--spin-us", "0"] } else { &[] };
    #[cfg(not(feature = "spin"))]
    if blocking {
        return Err("`leer_socket_nospin` braucht das Feature `spin`".into());
    }
    let server = ServerProcess::start_with(&args.server(), data, extra)?;
    #[cfg(feature = "spin")]
    let exchange = if blocking {
        todo_client::SocketExchange::with_spin(server.socket(), std::time::Duration::ZERO)
    } else {
        todo_client::SocketExchange::new(server.socket())
    };
    #[cfg(not(feature = "spin"))]
    let exchange = todo_client::SocketExchange::new(server.socket());
    let empty = empty_call();
    time(calls, &data.keys.todos, |_| {
        black_box(exchange.exchange(&empty).map_err(|e| e.to_string())?);
        Ok(())
    })
}
