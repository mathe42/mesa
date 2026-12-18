use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;

use proptest::prelude::*;

use super::*;
use crate::region::HeapRegion;

/// Few iterations under Miri, which is slow.
fn scaled(n: usize) -> usize {
    if cfg!(miri) { n.min(20) } else { n }
}

fn small() -> Layout {
    Layout::new(64, 128).unwrap()
}

fn pair(layout: Layout) -> (ServerEnd<Arc<HeapRegion>>, ClientEnd<Arc<HeapRegion>>) {
    let region = Arc::new(HeapRegion::new(layout.size()));
    let server = ServerEnd::new(Arc::clone(&region), layout);
    let client = ClientEnd::open(region).unwrap();
    (server, client)
}

/// A bell that must never be used: for calls that find their answer
/// without sleeping.
struct NoBell;

impl Bell for NoBell {
    fn ring(&mut self) -> io::Result<()> {
        panic!("rang");
    }
    fn sleep(&mut self, _: Duration) -> io::Result<Wake> {
        panic!("slept");
    }
}

/// One direction of a bell between two threads: rings are counted, a
/// sleeper takes one.
#[derive(Default)]
struct Line {
    pending: Mutex<(u32, bool)>,
    cv: Condvar,
}

impl Line {
    fn ring(&self) {
        self.pending.lock().unwrap().0 += 1;
        self.cv.notify_one();
    }
    fn end(&self) {
        self.pending.lock().unwrap().1 = true;
        self.cv.notify_one();
    }
    fn sleep(&self, limit: Duration) -> Wake {
        let guard = self.pending.lock().unwrap();
        let (mut guard, timeout) = self
            .cv
            .wait_timeout_while(guard, limit, |(n, ended)| *n == 0 && !*ended)
            .unwrap();
        if guard.0 > 0 {
            guard.0 -= 1;
            Wake::Rung
        } else if guard.1 {
            Wake::Ended
        } else {
            assert!(timeout.timed_out());
            Wake::TimedOut
        }
    }
}

/// The bell of one side: rings the other line, sleeps on its own.
struct ThreadBell {
    mine: Arc<Line>,
    theirs: Arc<Line>,
}

impl Bell for ThreadBell {
    fn ring(&mut self) -> io::Result<()> {
        self.theirs.ring();
        Ok(())
    }
    fn sleep(&mut self, limit: Duration) -> io::Result<Wake> {
        Ok(self.mine.sleep(limit))
    }
}

fn bells() -> (ThreadBell, ThreadBell) {
    let a = Arc::new(Line::default());
    let b = Arc::new(Line::default());
    (
        ThreadBell {
            mine: Arc::clone(&a),
            theirs: Arc::clone(&b),
        },
        ThreadBell { mine: b, theirs: a },
    )
}

#[test]
fn a_call_goes_through_the_slots() {
    let (mut server, mut client) = pair(Layout::DEFAULT);
    assert_eq!(server.poll().unwrap(), None);
    let sent = client.send(b"MESA request");
    assert_eq!(
        sent,
        Sent {
            on_socket: false,
            ring: false
        }
    );
    let mut buf = Vec::new();
    assert_eq!(server.poll().unwrap(), Some(Incoming::Slot(12)));
    server.read_request(12, &mut buf);
    assert_eq!(buf, b"MESA request");
    assert_eq!(server.poll().unwrap(), None, "one request is seen once");
    assert!(!server.respond(b"MESA response!").on_socket);
    let got = client.wait(Duration::ZERO, &mut NoBell).unwrap();
    assert_eq!(got, Some(Incoming::Slot(14)));
    client.read_response(14, &mut buf);
    assert_eq!(buf, b"MESA response!");
}

#[test]
fn frames_larger_than_a_slot_are_announced_for_the_socket() {
    let layout = small();
    let (mut server, mut client) = pair(layout);
    assert!(!client.send(&[7u8; 64]).on_socket);
    assert_eq!(server.poll().unwrap(), Some(Incoming::Slot(64)));
    server.respond(&[1u8; 128]);
    client.wait(Duration::ZERO, &mut NoBell).unwrap();
    assert!(client.send(&[7u8; 65]).on_socket);
    assert_eq!(server.poll().unwrap(), Some(Incoming::OnSocket));
    assert!(server.respond(&[1u8; 129]).on_socket);
    assert_eq!(
        client.wait(Duration::ZERO, &mut NoBell).unwrap(),
        Some(Incoming::OnSocket)
    );
}

