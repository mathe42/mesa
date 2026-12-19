//! Mesa through the generated client: over the socket to the release
//! server as its own process, over shared memory next to it (feature
//! `shm`), or to the dispatcher in the same process.

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use mesa_client::Exchange;
use mesa_runtime::{DEFAULT_MAX_REQUEST, Dispatcher, IdKeys, Store, SystemClock};
use todo_client::{ListsId, Priority, TodoClient, TodoRow, TodosId};

use crate::data::{MAP_SIZE, Prepared};
use crate::{Backend, Page, Row};

/// The server in the same process: frames go straight to the dispatcher
/// (as level 1 of `tests/diff`).
pub struct InProcess(pub Dispatcher<todo_server::Server>);

thread_local! {
    /// The request and response frames of calls in this thread, used again
    /// for every call (ADR 0021).
    static FRAMES: std::cell::RefCell<(Vec<u8>, Vec<u8>)> = const {
        std::cell::RefCell::new((Vec::new(), Vec::new()))
    };
}

impl Exchange for InProcess {
    fn exchange<R>(
        &self,
        request: impl FnOnce(&mut Vec<u8>) -> io::Result<()>,
        response: impl FnOnce(&[u8]) -> R,
    ) -> io::Result<R> {
        FRAMES.with(|frames| {
            let (req, out) = &mut *frames.borrow_mut();
            req.clear();
            request(req)?;
            self.0.exchange_into(req, out);
            if out.is_empty() {
                Err(io::Error::new(
                    io::ErrorKind::ConnectionAborted,
                    "keine Antwort",
                ))
            } else {
                Ok(response(out))
            }
        })
    }
}

/// The common row of a generated `TodoRow`.
pub fn todo_row(r: TodoRow) -> Row {
    Row {
        id: r.id.0,
        title: r.title,
        done: r.done,
        priority: match r.priority {
            Priority::Low => 0,
            Priority::Normal => 1,
            Priority::High => 2,
        },
        due: r.due,
        created: r.created,
    }
}

/// Mesa through the generated client, over any exchange.
pub struct Mesa<E: Exchange>(pub TodoClient<E>);

impl<E: Exchange> Backend for Mesa<E> {
    fn get_todo(&mut self, id: u64) -> Result<Option<Row>, String> {
        self.0
            .get_todo(TodosId(id))
            .map(|r| r.map(todo_row))
            .map_err(|e| format!("Mesa get_todo: {e}"))
    }

    fn open_todos(&mut self, list: u64) -> Result<Page, String> {
        let rows = self
            .0
            .open_todos(ListsId(list))
            .map_err(|e| format!("Mesa open_todos: {e}"))?;
        let truncated = rows.truncated();
        Ok(Page {
            rows: rows.rows.into_iter().map(todo_row).collect(),
            truncated,
        })
    }
}

/// A client over the socket of a running server; one connection.
pub fn over_socket(socket: &Path) -> Mesa<todo_client::SocketExchange> {
    Mesa(TodoClient::connect(socket))
}

/// A client over the socket that never spins before it blocks (ADR 0017),
/// for a server started with `--spin-us 0`.
#[cfg(feature = "spin")]
pub fn over_socket_blocking(socket: &Path) -> Mesa<todo_client::SocketExchange> {
    Mesa(TodoClient::with_exchange(
        todo_client::SocketExchange::with_spin(socket, Duration::ZERO),
    ))
}

/// A client over shared memory with the server at `socket` (ADR 0022).
#[cfg(feature = "shm")]
pub fn over_shm(socket: &Path) -> Mesa<todo_client::ShmExchange> {
    Mesa(TodoClient::with_exchange(todo_client::ShmExchange::new(
        socket,
    )))
}

/// A client over shared memory that spins `spin` before it sleeps: the
/// longer budget of O4 for calls on which the server works longer than
/// the default (ADR 0022).
#[cfg(feature = "shm")]
pub fn over_shm_spinning(socket: &Path, spin: Duration) -> Mesa<todo_client::ShmExchange> {
    Mesa(TodoClient::with_exchange(
        todo_client::ShmExchange::with_spin(socket, spin),
    ))
}

/// A client over shared memory that never spins before it sleeps, for a
/// server started with `--spin-us 0`: every wait goes through the bell.
#[cfg(feature = "shm")]
pub fn over_shm_blocking(socket: &Path) -> Mesa<todo_client::ShmExchange> {
    Mesa(TodoClient::with_exchange(
        todo_client::ShmExchange::with_spin(socket, Duration::ZERO),
    ))
}

/// The mailbox of shared memory in this process, on the heap, without
/// waiting: the client end writes the request, the server end finds it at
/// once, the dispatcher answers, the client end finds the answer at once.
/// Deterministic, so Valgrind can count the cost of the mailbox: the
/// series `kanal_*` of bench-stages (ADR 0022).
#[cfg(feature = "shm")]
pub struct InMailbox {
    dispatcher: Dispatcher<todo_server::Server>,
}

