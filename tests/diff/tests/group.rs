//! Several writers at once (ADR 0023): the writer thread commits what
//! waits as one group; every result and the final state equal the
//! reference interpreter in the serial order of `_requests`, and the
//! repetition of a request, also in the same group, answers the same.

use mesa_diff::group::{self, Concurrent, concurrent};
use proptest::prelude::*;

const MAX_THREADS: usize = 8;

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 24,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn concurrent_writers_match_the_reference_in_serial_order(
        threads in 2..=MAX_THREADS,
        rounds in prop::collection::vec(
            prop::collection::vec(concurrent(), MAX_THREADS),
            1..24,
        ),
    ) {
        let dir = tempfile::tempdir().unwrap();
        group::run(dir.path(), threads, &rounds);
    }
}

/// Eight writers over many rounds: the writer thread really groups.
#[test]
fn eight_writers_are_committed_in_groups() {
    let rounds: Vec<Vec<Concurrent>> = (0..40)
        .map(|r| {
            (0..8)
                .map(|t| {
                    Concurrent::Txn(if r == 0 || t == 0 {
                        mesa_diff::Call::CreateList(format!("Liste {r}-{t}"))
                    } else {
                        mesa_diff::Call::AddTodo(
                            mesa_diff::Key::Known(r * 8 + t),
                            format!("Aufgabe {r}-{t}"),
                            (t % 3) as u8,
                            None,
                        )
                    })
                })
                .collect()
        })
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let stats = group::run(dir.path(), 8, &rounds);
    eprintln!("{stats:?}");
    assert_eq!(stats.txns, 320);
    assert!(
        stats.groups < stats.txns,
        "keine Gruppe mit mehr als einer Transaktion: {stats:?}"
    );
}
