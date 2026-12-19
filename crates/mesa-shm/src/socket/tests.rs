use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

#[cfg(unix)]
use std::os::unix::net::UnixListener;
#[cfg(windows)]
use uds_windows::UnixListener;

use super::*;
use crate::mailbox::Incoming;

/// A listener in a fresh directory, and its path.
fn listen(dir: &Path) -> (UnixListener, std::path::PathBuf) {
    let path = dir.join("s.sock");
    (UnixListener::bind(&path).unwrap(), path)
}

/// Accepts one connection and serves it over shared memory: answers each
/// request with the request, or with `big` bytes if it starts with `MB`.
fn echo_server(listener: UnixListener, spin: Duration, big: usize) -> thread::JoinHandle<u32> {
    thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut hello = [0u8; HELLO_LEN];
        (&stream).read_exact(&mut hello).unwrap();
        let mut end = accept(&stream, &hello, Layout::DEFAULT).unwrap();
        let mut bell = SocketBell::new(&stream);
        let mut req = Vec::new();
        let mut calls = 0;
        while let Some(incoming) = end.wait(spin, &mut bell, || {}).unwrap() {
            match incoming {
                Incoming::Slot(len) => end.read_request(len, &mut req),
                Incoming::OnSocket => {
                    // The test's frames say their length in bytes 4..8.
                    let mut head = [0u8; 8];
                    read_frame_start(&stream, &mut head).unwrap();
                    let len = u32::from_be_bytes(head[4..8].try_into().unwrap()) as usize;
                    req = head.to_vec();
                    req.resize(len, 0);
                    read_frame_rest(&stream, &mut req[8..]).unwrap();
                }
            }
            let resp = if req.starts_with(b"MB") {
                let mut r = vec![b'M'; big];
                r[4..8].copy_from_slice(&(big as u32).to_be_bytes());
                r
            } else {
                req.clone()
            };
            let sent = end.respond(&resp);
            if sent.ring {
                bell.ring().unwrap();
            }
            if sent.on_socket {
                write_frame(&stream, &resp).unwrap();
            }
            calls += 1;
        }
        calls
    })
}

/// One call from the client's side.
fn call(
    end: &mut ClientEnd<Segment>,
    stream: &UnixStream,
    spin: Duration,
    frame: &[u8],
) -> Vec<u8> {
    let mut bell = SocketBell::new(stream);
    let sent = end.send(frame);
    if sent.ring {
        bell.ring().unwrap();
    }
    if sent.on_socket {
        write_frame(stream, frame).unwrap();
    }
    let mut out = Vec::new();
    match end.wait(spin, &mut bell).unwrap().expect("an answer") {
        Incoming::Slot(len) => end.read_response(len, &mut out),
        Incoming::OnSocket => {
            let mut head = [0u8; 8];
            read_frame_start(stream, &mut head).unwrap();
            let len = u32::from_be_bytes(head[4..8].try_into().unwrap()) as usize;
            out = head.to_vec();
            out.resize(len, 0);
            read_frame_rest(stream, &mut out[8..]).unwrap();
        }
    }
    out
}

fn frame(tag: &[u8; 2], len: usize, fill: u8) -> Vec<u8> {
    let mut f = vec![fill; len];
    f[..2].copy_from_slice(tag);
    f[2..4].copy_from_slice(&[0, 0]);
    f[4..8].copy_from_slice(&(len as u32).to_be_bytes());
    f
}