/// The ends of the mailbox and the buffers of this thread, used again for
/// every call, like the frames of [`InProcess`] (no lock per call).
#[cfg(feature = "shm")]
struct MailboxEnds {
    server: mesa_shm::ServerEnd<std::rc::Rc<mesa_shm::HeapRegion>>,
    client: mesa_shm::ClientEnd<std::rc::Rc<mesa_shm::HeapRegion>>,
    request: Vec<u8>,
    copied: Vec<u8>,
    out: Vec<u8>,
    response: Vec<u8>,
}

#[cfg(feature = "shm")]
impl MailboxEnds {
    fn new() -> MailboxEnds {
        let layout = mesa_shm::Layout::DEFAULT;
        let region = std::rc::Rc::new(mesa_shm::HeapRegion::new(layout.size()));
        let server = mesa_shm::ServerEnd::new(std::rc::Rc::clone(&region), layout);
        let client = mesa_shm::ClientEnd::open(region).expect("a fresh mailbox");
        MailboxEnds {
            server,
            client,
            request: Vec::new(),
            copied: Vec::new(),
            out: Vec::new(),
            response: Vec::new(),
        }
    }
}

#[cfg(feature = "shm")]
thread_local! {
    /// The mailbox of this thread: both ends and the buffers.
    static MAILBOX: std::cell::RefCell<Option<MailboxEnds>> =
        const { std::cell::RefCell::new(None) };
}

/// The bell of [`InMailbox`]: never needed, both ends find their frame.
#[cfg(feature = "shm")]
struct NoBell;

#[cfg(feature = "shm")]
impl mesa_shm::Bell for NoBell {
    fn ring(&mut self) -> io::Result<()> {
        Ok(())
    }

    fn sleep(&mut self, _: Duration) -> io::Result<mesa_shm::Wake> {
        Err(io::Error::other("im Postfach wartet niemand"))
    }
}

#[cfg(feature = "shm")]
impl InMailbox {
    pub fn new(dispatcher: &Dispatcher<todo_server::Server>) -> InMailbox {
        InMailbox {
            dispatcher: dispatcher.clone(),
        }
    }
}

#[cfg(feature = "shm")]
impl Exchange for InMailbox {
    fn exchange<R>(
        &self,
        request: impl FnOnce(&mut Vec<u8>) -> io::Result<()>,
        response: impl FnOnce(&[u8]) -> R,
    ) -> io::Result<R> {
        use mesa_shm::Incoming;
        MAILBOX.with(|cell| {
            let mut guard = cell.borrow_mut();
            let e = guard.get_or_insert_with(MailboxEnds::new);
            e.request.clear();
            request(&mut e.request)?;
            let unexpected = || io::Error::other("das Postfach hat den Rahmen nicht im Platz");
            e.client.send(&e.request);
            let Some(Incoming::Slot(len)) = e.server.poll()? else {
                return Err(unexpected());
            };
            e.server.read_request(len, &mut e.copied);
            self.dispatcher.exchange_into(&e.copied, &mut e.out);
            e.server.respond(&e.out);
            let Some(Incoming::Slot(len)) = e.client.wait(Duration::ZERO, &mut NoBell)? else {
                return Err(unexpected());
            };
            e.client.read_response(len, &mut e.response);
            Ok(response(&e.response))
        })
    }
}

/// The generated client through [`InMailbox`].
#[cfg(feature = "shm")]
pub fn in_mailbox(dispatcher: &Dispatcher<todo_server::Server>) -> Mesa<InMailbox> {
    Mesa(TodoClient::with_exchange(InMailbox::new(dispatcher)))
}

/// The store copy of a prepared data set, opened in this process. Clone
/// the dispatcher for more clients.
pub fn open_in_process(data: &Prepared) -> Result<Dispatcher<todo_server::Server>, String> {
    let dir = data.mesa_inproc_dir();
    let store = Store::open(
        &dir,
        MAP_SIZE,
        &<todo_server::Server as mesa_runtime::Service>::SPEC,
        SystemClock,
        IdKeys::Random,
    )
    .map_err(|e| format!("{}: {e}", dir.display()))?;
    // Only queries run here; the writer thread ends with the last clone of
    // the dispatcher.
    let (dispatcher, _writer) = Dispatcher::start(store, DEFAULT_MAX_REQUEST);
    Ok(dispatcher)
}

/// A client in the same process.
pub fn in_process(dispatcher: &Dispatcher<todo_server::Server>) -> Mesa<InProcess> {
    Mesa(TodoClient::with_exchange(InProcess(dispatcher.clone())))
}

