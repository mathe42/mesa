//! The differential test with several writers at once (ADR 0023): random
//! transactions from several threads against the dispatcher in the same
//! process, so the writer thread commits them in groups, then the
//! reference interpreter in the serial order the server chose.
//!
//! The test runs in rounds. Each round starts its threads at a barrier, one
//! call each, and ends when every call has its answer. The order of the
//! answers fixes the order of the rounds. Within a round, answers of one
//! commit wake their threads in any order, so the serial order comes from
//! the store: with the fixed clock, every success gets `last_time + 1`,
//! an abort the time of the next success, and `_requests` holds the time of
//! each. In that order, `mesa-ref` must give every result and the final
//! state.
//!
//! Besides fresh transactions, a thread may send the same request (ID and
//! arguments) as another thread of the same round, so both may land in the
//! same group, or repeat one of an earlier round. Both must get the
//! answer of the first byte for byte (as outcome).

use std::collections::HashMap;
use std::path::Path;
use std::sync::Barrier;

use mesa_clock::ManualClock;
use mesa_runtime::{DEFAULT_MAX_REQUEST, Dispatcher, IdKeys, Store};
use proptest::prelude::*;
use todo_client::{RequestId, TodoClient};

use crate::{
    Call, InProcess, Key, MAP_SIZE, Outcome, Query, Resolved, Run, Step, call, create_store,
    generated, key_of,
};

/// The fixed time of the server and the interpreter.
pub const TIME: i64 = 1_700_000_000_000_000;

/// The call of one thread in one round.
#[derive(Clone, Debug)]
pub enum Concurrent {
    /// A new transaction with a new request ID.
    Txn(Call),
    /// The same request as an earlier thread of the same round, if that
    /// one sends a new transaction.
    Twin(usize),
    /// A transaction of an earlier round again.
    Repeat(usize),
}

/// One call of a thread.
pub fn concurrent() -> BoxedStrategy<Concurrent> {
    prop_oneof![
        10 => call().prop_map(Concurrent::Txn),
        2 => any::<usize>().prop_map(Concurrent::Twin),
        2 => any::<usize>().prop_map(Concurrent::Repeat),
    ]
    .boxed()
}

/// What a thread sends in a round.
#[derive(Clone, Debug)]
enum Plan {
    Fresh(RequestId, Resolved),
    /// The request of thread `.0` of this round.
    Twin(usize, RequestId, Resolved),
    /// An earlier transaction: request ID, call and its first outcome.
    Repeat(RequestId, Resolved, Outcome),
}

impl Plan {
    fn request(&self) -> (RequestId, &Resolved) {
        match self {
            Plan::Fresh(rid, r) | Plan::Twin(_, rid, r) | Plan::Repeat(rid, r, _) => (*rid, r),
        }
    }
}

/// A fresh transaction and what the server answered.
struct Sent {
    round: usize,
    rid: RequestId,
    call: Resolved,
    got: Outcome,
}

/// What a run did.
#[derive(Debug, Default)]
pub struct Stats {
    /// Transactions the writer thread ran or answered from `_requests`.
    pub txns: u64,
    /// Groups it committed for them.
    pub groups: u64,
}