#[test]
fn the_client_checks_what_it_opens() {
    let region = HeapRegion::new(Layout::DEFAULT.size());
    assert!(ClientEnd::open(&region).is_err(), "no magic");
    let _ = ServerEnd::new(&region, Layout::DEFAULT);
    assert!(ClientEnd::open(&region).is_ok());
    region.words()[word::VERSION].store(2, Ordering::Relaxed);
    assert!(ClientEnd::open(&region).is_err(), "version");
    region.words()[word::VERSION].store(VERSION, Ordering::Relaxed);
    region.words()[word::RESPONSE].store(1 << 20, Ordering::Relaxed);
    assert!(ClientEnd::open(&region).is_err(), "slot beyond the region");
    region.words()[word::RESPONSE].store(u64::MAX - 7, Ordering::Relaxed);
    assert!(ClientEnd::open(&region).is_err(), "overflowing size");
    assert!(
        ClientEnd::open(HeapRegion::new(64)).is_err(),
        "smaller than the header"
    );
}

#[test]
fn a_length_beyond_the_slot_is_an_error_and_nothing_is_read() {
    let layout = small();
    let (mut server, _client) = pair(layout);
    let w = server.region().words();
    w[word::REQ_LEN].store(65, Ordering::Relaxed);
    w[word::REQ_SEQ].store(1, Ordering::Release);
    let e = server.poll().unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidData);
}

#[test]
#[should_panic(expected = "beyond the request slot")]
fn reading_beyond_the_slot_panics() {
    let (server, _client) = pair(small());
    server.read_request(65, &mut Vec::new());
}

#[test]
fn layouts_are_checked() {
    assert!(Layout::new(64, 64).is_some());
    assert!(Layout::new(63, 64).is_none());
    assert!(Layout::new(60, 64).is_none());
    assert!(Layout::new(64, 1 << 32).is_none());
    assert_eq!(Layout::DEFAULT.size(), 4096 + (320 << 10));
}

#[test]
fn a_sleeping_server_is_woken() {
    let (mut server, mut client) = pair(small());
    let (mut sb, mut cb) = bells();
    let calls = scaled(300);
    let t = thread::spawn(move || {
        let mut buf = Vec::new();
        let mut n = 0;
        let mut blocked = 0;
        while let Some(incoming) = server
            .wait(Duration::ZERO, &mut sb, || blocked += 1)
            .unwrap()
        {
            let Incoming::Slot(len) = incoming else {
                panic!("in the slot")
            };
            server.read_request(len, &mut buf);
            assert_eq!(buf, (n as u32).to_le_bytes());
            if server.respond(&buf).ring {
                sb.ring().unwrap();
            }
            n += 1;
        }
        (n, blocked)
    });
    let mut buf = Vec::new();
    for i in 0..calls {
        let sent = client.send(&(i as u32).to_le_bytes());
        if sent.ring {
            cb.ring().unwrap();
        }
        let got = client.wait(Duration::ZERO, &mut cb).unwrap();
        assert_eq!(got, Some(Incoming::Slot(4)));
        client.read_response(4, &mut buf);
        assert_eq!(buf, (i as u32).to_le_bytes());
    }
    if client.close() {
        cb.ring().unwrap();
    }
    let (n, blocked) = t.join().unwrap();
    assert_eq!(n, calls);
    assert_eq!(blocked, calls + 1, "without a budget every wait may block");
}

#[test]
fn with_a_budget_the_waits_spin() {
    let (mut server, mut client) = pair(small());
    let (mut sb, mut cb) = bells();
    let calls = scaled(300);
    let t = thread::spawn(move || {
        let mut buf = Vec::new();
        let mut n = 0;
        while let Some(Incoming::Slot(len)) = server
            .wait(Duration::from_millis(50), &mut sb, || {})
            .unwrap()
        {
            server.read_request(len, &mut buf);
            if server.respond(&buf).ring {
                sb.ring().unwrap();
            }
            n += 1;
        }
        n
    });
    let mut buf = Vec::new();
    for i in 0..calls {
        if client.send(&[i as u8; 3]).ring {
            cb.ring().unwrap();
        }
        let got = client.wait(Duration::from_millis(50), &mut cb).unwrap();
        assert_eq!(got, Some(Incoming::Slot(3)));
        client.read_response(3, &mut buf);
        assert_eq!(buf, [i as u8; 3]);
    }
    if client.close() {
        cb.ring().unwrap();
    }
    assert_eq!(t.join().unwrap(), calls);
}