/// The server as its own process, killed when the guard is dropped, also
/// when a benchmark or test fails.
pub struct ServerProcess {
    child: Child,
    socket: PathBuf,
}

impl ServerProcess {
    /// Starts `exe` on the server's data directory of `data` and waits
    /// until it accepts connections.
    pub fn start(exe: &Path, data: &Prepared) -> Result<ServerProcess, String> {
        ServerProcess::start_with(exe, data, &[])
    }

    /// Like [`ServerProcess::start`], with more arguments for the server.
    pub fn start_with(
        exe: &Path,
        data: &Prepared,
        extra: &[&str],
    ) -> Result<ServerProcess, String> {
        ServerProcess::start_on(exe, &data.mesa_dir(), &data.socket_path(), extra)
    }

    /// Starts `exe` on the data directory `dir` with the socket `socket`
    /// and waits until it accepts connections.
    pub fn start_on(
        exe: &Path,
        dir: &Path,
        socket: &Path,
        extra: &[&str],
    ) -> Result<ServerProcess, String> {
        if !exe.is_file() {
            return Err(format!(
                "{} fehlt; zuerst `mesa build examples/todo --release`",
                exe.display()
            ));
        }
        let socket = socket.to_path_buf();
        let _ = std::fs::remove_file(&socket);
        let child = Command::new(exe)
            .arg("--socket")
            .arg(&socket)
            .arg("--data-dir")
            .arg(dir)
            .arg("--map-size")
            .arg(MAP_SIZE.to_string())
            .args(extra)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{}: {e}", exe.display()))?;
        let mut guard = ServerProcess { child, socket };
        guard.wait_ready()?;
        Ok(guard)
    }

    pub fn socket(&self) -> &Path {
        &self.socket
    }

    /// The process ID of the server, for its CPU time.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    fn wait_ready(&mut self) -> Result<(), String> {
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            if let Ok(Some(status)) = self.child.try_wait() {
                let mut err = String::new();
                if let Some(e) = self.child.stderr.as_mut() {
                    let _ = e.read_to_string(&mut err);
                }
                return Err(format!("der Server endete beim Start ({status}): {err}"));
            }
            if mesa_runtime::connect(&self.socket).is_ok() {
                // From now on the server's messages go to our stderr, so
                // the pipe never fills up.
                if let Some(mut e) = self.child.stderr.take() {
                    std::thread::spawn(move || io::copy(&mut e, &mut io::stderr()));
                }
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err(format!(
            "der Server lauscht nach 20 s nicht auf {}",
            self.socket.display()
        ))
    }
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Mesa under write load: the generated client with request IDs of its
/// own (client number and counter; never one of the prepared data set,
/// `0xB0…`, or of `bench-stages`, `0xC3…`).
pub struct MesaWriter<E: Exchange> {
    client: TodoClient<E>,
    number: u16,
    calls: u64,
}

impl<E: Exchange> MesaWriter<E> {
    pub fn new(client: TodoClient<E>, number: u16) -> Self {
        MesaWriter {
            client,
            number,
            calls: 0,
        }
    }

    fn request_id(&mut self) -> todo_client::RequestId {
        self.calls += 1;
        let mut b = [0u8; 16];
        b[0] = 0xC7;
        b[1..3].copy_from_slice(&self.number.to_be_bytes());
        b[8..].copy_from_slice(&self.calls.to_be_bytes());
        todo_client::RequestId(b)
    }
}

impl<E: Exchange> crate::write::WriteBackend for MesaWriter<E> {
    fn add_todo(&mut self, list: u64, title: &str) -> Result<u64, String> {
        let rid = self.request_id();
        self.client
            .add_todo(rid, ListsId(list), title, Priority::Normal, None)
            .map(|t| t.0)
            .map_err(|e| e.to_string())
    }

    fn set_done(&mut self, todo: u64, done: bool) -> Result<(), String> {
        let rid = self.request_id();
        self.client
            .set_done(rid, TodosId(todo), done)
            .map_err(|e| e.to_string())
    }

    fn rename_todo(&mut self, todo: u64, title: &str) -> Result<(), String> {
        let rid = self.request_id();
        self.client
            .rename_todo(rid, TodosId(todo), title)
            .map_err(|e| e.to_string())
    }

    fn delete_todo(&mut self, todo: u64) -> Result<(), String> {
        let rid = self.request_id();
        self.client
            .delete_todo(rid, TodosId(todo))
            .map_err(|e| e.to_string())
    }

    fn read_todo(&mut self, todo: u64) -> Result<Option<(bool, String)>, String> {
        self.client
            .get_todo(TodosId(todo))
            .map(|r| r.map(|r| (r.done, r.title)))
            .map_err(|e| e.to_string())
    }
}
