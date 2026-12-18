//! Transports (ADR 0011): only Unix sockets in the MVP, from `std` on
//! Unix and from `uds_windows` on Windows. The protocol above does not
//! depend on the transport; [`Transport`] is the seam for later ones.

use std::io::{self, Read, Write};
use std::path::Path;

/// A description of the peer of a connection. Nobody evaluates it in the
/// MVP; roles will need the identity of the caller (ADR 0011).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub description: String,
}

/// A byte-stream connection of a transport.
pub trait Connection: Read + Write + Send + 'static {
    /// Switches between blocking and non-blocking reads and writes, for
    /// the spin before blocking (ADR 0017).
    fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()>;

    /// Ends the connection after a refusal (`BadHeader`, `LimitExceeded`):
    /// the answer is already written. Closing a socket with unread input
    /// makes the system reset the connection, and the peer may then lose
    /// the answer; so the write side is shut first and the unread rest of
    /// the request is drained, for a short time and up to a limit.
    fn finish(&mut self) -> io::Result<()>;

    /// The Unix socket under this connection, for shared memory
    /// (`spec/protocol.md`, section 7): the handshake, the bell and frames
    /// that do not fit into a slot. `None` for transports without it.
    fn unix_stream(&mut self) -> Option<&mut UnixStream> {
        None
    }
}

/// Accepts byte-stream connections.
pub trait Transport {
    type Conn: Connection;

    fn accept(&self) -> io::Result<(Self::Conn, Peer)>;
}

#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

/// The longest socket path in bytes: `sun_path` holds 108 bytes on Linux
/// and Windows (104 on macOS and the BSDs), including the final zero.
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd"
))]
pub const MAX_SOCKET_PATH: usize = 103;
/// The longest socket path in bytes: `sun_path` holds 108 bytes on Linux
/// and Windows (104 on macOS and the BSDs), including the final zero.
#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd"
)))]
pub const MAX_SOCKET_PATH: usize = 107;

/// Checks the length of a socket path before binding it.
pub fn check_socket_path(path: &Path) -> Result<(), String> {
    let len = path.as_os_str().len();
    if len > MAX_SOCKET_PATH {
        Err(format!(
            "der Socketpfad {} ist {len} Bytes lang, erlaubt sind höchstens {MAX_SOCKET_PATH}; \
             wähle einen kürzeren Pfad",
            path.display()
        ))
    } else {
        Ok(())
    }
}

/// A listening Unix socket.
pub struct UnixSocket {
    listener: UnixListener,
}

impl UnixSocket {
    /// Binds `path` after checking its length. A socket file left by a
    /// server that no longer runs is removed; if a server answers on it,
    /// binding fails.
    pub fn bind(path: &Path) -> Result<UnixSocket, String> {
        check_socket_path(path)?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)
                .map_err(|e| format!("{} lässt sich nicht anlegen: {e}", dir.display()))?;
        }
        if path.exists() {
            if UnixStream::connect(path).is_ok() {
                return Err(format!("auf {} antwortet schon ein Server", path.display()));
            }
            std::fs::remove_file(path).map_err(|e| {
                format!(
                    "die alte Socketdatei {} lässt sich nicht entfernen: {e}",
                    path.display()
                )
            })?;
        }
        let listener = UnixListener::bind(path)
            .map_err(|e| format!("{} lässt sich nicht binden: {e}", path.display()))?;
        Ok(UnixSocket { listener })
    }
}

impl Transport for UnixSocket {
    type Conn = UnixStream;

    fn accept(&self) -> io::Result<(UnixStream, Peer)> {
        let (conn, addr) = self.listener.accept()?;
        Ok((
            conn,
            Peer {
                description: format!("unix:{addr:?}"),
            },
        ))
    }
}

/// How long [`Connection::finish`] waits for the rest of a refused request.
const DRAIN_TIME: std::time::Duration = std::time::Duration::from_secs(1);
/// How many bytes [`Connection::finish`] reads at most.
const DRAIN_BYTES: usize = 16 << 20;

impl Connection for UnixStream {
    fn set_nonblocking(&self, nonblocking: bool) -> io::Result<()> {
        UnixStream::set_nonblocking(self, nonblocking)
    }

    fn unix_stream(&mut self) -> Option<&mut UnixStream> {
        Some(self)
    }

    fn finish(&mut self) -> io::Result<()> {
        // The drain below waits with a timeout: blocking again.
        UnixStream::set_nonblocking(self, false)?;
        self.shutdown(std::net::Shutdown::Write)?;
        self.set_read_timeout(Some(DRAIN_TIME))?;
        let mut buf = [0u8; 8192];
        let mut drained = 0;
        while drained < DRAIN_BYTES {
            match self.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => drained += n,
            }
        }
        Ok(())
    }
}

/// Connects to a Unix socket: what the client does.
pub fn connect(path: &Path) -> io::Result<UnixStream> {
    UnixStream::connect(path)
}
