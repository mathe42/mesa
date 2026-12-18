//! The wake-up protocol under loom (ADR 0022, E2 and E10): every
//! interleaving of a client and a server without a spin budget, with a
//! bell that loom models. A lost wake-up would leave a side asleep for
//! good, which loom reports as a deadlock.
//!
//! `RUSTFLAGS="--cfg loom" cargo test -p mesa-shm --test loom --release`
#![cfg(loom)]

use std::io;
use std::time::Duration;

use loom::sync::{Arc, Condvar, Mutex};
use loom::thread;
use mesa_shm::{Bell, ClientEnd, HeapRegion, Incoming, Layout, ServerEnd, Wake};

/// One direction of a bell: rings are counted, a sleeper takes one. The
/// limit of a sleep is ignored, so a missing ring cannot be hidden by a
/// time-out.
#[derive(Default)]
struct Line {
    pending: Mutex<u32>,
    cv: Condvar,
}

struct LoomBell {
    mine: Arc<Line>,
    theirs: Arc<Line>,
}

impl Bell for LoomBell {
    fn ring(&mut self) -> io::Result<()> {
        *self.theirs.pending.lock().unwrap() += 1;
        self.theirs.cv.notify_one();
        Ok(())
    }

    fn sleep(&mut self, _limit: Duration) -> io::Result<Wake> {
        let mut n = self.mine.pending.lock().unwrap();
        while *n == 0 {
            n = self.mine.cv.wait(n).unwrap();
        }
        *n -= 1;
        Ok(Wake::Rung)
    }
}

fn bells() -> (LoomBell, LoomBell) {
    let a = Arc::new(Line::default());
    let b = Arc::new(Line::default());
    (
        LoomBell {
            mine: a.clone(),
            theirs: b.clone(),
        },
        LoomBell { mine: b, theirs: a },
    )
}

fn layout() -> Layout {
    Layout::new(64, 64).unwrap()
}

#[test]
fn no_call_loses_its_wake_up() {
    loom::model(|| {
        let region = std::sync::Arc::new(HeapRegion::new(layout().size()));
        let mut server = ServerEnd::new(region.clone(), layout());
        let mut client = ClientEnd::open(region).unwrap();
        let (mut sb, mut cb) = bells();
        let t = thread::spawn(move || {
            let got = server.wait(Duration::ZERO, &mut sb, || {}).unwrap();
            assert_eq!(got, Some(Incoming::Slot(1)));
            let mut buf = Vec::new();
            server.read_request(1, &mut buf);
            assert_eq!(buf, b"q");
            if server.respond(b"a").ring {
                sb.ring().unwrap();
            }
        });
        if client.send(b"q").ring {
            cb.ring().unwrap();
        }
        let got = client.wait(Duration::ZERO, &mut cb).unwrap();
        assert_eq!(got, Some(Incoming::Slot(1)));
        let mut buf = Vec::new();
        client.read_response(1, &mut buf);
        assert_eq!(buf, b"a");
        t.join().unwrap();
    });
}

#[test]
fn closing_wakes_a_sleeping_server() {
    loom::model(|| {
        let region = std::sync::Arc::new(HeapRegion::new(layout().size()));
        let mut server = ServerEnd::new(region.clone(), layout());
        let client = ClientEnd::open(region).unwrap();
        let (mut sb, mut cb) = bells();
        let t = thread::spawn(move || {
            assert_eq!(server.wait(Duration::ZERO, &mut sb, || {}).unwrap(), None);
        });
        if client.close() {
            cb.ring().unwrap();
        }
        t.join().unwrap();
    });
}
