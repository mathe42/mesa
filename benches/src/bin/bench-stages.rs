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
//! - `kanal_leer`, `kanal_get_todo`: the empty call and `get_todo` of the
//!   generated client through the mailbox of shared memory on the heap of
//!   this process, without waiting (feature `shm`, ADR 0022): the cost of
//!   the mailbox next to `leer_im_prozess` and `im_prozess_get_todo`;
//! - `leer_socket`, `leer_socket_nospin`: the empty call over the socket
//!   to the release server, with and without the spin before blocking;
//! - `leer_shm`, `leer_shm_nospin`: the same over shared memory (feature
//!   `shm`);
//! - `schreiben_<txn>`: a transaction through the generated client in this
//!   process, with synchronous commit, on a fresh copy of the store
//!   (ADR 0020): `add_todo` in a small list, `set_done` that moves the
//!   index entry, `rename_todo` that rewrites the entry value of `include`,
//!   `delete_todo`.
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
const MAILBOX: [&str; 2] = ["kanal_leer", "kanal_get_todo"];
const SHM: [&str; 2] = ["leer_shm", "leer_shm_nospin"];
const WRITE: [&str; 4] = [
    "schreiben_add_todo",
    "schreiben_set_done",
    "schreiben_rename_todo",
    "schreiben_delete_todo",
];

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
            .chain(&MAILBOX)
            .chain(&SHM)
            .chain(&WRITE)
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
        let mailbox = wanted(&MAILBOX);
        if !mailbox.is_empty() {
            #[cfg(feature = "shm")]
            {
                let dispatcher = mesa::open_in_process(&data)?;
                let mut client = mesa::in_mailbox(&dispatcher);
                let inbox = mesa::InMailbox::new(&dispatcher);
                let empty = empty_call();
                for s in mailbox {
                    let ns = time(calls, keys(&data, s), |k| {
                        if s == "kanal_leer" {
                            let len = inbox
                                .exchange(
                                    |frame| {
                                        frame.extend_from_slice(&empty);
                                        Ok(())
                                    },
                                    |answer| answer.len(),
                                )
                                .map_err(|e| e.to_string())?;
                            black_box(len);
                        } else {
                            black_box(client.get_todo(k)?);
                        }
                        Ok(())
                    })?;
                    report(s, ns);
                }
            }
            #[cfg(not(feature = "shm"))]
            return Err("`kanal_*` braucht das Feature `shm`".into());
        }
        #[cfg(feature = "shm")]
        for s in wanted(&SHM) {
            let blocking = s == "leer_shm_nospin";
            let ns = shm_series(&args, &data, calls, blocking)?;
            report(s, ns);
        }
        #[cfg(not(feature = "shm"))]
        if let Some(s) = wanted(&SHM).first() {
            return Err(format!("`{s}` braucht das Feature `shm`"));
        }
        for s in wanted(&WRITE) {
            let ns = write_series(&data, calls, s)?;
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
        let len = exchange
            .exchange(
                |frame| {
                    frame.extend_from_slice(&empty);
                    Ok(())
                },
                |answer| answer.len(),
            )
            .map_err(|e| e.to_string())?;
        black_box(len);
        Ok(())
    })
}

/// The empty call over shared memory, to a server of its own.
#[cfg(feature = "shm")]
fn shm_series(args: &Args, data: &Prepared, calls: usize, blocking: bool) -> Result<f64, String> {
    let extra: &[&str] = if blocking { &["--spin-us", "0"] } else { &[] };
    let server = ServerProcess::start_with(&args.server(), data, extra)?;
    let exchange = if blocking {
        todo_client::ShmExchange::with_spin(server.socket(), std::time::Duration::ZERO)
    } else {
        todo_client::ShmExchange::new(server.socket())
    };
    let empty = empty_call();
    time(calls, &data.keys.todos, |_| {
        let len = exchange
            .exchange(
                |frame| {
                    frame.extend_from_slice(&empty);
                    Ok(())
                },
                |answer| answer.len(),
            )
            .map_err(|e| e.to_string())?;
        black_box(len);
        Ok(())
    })
}

/// A write series on a fresh copy of the store, removed afterwards. Each
/// call is one transaction with its own request ID and a synchronous
/// commit; `delete_todo` takes each todo once.
fn write_series(data: &Prepared, calls: usize, series: &str) -> Result<f64, String> {
    let dir = std::env::temp_dir().join(format!("mesa-bench-schreiben-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    std::fs::copy(data.mesa_dir().join("data.mdb"), dir.join("data.mdb"))
        .map_err(|e| format!("{}: {e}", dir.display()))?;
    let result = (|| {
        let store = Store::open(
            &dir,
            MAP_SIZE,
            &<todo_server::Server as Service>::SPEC,
            SystemClock,
            IdKeys::Random,
        )
        .map_err(|e| e.to_string())?;
        let (dispatcher, writer) = mesa_runtime::Dispatcher::<todo_server::Server>::start(
            store,
            mesa_runtime::DEFAULT_MAX_REQUEST,
        );
        let client = todo_client::TodoClient::with_exchange(mesa::InProcess(dispatcher));
        let mut n = 0u64;
        let mut request = || {
            n += 1;
            let mut b = [0u8; 16];
            b[0] = 0xC3;
            b[8..].copy_from_slice(&n.to_be_bytes());
            RequestId(b)
        };
        let mut done: std::collections::HashMap<u64, bool> = data
            .rows()?
            .into_iter()
            .map(|(_, r)| (r.id, r.done))
            .collect();
        let lists = &data.keys.small;
        let mut next_list = 0usize;
        let mut to_delete = data.keys.todos.iter().copied();
        let mut renamed = 0u64;
        let ns = match series {
            "schreiben_add_todo" => time(calls, &data.keys.todos, |_| {
                next_list = (next_list + 1) % lists.len();
                let list = todo_client::ListsId(lists[next_list]);
                client
                    .add_todo(
                        request(),
                        list,
                        "Neue Aufgabe für morgen",
                        todo_client::Priority::Normal,
                        None,
                    )
                    .map(|_| ())
                    .map_err(|e| e.to_string())
            })?,
            "schreiben_set_done" => time(calls, &data.keys.todos, |k| {
                let d = done.get_mut(&k).ok_or("unbekannte Aufgabe")?;
                *d = !*d;
                client
                    .set_done(request(), todo_client::TodosId(k), *d)
                    .map_err(|e| e.to_string())
            })?,
            "schreiben_rename_todo" => time(calls, &data.keys.todos, |k| {
                renamed += 1;
                client
                    .rename_todo(
                        request(),
                        todo_client::TodosId(k),
                        &format!("Umbenannt {renamed}"),
                    )
                    .map_err(|e| e.to_string())
            })?,
            _ => time(calls, &data.keys.todos, |_| {
                let k = to_delete.next().ok_or("keine Aufgabe mehr zum Löschen")?;
                client
                    .delete_todo(request(), todo_client::TodosId(k))
                    .map_err(|e| e.to_string())
            })?,
        };
        drop(client);
        writer
            .join()
            .map_err(|_| "der Schreibthread ist abgestürzt".to_string())?;
        Ok(ns)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}
