//! Waiting on a byte stream: spin briefly, then block (ADR 0017).
//!
//! Most of the time of a short call over a local socket goes into putting
//! a thread to sleep and waking it up again. With a spin budget, a reader
//! or writer that finds nothing to do asks again in a loop and blocks only
//! when the budget is used up. The stream is then non-blocking for good;
//! only the fallback switches it to blocking for one call and back.
//!
//! Server and client both use this; it knows nothing of sockets, only
//! [`Read`], [`Write`] and a switch for the non-blocking mode, which the
//! caller passes in (for a Unix socket `UnixStream::set_nonblocking`).

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

/// The default spin budget: 50 µs (ADR 0017, E3).
pub const DEFAULT_SPIN: Duration = Duration::from_micros(50);

/// How a stream waits for data or room: spin up to a budget, then block.
/// A budget of zero never spins, and the stream stays blocking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Waiting {
    spin: Duration,
}

impl Waiting {
    pub fn new(spin: Duration) -> Waiting {
        Waiting { spin }
    }

    pub fn spin(&self) -> Duration {
        self.spin
    }

    /// Whether the stream must be non-blocking.
    pub fn spins(&self) -> bool {
        !self.spin.is_zero()
    }

    /// Puts a fresh stream into the mode this waiting needs.
    pub fn prepare<S>(
        &self,
        s: &S,
        set_nonblocking: impl Fn(&S, bool) -> io::Result<()>,
    ) -> io::Result<()> {
        if self.spins() {
            set_nonblocking(s, true)?;
        }
        Ok(())
    }

    /// Reads at least one byte, or 0 at the end of the stream.
    pub fn read<S: Read>(
        &self,
        s: &mut S,
        buf: &mut [u8],
        set_nonblocking: impl Fn(&S, bool) -> io::Result<()>,
    ) -> io::Result<usize> {
        self.read_then(s, buf, set_nonblocking, || {})
    }

    /// Like [`Waiting::read`], and calls `before_block` right before a read
    /// that may block: after the spin budget, or every time without one.
    /// A server frees what an idle connection should not hold there
    /// (ADR 0019).
    pub fn read_then<S: Read>(
        &self,
        s: &mut S,
        buf: &mut [u8],
        set_nonblocking: impl Fn(&S, bool) -> io::Result<()>,
        mut before_block: impl FnMut(),
    ) -> io::Result<usize> {
        if !self.spins() {
            before_block();
        }
        let mut deadline = None;
        loop {
            match s.read(buf) {
                Ok(n) => return Ok(n),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && self.spins() => {
                    let end = *deadline.get_or_insert_with(|| Instant::now() + self.spin);
                    if Instant::now() >= end {
                        before_block();
                        set_nonblocking(s, false)?;
                        let n = loop {
                            match s.read(buf) {
                                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                                other => break other,
                            }
                        };
                        set_nonblocking(s, true)?;
                        return n;
                    }
                    std::hint::spin_loop();
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Writes all of `buf`.
    pub fn write_all<S: Write>(
        &self,
        s: &mut S,
        mut buf: &[u8],
        set_nonblocking: impl Fn(&S, bool) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut deadline = None;
        while !buf.is_empty() {
            match s.write(buf) {
                Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                Ok(n) => {
                    buf = &buf[n..];
                    deadline = None;
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock && self.spins() => {
                    let end = *deadline.get_or_insert_with(|| Instant::now() + self.spin);
                    if Instant::now() >= end {
                        set_nonblocking(s, false)?;
                        let r = s.write_all(buf);
                        set_nonblocking(s, true)?;
                        return r;
                    }
                    std::hint::spin_loop();
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// A stream that refuses `busy` times before it delivers, and records
    /// the switches of its mode.
    struct Busy {
        busy: usize,
        data: Vec<u8>,
        blocking: Cell<bool>,
        switches: Cell<usize>,
    }

    impl Busy {
        fn new(busy: usize, data: &[u8]) -> Busy {
            Busy {
                busy,
                data: data.to_vec(),
                blocking: Cell::new(false),
                switches: Cell::new(0),
            }
        }

        fn ready(&mut self) -> io::Result<()> {
            if self.blocking.get() || self.busy == 0 {
                Ok(())
            } else {
                self.busy -= 1;
                Err(io::ErrorKind::WouldBlock.into())
            }
        }
    }

    impl Read for Busy {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            self.ready()?;
            let n = buf.len().min(self.data.len());
            buf[..n].copy_from_slice(&self.data[..n]);
            self.data.drain(..n);
            Ok(n)
        }
    }

    impl Write for Busy {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.ready()?;
            let n = buf.len().min(3);
            self.data.extend_from_slice(&buf[..n]);
            // Busy again after every partial write.
            self.busy = 2;
            Ok(n)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    fn switch(s: &Busy, nonblocking: bool) -> io::Result<()> {
        s.blocking.set(!nonblocking);
        s.switches.set(s.switches.get() + 1);
        Ok(())
    }

    #[test]
    fn a_short_wait_is_spun_without_blocking() {
        let w = Waiting::new(Duration::from_secs(10));
        let mut s = Busy::new(100, b"abc");
        let mut buf = [0u8; 8];
        assert_eq!(w.read(&mut s, &mut buf, switch).unwrap(), 3);
        assert_eq!(&buf[..3], b"abc");
        assert_eq!(s.switches.get(), 0, "never switched to blocking");
    }

    #[test]
    fn after_the_budget_it_blocks_once_and_switches_back() {
        let w = Waiting::new(Duration::from_nanos(1));
        let mut s = Busy::new(usize::MAX, b"xyz");
        let mut buf = [0u8; 8];
        assert_eq!(w.read(&mut s, &mut buf, switch).unwrap(), 3);
        assert_eq!(s.switches.get(), 2);
        assert!(!s.blocking.get(), "non-blocking again");
    }

    #[test]
    fn before_blocking_the_hook_runs() {
        let mut calls = 0;
        let w = Waiting::new(Duration::from_secs(10));
        let mut s = Busy::new(100, b"abc");
        let mut buf = [0u8; 8];
        w.read_then(&mut s, &mut buf, switch, || calls += 1)
            .unwrap();
        assert_eq!(calls, 0, "spun, never blocked");
        let w = Waiting::new(Duration::from_nanos(1));
        let mut s = Busy::new(usize::MAX, b"abc");
        w.read_then(&mut s, &mut buf, switch, || calls += 1)
            .unwrap();
        assert_eq!(calls, 1, "blocked once");
        let w = Waiting::new(Duration::ZERO);
        let mut s = Busy::new(0, b"abc");
        w.read_then(&mut s, &mut buf, switch, || calls += 1)
            .unwrap();
        assert_eq!(calls, 2, "without a budget every read may block");
    }

    #[test]
    fn without_a_budget_errors_pass_through() {
        let w = Waiting::new(Duration::ZERO);
        let mut s = Busy::new(1, b"");
        let mut buf = [0u8; 8];
        let e = w.read(&mut s, &mut buf, switch).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(s.switches.get(), 0);
    }

    #[test]
    fn partial_writes_are_completed() {
        let w = Waiting::new(Duration::from_secs(10));
        let mut s = Busy::new(5, b"");
        w.write_all(&mut s, b"hello world", switch).unwrap();
        assert_eq!(s.data, b"hello world");
        let w = Waiting::new(Duration::from_nanos(1));
        let mut s = Busy::new(usize::MAX, b"");
        w.write_all(&mut s, b"0123456789", switch).unwrap();
        assert_eq!(s.data, b"0123456789");
        assert!(!s.blocking.get());
    }
}
