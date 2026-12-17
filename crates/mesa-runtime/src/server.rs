//! The server: one thread accepts connections, each connection has its
//! own thread, transactions go to the writer thread (concept, section 6).

use std::io::{self, Read};
use std::path::PathBuf;

use mesa_clock::Clock;
use mesa_proto::frame::REQUEST_HEADER_LEN;

use crate::dispatch::{Checked, Dispatcher};
use crate::service::Service;
use crate::transport::{Connection, Transport, UnixSocket};
use crate::{IdKeys, Store};

/// The settings of a server. Generated code fills them from `mesa.toml`
/// and the command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerConfig {
    pub socket: PathBuf,
    pub data_dir: PathBuf,
    pub map_size: usize,
    /// The largest request payload; in the MVP always
    /// [`crate::DEFAULT_MAX_REQUEST`].
    pub max_request: u32,
}

/// Serves one connection until the peer closes it or breaks the protocol.
pub fn serve_connection<S: Service>(
    mut conn: impl Connection,
    dispatcher: &Dispatcher<S>,
) -> io::Result<()> {
    loop {
        let mut head = [0u8; REQUEST_HEADER_LEN];
        if !read_full(&mut conn, &mut head)? {
            return Ok(());
        }
        let header = match dispatcher.check_header(&head) {
            Checked::Call(h) => h,
            Checked::Refuse(response) => {
                conn.write_all(&response.to_frame())?;
                conn.flush()?;
                return conn.finish();
            }
            Checked::Drop => return Ok(()),
        };
        let mut payload = vec![0u8; header.len as usize];
        conn.read_exact(&mut payload)?;
        let response = dispatcher.call(&header, &payload);
        conn.write_all(&response.to_frame())?;
        conn.flush()?;
    }
}

/// Fills `buf`; false if the stream ended before the first byte.
fn read_full(conn: &mut impl Read, buf: &mut [u8]) -> io::Result<bool> {
    let mut filled = 0;
    while filled < buf.len() {
        match conn.read(&mut buf[filled..]) {
            Ok(0) if filled == 0 => return Ok(false),
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

/// Accepts connections forever, one thread each.
pub fn serve<S: Service, T: Transport>(
    transport: &T,
    dispatcher: &Dispatcher<S>,
) -> io::Result<()> {
    loop {
        let (conn, _peer) = transport.accept()?;
        let dispatcher = dispatcher.clone();
        std::thread::Builder::new()
            .name("mesa-conn".into())
            .spawn(move || {
                if let Err(e) = serve_connection(conn, &dispatcher)
                    && e.kind() != io::ErrorKind::UnexpectedEof
                {
                    eprintln!("mesa: Verbindung beendet: {e}");
                }
            })?;
    }
}

/// Starts a server: checks the socket path, opens or creates the store,
/// starts the writer thread, binds the socket and serves. Returns only on
/// an error, as a German message.
pub fn run<S: Service, C: Clock>(config: &ServerConfig, clock: C) -> Result<(), String> {
    crate::transport::check_socket_path(&config.socket)?;
    let store = Store::open(
        &config.data_dir,
        config.map_size,
        &S::SPEC,
        clock,
        IdKeys::Random,
    )
    .map_err(|e| format!("{}: {e}", config.data_dir.display()))?;
    let (dispatcher, _writer) = Dispatcher::<S>::start(store, config.max_request);
    let socket = UnixSocket::bind(&config.socket)?;
    eprintln!(
        "mesa: bereit auf {} (Daten in {})",
        config.socket.display(),
        config.data_dir.display()
    );
    serve(&socket, &dispatcher).map_err(|e| format!("{}: {e}", config.socket.display()))
}