fn calls_over_a_real_segment(spin: Duration) {
    let dir = tempfile::tempdir().unwrap();
    let (listener, path) = listen(dir.path());
    let big = 300_000;
    let server = echo_server(listener, spin, big);
    let stream = UnixStream::connect(&path).unwrap();
    let mut end = connect(&stream).unwrap();
    assert_eq!(end.layout(), Layout::DEFAULT);
    let n = 60;
    for i in 0..n {
        let small = frame(b"MS", 40 + i, i as u8);
        assert_eq!(call(&mut end, &stream, spin, &small), small);
        // Larger than the request slot: over the socket, and back.
        let large = frame(b"ML", 70_000, i as u8);
        assert_eq!(call(&mut end, &stream, spin, &large), large);
        // A small request with a response larger than its slot.
        let got = call(&mut end, &stream, spin, &frame(b"MB", 8, 0));
        assert_eq!(got.len(), big);
    }
    if end.close() {
        SocketBell::new(&stream).ring().unwrap();
    }
    assert_eq!(server.join().unwrap(), 3 * n as u32);
}

#[test]
fn calls_go_through_a_real_segment_with_bells() {
    calls_over_a_real_segment(Duration::ZERO);
}

#[test]
fn calls_go_through_a_real_segment_with_spinning() {
    calls_over_a_real_segment(Duration::from_micros(50));
}

#[test]
fn a_server_without_shared_memory_is_named() {
    let dir = tempfile::tempdir().unwrap();
    let (listener, path) = listen(dir.path());
    let t = thread::spawn(move || {
        // An old server: it reads a whole request header, the magic is not
        // MESA, so it closes.
        let (stream, _) = listener.accept().unwrap();
        let mut hello = [0u8; HELLO_LEN];
        let _ = (&stream).read_exact(&mut hello);
        drop(stream);
    });
    let stream = UnixStream::connect(&path).unwrap();
    let e = connect(&stream).err().expect("refused");
    assert_eq!(e.kind(), io::ErrorKind::Unsupported, "{e}");
    t.join().unwrap();
}

#[test]
fn a_hello_of_another_version_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (listener, path) = listen(dir.path());
    let t = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut hello = [0u8; HELLO_LEN];
        (&stream).read_exact(&mut hello).unwrap();
        accept(&stream, &hello, Layout::DEFAULT)
            .err()
            .expect("refused")
    });
    let stream = UnixStream::connect(&path).unwrap();
    let mut hello = HELLO;
    hello[5] = 2;
    (&stream).write_all(&hello).unwrap();
    let mut head = [0u8; REPLY];
    (&stream).read_exact(&mut head).unwrap();
    assert_eq!(&head[..4], b"MSHM");
    assert_eq!(head[6], 1, "status: not possible");
    assert_eq!(t.join().unwrap().kind(), io::ErrorKind::InvalidData);
}

#[test]
fn a_client_that_closes_ends_the_server_soon() {
    let dir = tempfile::tempdir().unwrap();
    let (listener, path) = listen(dir.path());
    let server = echo_server(listener, Duration::ZERO, 8);
    let stream = UnixStream::connect(&path).unwrap();
    let mut end = connect(&stream).unwrap();
    let f = frame(b"MS", 16, 1);
    assert_eq!(call(&mut end, &stream, Duration::ZERO, &f), f);
    // Let the server go to sleep, then end without closing the socket.
    thread::sleep(Duration::from_millis(50));
    let start = Instant::now();
    if end.close() {
        SocketBell::new(&stream).ring().unwrap();
    }
    assert_eq!(server.join().unwrap(), 1);
    assert!(start.elapsed() < Duration::from_secs(2));
    drop(stream);
}

#[test]
fn a_client_that_vanishes_ends_the_server_soon() {
    let dir = tempfile::tempdir().unwrap();
    let (listener, path) = listen(dir.path());
    let server = echo_server(listener, Duration::ZERO, 8);
    let stream = UnixStream::connect(&path).unwrap();
    let end = connect(&stream).unwrap();
    thread::sleep(Duration::from_millis(50));
    let start = Instant::now();
    // No closed flag: only the socket ends.
    drop(end);
    drop(stream);
    // Never hang the test run: wait for the server in another thread.
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || tx.send(server.join().unwrap()));
    let calls = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("the server ends within 5 s after the socket ended");
    assert_eq!(calls, 0);
    assert!(start.elapsed() < Duration::from_secs(5));
}