#[test]
fn a_server_that_ends_wakes_the_client() {
    let (server, mut client) = pair(small());
    let (mut sb, mut cb) = bells();
    client.send(b"x");
    let t = thread::spawn(move || client.wait(Duration::ZERO, &mut cb).unwrap());
    // Whether the client sleeps already or not: it ends either way.
    if server.close() {
        sb.ring().unwrap();
    }
    assert_eq!(t.join().unwrap(), None);
}

#[test]
fn a_socket_that_ends_ends_the_wait() {
    let (mut server, _client) = pair(small());
    let line = Arc::new(Line::default());
    line.end();
    let mut bell = ThreadBell {
        mine: Arc::clone(&line),
        theirs: line,
    };
    assert_eq!(server.wait(Duration::ZERO, &mut bell, || {}).unwrap(), None);
}

#[test]
fn an_answer_before_the_end_still_counts() {
    let (mut server, mut client) = pair(small());
    client.send(b"q");
    assert_eq!(server.poll().unwrap(), Some(Incoming::Slot(1)));
    server.respond(b"a");
    server.close();
    let line = Arc::new(Line::default());
    line.end();
    let mut bell = ThreadBell {
        mine: Arc::clone(&line),
        theirs: line,
    };
    assert_eq!(
        client.wait(Duration::ZERO, &mut bell).unwrap(),
        Some(Incoming::Slot(1))
    );
}

#[test]
fn an_answer_to_another_request_is_refused() {
    let (_server, mut client) = pair(small());
    client.send(b"q");
    let w = client.region().words();
    w[word::RESP_SEQ].store(7, Ordering::SeqCst);
    let e = client.wait(Duration::ZERO, &mut NoBell).unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::InvalidData);
}

/// A bell for a server whose client is hostile: never rings, times out.
struct Silent;

impl Bell for Silent {
    fn ring(&mut self) -> io::Result<()> {
        Ok(())
    }
    fn sleep(&mut self, _: Duration) -> io::Result<Wake> {
        thread::yield_now();
        Ok(Wake::TimedOut)
    }
}

/// A hostile client writes random words over the whole segment while the
/// server serves: the server never reads beyond a slot, never panics, and
/// every request it copies has a length within the slot.
fn hostile(seed: u64, rounds: usize) {
    let layout = small();
    let region = Arc::new(HeapRegion::new(layout.size()));
    let mut server = ServerEnd::new(Arc::clone(&region), layout);
    let stop = Arc::new(AtomicBool::new(false));
    let writer = {
        let region = Arc::clone(&region);
        let stop = Arc::clone(&stop);
        thread::spawn(move || {
            let mut x = seed | 1;
            let w = region.words();
            while !stop.load(Ordering::Relaxed) {
                // xorshift: cheap, and different patterns per seed.
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let i = (x as usize >> 3) % w.len();
                let v = match x % 4 {
                    0 => x,
                    1 => x % 200,
                    2 => u64::MAX,
                    _ => 0,
                };
                w[i].store(v, Ordering::Relaxed);
                // Bump the request number often, so the server reads.
                w[word::REQ_SEQ].fetch_add(1, Ordering::Release);
                if cfg!(miri) {
                    thread::yield_now();
                }
            }
        })
    };
    let mut buf = Vec::new();
    let mut seen = 0;
    while seen < rounds {
        match server.wait(Duration::from_micros(50), &mut Silent, || {}) {
            Ok(Some(Incoming::Slot(len))) => {
                assert!(len <= layout.request());
                server.read_request(len, &mut buf);
                assert_eq!(buf.len(), len);
                server.respond(&buf[..len.min(16)]);
            }
            Ok(Some(Incoming::OnSocket)) => {}
            Ok(None) => {}
            Err(e) => assert_eq!(e.kind(), io::ErrorKind::InvalidData),
        }
        seen += 1;
    }
    stop.store(true, Ordering::Relaxed);
    writer.join().unwrap();
}

#[test]
fn a_hostile_writer_cannot_hurt_the_server() {
    hostile(0x9e37_79b9_7f4a_7c15, scaled(20_000));
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: if cfg!(miri) { 2 } else { 16 },
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn hostile_writers_with_other_seeds(seed: u64) {
        hostile(seed, scaled(5_000));
    }

    #[test]
    fn copies_are_exact(bytes in prop::collection::vec(any::<u8>(), 0..200), junk: u64) {
        let region = HeapRegion::new(256);
        for w in region.words() {
            w.store(junk, Ordering::Relaxed);
        }
        copy_in(region.words(), 8, &bytes);
        let mut out = vec![1, 2, 3];
        copy_out(region.words(), 8, bytes.len(), &mut out);
        prop_assert_eq!(out, bytes);
    }
}
