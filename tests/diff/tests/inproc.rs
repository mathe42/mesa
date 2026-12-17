//! Level 1: many random sequences against the dispatcher of the generated
//! server in the same process, through the generated client (frames and
//! all), against the reference interpreter.

use mesa_clock::ManualClock;
use mesa_diff::{InProcess, Run, Step, create_store, step};
use mesa_runtime::{DEFAULT_MAX_REQUEST, Dispatcher};
use proptest::prelude::*;
use todo_client::TodoClient;

const START: i64 = 1_700_000_000_000_000;

fn run(dir: &std::path::Path) -> Run<InProcess> {
    let clock = ManualClock::new(START);
    let store = create_store(dir, clock.clone());
    let (dispatcher, _writer) =
        Dispatcher::<todo_server::Server>::start(store, DEFAULT_MAX_REQUEST);
    Run::new(TodoClient::with_exchange(InProcess(dispatcher)), clock)
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 128,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn generated_server_matches_the_reference(steps in prop::collection::vec(step(true), 1..80)) {
        let dir = tempfile::tempdir().unwrap();
        let mut run = run(dir.path());
        for s in &steps {
            run.step(s);
        }
    }
}

/// More rows than the limit: `truncated` on both sides.
#[test]
fn truncation_matches() {
    use mesa_diff::{Call, Key, Query};
    let dir = tempfile::tempdir().unwrap();
    let mut run = run(dir.path());
    for i in 0..101 {
        run.step(&Step::Txn(Call::CreateList(format!("Liste {i:03}"))));
    }
    run.step(&Step::Query(Query::AllLists));
    for i in 0..102 {
        run.step(&Step::Txn(Call::AddTodo(
            Key::Known(0),
            format!("t{i}"),
            2,
            None,
        )));
        if i % 2 == 0 {
            run.step(&Step::Txn(Call::SetDone(Key::Known(i), true)));
        }
    }
    for q in [
        Query::OpenTodos(Key::Known(0)),
        Query::DoneTodos(Key::Known(0)),
        Query::UrgentTodos(Key::Known(0)),
    ] {
        run.step(&Step::Query(q));
    }
    let rows = run.client.all_lists().unwrap();
    assert!(rows.truncated(), "101 Listen, Limit 100");
    assert_eq!(rows.len(), 100);
}
