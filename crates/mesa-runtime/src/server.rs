//! The server: one thread accepts connections, each connection has its
//! own thread, transactions go to the writer thread (concept, section 6).
//!
//! A connection reads into a buffer of its own: header and payload of a
//! frame usually arrive with one system call, and several frames in one
//! read (pipelining) are answered one after the other. Each response is
//! encoded into a reused buffer and written with one call. Before a read
//! or write blocks, the connection spins for a short budget (ADR 0017).
//!
//! A client that begins with `MSHM` instead of a frame asks for shared
//! memory (`spec/protocol.md`, section 7); the connection then goes on in
//! [`crate::shm`].

use std::io;
use std::path::PathBuf;
use std::time::Duration;

use mesa_clock::Clock;
use mesa_proto::frame::REQUEST_HEADER_LEN;
use mesa_proto::stream::Waiting;

use crate::dispatch::{Checked, Dispatcher, GroupLimit, ReadSlot};
use crate::service::Service;
use crate::transport::{Connection, Transport, UnixSocket};
use crate::{IdKeys, Migration, RtError, Store};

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
    /// How long a connection spins before a read or write blocks; zero
    /// never spins ([`crate::DEFAULT_SPIN`], ADR 0017).
    pub spin: Duration,
    /// How many transactions one commit may take ([`GroupLimit::DEFAULT`],
    /// ADR 0023).
    pub group: GroupLimit,
}

/// The size of the read buffer of a connection, and of the response
/// buffer it keeps between calls.
const BUFFER: usize = 64 << 10;

/// The bytes read from a connection and not yet consumed.
struct Input {
    buf: Vec<u8>,
    start: usize,
    end: usize,
}

impl Input {
    fn new() -> Input {
        Input {
            buf: vec![0; BUFFER],
            start: 0,
            end: 0,
        }
    }

    /// Reads until `need` bytes are buffered. False if the stream ended
    /// with nothing buffered; an end in the middle of a frame is an error.
    /// The buffer grows only to the size of one frame, whose header has
    /// been checked against the limit before.
    fn fill<C: Connection>(
        &mut self,
        conn: &mut C,
        need: usize,
        waiting: &Waiting,
        slot: &mut ReadSlot<'_>,
    ) -> io::Result<bool> {
        while self.end - self.start < need {
            if self.start + need > self.buf.len() {
                self.buf.copy_within(self.start..self.end, 0);
                self.end -= self.start;
                self.start = 0;
                if need > self.buf.len() {
                    self.buf.resize(need, 0);
                }
            }
            // Before the connection blocks, it frees its read transaction
            // (ADR 0019).
            let n = waiting.read_then(
                conn,
                &mut self.buf[self.end..],
                |c: &C, on| c.set_nonblocking(on),
                || slot.release(),
            )?;
            if n == 0 {
                return if self.end == self.start {
                    Ok(false)
                } else {
                    Err(io::ErrorKind::UnexpectedEof.into())
                };
            }
            self.end += n;
        }
        Ok(true)
    }

    fn get(&self, len: usize) -> &[u8] {
        &self.buf[self.start..self.start + len]
    }

    /// How many bytes are buffered and not yet consumed.
    fn buffered(&self) -> usize {
        self.end - self.start
    }

    fn consume(&mut self, len: usize) {
        self.start += len;
        if self.start == self.end {
            self.start = 0;
            self.end = 0;
            if self.buf.len() > BUFFER {
                self.buf = vec![0; BUFFER];
            }
        }
    }
}

