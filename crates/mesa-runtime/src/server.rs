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

/// The `main` of a generated server: the defaults from `mesa.toml`,
/// overridden by `--socket`, `--data-dir` and `--map-size`.
pub fn main<S: Service>(name: &str, defaults: ServerConfig) -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = format!(
        "Aufruf: {name} [--socket <pfad>] [--data-dir <pfad>] [--map-size <größe>]\n\n\
         Standard: --socket {} --data-dir {} --map-size {}",
        defaults.socket.display(),
        defaults.data_dir.display(),
        defaults.map_size
    );
    match parse_args(defaults, &args) {
        Ok(Some(config)) => match run::<S, _>(&config, mesa_clock::SystemClock) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("{name}: {message}");
                std::process::ExitCode::from(1)
            }
        },
        Ok(None) => {
            println!("{usage}");
            std::process::ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("{name}: {message}\n\n{usage}");
            std::process::ExitCode::from(2)
        }
    }
}

/// The settings after the command line; `None` for `--help`.
pub fn parse_args(
    mut config: ServerConfig,
    args: &[String],
) -> Result<Option<ServerConfig>, String> {
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        let mut value = || {
            it.next()
                .ok_or_else(|| format!("`{arg}` braucht einen Wert"))
        };
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--socket" => config.socket = value()?.into(),
            "--data-dir" => config.data_dir = value()?.into(),
            "--map-size" => {
                let v = value()?;
                config.map_size =
                    parse_size(v).ok_or_else(|| format!("`{v}` ist keine Größe wie 1GiB"))?;
            }
            other => return Err(format!("unbekanntes Argument `{other}`")),
        }
    }
    Ok(Some(config))
}

/// A size in bytes: a number, optionally followed by `KiB`, `MiB` or `GiB`.
pub fn parse_size(s: &str) -> Option<usize> {
    let s = s.trim();
    let (digits, factor) = [("GiB", 1usize << 30), ("MiB", 1 << 20), ("KiB", 1 << 10)]
        .iter()
        .find_map(|(suffix, f)| s.strip_suffix(suffix).map(|d| (d.trim(), *f)))
        .unwrap_or((s, 1));
    digits
        .parse::<usize>()
        .ok()?
        .checked_mul(factor)
        .filter(|&n| n > 0)
}