/// Runs `rounds` with `threads` writers on a new store in `dir` and checks
/// everything against the reference interpreter; panics with the rounds
/// on a difference.
pub fn run(dir: &Path, threads: usize, rounds: &[Vec<Concurrent>]) -> Stats {
    let clock = ManualClock::new(TIME);
    let store = create_store(dir, clock.clone());
    let (dispatcher, writer) = Dispatcher::<todo_server::Server>::start(store, DEFAULT_MAX_REQUEST);
    // Keys handed out so far and the transactions for `Repeat`; its
    // interpreter is not used here.
    let mut keys = Run::new(
        TodoClient::with_exchange(InProcess(dispatcher.clone())),
        clock.clone(),
    );
    let mut sent: Vec<Sent> = Vec::new();
    let mut txns = 0u64;
    let log = |what: &str| format!("{what}\nRunden ({threads} Threads):\n{rounds:#?}");

    for (round, calls) in rounds.iter().enumerate() {
        let mut plans: Vec<Plan> = Vec::new();
        for c in calls.iter().take(threads) {
            let plan = match c {
                Concurrent::Txn(call) => Some(Plan::Fresh(RequestId::new(), keys.resolve(call))),
                Concurrent::Twin(i) if !plans.is_empty() => {
                    let i = i % plans.len();
                    match &plans[i] {
                        Plan::Fresh(rid, r) => Some(Plan::Twin(i, *rid, r.clone())),
                        _ => None,
                    }
                }
                Concurrent::Repeat(i) if !keys.history.is_empty() => {
                    let (rid, r, first) = keys.history[i % keys.history.len()].clone();
                    Some(Plan::Repeat(rid, r, first))
                }
                Concurrent::Twin(_) | Concurrent::Repeat(_) => None,
            };
            plans.extend(plan);
        }
        if plans.is_empty() {
            continue;
        }

        let barrier = Barrier::new(plans.len());
        let answers: Vec<Outcome> = std::thread::scope(|s| {
            let handles: Vec<_> = plans
                .iter()
                .map(|plan| {
                    let (barrier, dispatcher) = (&barrier, &dispatcher);
                    s.spawn(move || {
                        let client = TodoClient::with_exchange(InProcess(dispatcher.clone()));
                        let (rid, r) = plan.request();
                        barrier.wait();
                        generated(&client, rid, r)
                    })
                })
                .collect();
            handles
                .into_iter()
                .map(|h| h.join().expect("a writer thread"))
                .collect()
        });

        for (plan, got) in plans.iter().zip(&answers) {
            if *got != Outcome::Invalid {
                txns += 1;
            }
            match plan {
                Plan::Fresh(rid, r) => {
                    if let Outcome::Ok(Some(mesa_ir::lir::Value::Id(id))) = got {
                        match r {
                            Resolved::CreateList(_) => keys.lists.push(*id),
                            _ => keys.todos.push(*id),
                        }
                    }
                    keys.history.push((*rid, r.clone(), got.clone()));
                    sent.push(Sent {
                        round,
                        rid: *rid,
                        call: r.clone(),
                        got: got.clone(),
                    });
                }
                Plan::Twin(i, _, r) => assert_eq!(
                    got,
                    &answers[*i],
                    "{}",
                    log(&format!("Runde {round}: dieselbe Anfrage {r:?} zweimal"))
                ),
                Plan::Repeat(_, r, first) => assert_eq!(
                    got,
                    first,
                    "{}",
                    log(&format!("Runde {round}: Wiederholung von {r:?}"))
                ),
            }
        }
    }

    let stats = Stats {
        txns,
        groups: dispatcher.groups(),
    };
    let (lists, todos) = (keys.lists.clone(), keys.todos.clone());
    drop(keys);
    drop(dispatcher);
    writer.join().expect("the writer thread");

    // The serial order from the times in `_requests`.
    let store = Store::open(
        dir,
        MAP_SIZE,
        &<todo_server::Server as mesa_runtime::Service>::SPEC,
        ManualClock::new(TIME),
        IdKeys::Fixed(&key_of),
    )
    .expect("the store opens again");
    let times: HashMap<RequestId, i64> = store
        .request_entries()
        .expect("the entries")
        .into_iter()
        .map(|(rid, e)| (rid, e.time))
        .collect();
    let ran: Vec<&Sent> = sent.iter().filter(|s| s.got != Outcome::Invalid).collect();
    assert_eq!(
        times.len(),
        ran.len(),
        "{}",
        log("`_requests` hat nicht genau einen Eintrag je gelaufener Transaktion")
    );
    let mut order: Vec<(i64, bool, usize, &Sent)> = ran
        .iter()
        .map(|s| {
            let time = *times
                .get(&s.rid)
                .unwrap_or_else(|| panic!("{}", log(&format!("kein Eintrag für {:?}", s.call))));
            (time, matches!(s.got, Outcome::Ok(_)), s.round, *s)
        })
        .collect();
    order.sort_by_key(|&(time, ok, round, _)| (time, ok, round));
    assert!(
        order.windows(2).all(|w| w[0].2 <= w[1].2),
        "{}",
        log("die serielle Reihenfolge widerspricht der Reihenfolge der Runden")
    );

    // The reference interpreter in that order, then the final state.
    let (dispatcher, writer) = Dispatcher::<todo_server::Server>::start(store, DEFAULT_MAX_REQUEST);
    let mut check = Run::new(
        TodoClient::with_exchange(InProcess(dispatcher.clone())),
        ManualClock::new(TIME),
    );
    for &(_, _, round, s) in &order {
        let expected = check.reference(&s.call);
        assert_eq!(
            s.got,
            expected,
            "{}",
            log(&format!(
                "Runde {round}, {:?}: Server und Referenz weichen in der seriellen Reihenfolge ab",
                s.call
            ))
        );
    }
    for s in sent.iter().filter(|s| s.got == Outcome::Invalid) {
        assert_eq!(check.reference(&s.call), Outcome::Invalid, "{:?}", s.call);
    }
    check.lists = lists;
    check.todos = todos;
    check.step(&Step::Query(Query::AllLists));
    for i in 0..check.lists.len() {
        for q in [Query::OpenTodos, Query::DoneTodos, Query::UrgentTodos] {
            check.step(&Step::Query(q(Key::Known(i))));
        }
    }
    for i in 0..check.todos.len() {
        check.step(&Step::Query(Query::GetTodo(Key::Known(i))));
    }
    drop(check);
    drop(dispatcher);
    writer.join().expect("the writer thread");
    stats
}