/// Serves one connection until the peer closes it or breaks the protocol.
pub fn serve_connection<S: Service, C: Connection>(
    mut conn: C,
    dispatcher: &Dispatcher<S>,
    spin: Duration,
) -> io::Result<()> {
    let waiting = Waiting::new(spin);
    let switch = |c: &C, on: bool| c.set_nonblocking(on);
    waiting.prepare(&conn, switch)?;
    let mut input = Input::new();
    let mut out = Vec::with_capacity(BUFFER);
    // The read transaction of this connection between its queries.
    let mut slot = ReadSlot::new();
    // Shared memory: the first four bytes say so (section 7.1).
    if !input.fill(&mut conn, mesa_shm::MAGIC.len(), &waiting, &mut slot)? {
        return Ok(());
    }
    if input.get(mesa_shm::MAGIC.len()) == mesa_shm::MAGIC {
        if !input.fill(&mut conn, mesa_shm::HELLO.len(), &waiting, &mut slot)? {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let hello: [u8; mesa_shm::HELLO_LEN] = input
            .get(mesa_shm::HELLO_LEN)
            .try_into()
            .expect("a whole hello");
        input.consume(mesa_shm::HELLO_LEN);
        // The client waits for the reply; anything before it breaks the
        // protocol, and a transport without a Unix socket has no shared
        // memory: both end the connection.
        return match conn.unix_stream() {
            Some(stream) if input.buffered() == 0 => {
                crate::shm::serve(stream, &hello, dispatcher, spin)
            }
            _ => Ok(()),
        };
    }
    loop {
        if !input.fill(&mut conn, REQUEST_HEADER_LEN, &waiting, &mut slot)? {
            return Ok(());
        }
        let head: &[u8; REQUEST_HEADER_LEN] = input
            .get(REQUEST_HEADER_LEN)
            .try_into()
            .expect("a whole header");
        let header = match dispatcher.check_header(head) {
            Checked::Call(h) => h,
            Checked::Refuse(response) => {
                out.clear();
                response.write_frame(&mut out);
                waiting.write_all(&mut conn, &out, switch)?;
                conn.flush()?;
                return conn.finish();
            }
            Checked::Drop => return Ok(()),
        };
        let total = REQUEST_HEADER_LEN + header.len as usize;
        if !input.fill(&mut conn, total, &waiting, &mut slot)? {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        out.clear();
        dispatcher.call_in(
            &header,
            &input.get(total)[REQUEST_HEADER_LEN..],
            &mut out,
            &mut slot,
        );
        input.consume(total);
        waiting.write_all(&mut conn, &out, switch)?;
        if out.capacity() > BUFFER {
            out = Vec::with_capacity(BUFFER);
        }
    }
}

/// Accepts connections forever, one thread each.
pub fn serve<S: Service, T: Transport>(
    transport: &T,
    dispatcher: &Dispatcher<S>,
    spin: Duration,
) -> io::Result<()> {
    loop {
        let (conn, _peer) = transport.accept()?;
        let dispatcher = dispatcher.clone();
        std::thread::Builder::new()
            .name("mesa-conn".into())
            .spawn(move || {
                if let Err(e) = serve_connection(conn, &dispatcher, spin)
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
    let (dispatcher, _writer) =
        Dispatcher::<S>::start_grouped(store, config.max_request, config.group);
    let socket = UnixSocket::bind(&config.socket)?;
    eprintln!(
        "mesa: bereit auf {} (Daten in {})",
        config.socket.display(),
        config.data_dir.display()
    );
    serve(&socket, &dispatcher, config.spin)
        .map_err(|e| format!("{}: {e}", config.socket.display()))
}

/// Turns the store in `config.data_dir` from format version 1 into 2
/// (`spec/storage.md`, section 8), with the server stopped. Returns what
/// was done, or a German message; on any error nothing is changed.
pub fn migrate<S: Service>(config: &ServerConfig) -> Result<String, String> {
    let dir = config.data_dir.display();
    if crate::transport::connect(&config.socket).is_ok() {
        return Err(format!(
            "unter {} antwortet ein Server; beende ihn vor der Migration",
            config.socket.display()
        ));
    }
    let found = Store::open_for_migration(
        &config.data_dir,
        config.map_size,
        &S::SPEC,
        mesa_clock::SystemClock,
    )
    .map_err(|e| format!("{dir}: {e}"))?;
    let mut store = match found {
        Migration::Current => {
            return Ok(format!(
                "{dir} hat schon Formatversion {}; nichts zu tun",
                crate::FORMAT_VERSION
            ));
        }
        Migration::Format1(store) => store,
    };
    let dbs = S::dbs(&store);
    store
        .migrate(|w| S::migrate_values(&dbs, w))
        .map_err(|e| match e {
            RtError::Lmdb(mesa_lmdb::Error::MapFull) => format!(
                "{dir}: die Datenbank ist für die Migration zu klein; \
                 nichts wurde geändert, versuche es mit einem größeren --map-size"
            ),
            e => format!("{dir}: {e}; nichts wurde geändert"),
        })?;
    Ok(format!(
        "{dir} ist auf Formatversion {} umgestellt",
        crate::FORMAT_VERSION
    ))
}

/// The `main` of a generated server: the defaults from `mesa.toml`,
/// overridden by `--socket`, `--data-dir`, `--map-size`, `--spin-us`,
/// `--group-max` and `--group-bytes`.
/// With `--migrate` it turns the store into the current format version and
/// ends (`spec/storage.md`, section 8).
pub fn main<S: Service>(name: &str, defaults: ServerConfig) -> std::process::ExitCode {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let migrating = args.iter().any(|a| a == "--migrate");
    args.retain(|a| a != "--migrate");
    let usage = format!(
        "Aufruf: {name} [--socket <pfad>] [--data-dir <pfad>] [--map-size <größe>] \
         [--spin-us <µs>] [--group-max <n>] [--group-bytes <größe>] [--migrate]\n\n\
         Standard: --socket {} --data-dir {} --map-size {} --spin-us {} --group-max {} \
         --group-bytes {}\n\
         --spin-us: so lange wartet eine Verbindung aktiv, bevor sie blockiert; 0 schaltet das ab\n\
         --group-max, --group-bytes: so viele wartende Transaktionen bzw. Bytes ihrer Parameter \
         übernimmt ein gemeinsamer Commit höchstens; --group-max 1 übernimmt jede einzeln\n\
         --migrate: stellt bei gestopptem Server eine Datenbank von Formatversion 1 auf {} um \
         und endet; vorher eine Kopie des Datenverzeichnisses anlegen",
        defaults.socket.display(),
        defaults.data_dir.display(),
        defaults.map_size,
        defaults.spin.as_micros(),
        defaults.group.max_txns,
        defaults.group.max_bytes,
        crate::FORMAT_VERSION
    );
    match parse_args(defaults, &args) {
        Ok(Some(config)) if migrating => match migrate::<S>(&config) {
            Ok(message) => {
                eprintln!("{name}: {message}");
                std::process::ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("{name}: {message}");
                std::process::ExitCode::from(1)
            }
        },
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
            "--spin-us" => {
                let v = value()?;
                let us: u64 = v
                    .parse()
                    .map_err(|_| format!("`{v}` ist keine Zahl von Mikrosekunden"))?;
                config.spin = Duration::from_micros(us);
            }
            "--group-max" => {
                let v = value()?;
                config.group.max_txns = v
                    .parse()
                    .ok()
                    .filter(|&n: &usize| n > 0)
                    .ok_or_else(|| format!("`{v}` ist keine Zahl von Transaktionen ab 1"))?;
            }
            "--group-bytes" => {
                let v = value()?;
                config.group.max_bytes =
                    parse_size(v).ok_or_else(|| format!("`{v}` ist keine Größe wie 4MiB"))?;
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
