//! The crash test (MVP concept, section 9): write load against a real
//! `todo-server`, the server killed hard in the middle, then the
//! invariants of the store and the replay of every confirmed request.
//!
//! - [`load`] runs threads of random writes, each on its own lists, and
//!   records every request frame with its response (or none, if the
//!   connection broke): the [`Journal`].
//! - [`check_store`] opens the data directory of the stopped server and
//!   checks: indexes match their tables exactly, references hold, every
//!   effect is in the store exactly when its request ID is in `_requests`
//!   (no half transactions), every confirmed response is stored byte for
//!   byte, the `auto` counters and the last time fit the stored entries.
//! - [`replay`] sends every request of the journal again to the restarted
//!   server: a confirmed one gets the same response byte for byte, an
//!   open one the stored response if there is one.
//!
//! The binaries `crash-load` and `crash-check` wrap these functions for
//! the manual test (examples/todo/README.md).

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{Read, Write as _};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use mesa_client::Exchange;
use mesa_clock::ManualClock;
use mesa_proto::frame::{RESPONSE_HEADER_LEN, RequestId, ResponseHeader, Status};
use mesa_runtime::{IdKeys, Store, index_entries, table_rows, unique_entries};
use todo_client::{
    Error, ListsId, Priority, ShmExchange, SocketExchange, TodoClient, TodosId, method as m,
};
use todo_server::{
    Dbs, ListsRow, TodosRow, lists_by_title_key, lists_by_title_value, todos_by_list_key,
    todos_by_list_value,
};

use crate::MAP_SIZE;

/// One request of the load: its frame and the response frame, `None` if
/// the connection broke before an answer (the request is "open").
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub round: u32,
    pub thread: u32,
    pub request: Vec<u8>,
    pub response: Option<Vec<u8>>,
}

impl Entry {
    pub fn request_id(&self) -> RequestId {
        RequestId(self.request[20..36].try_into().expect("a request header"))
    }

    pub fn method(&self) -> u32 {
        u32::from_be_bytes(self.request[6..10].try_into().expect("a request header"))
    }

    fn payload(&self) -> &[u8] {
        &self.request[mesa_proto::frame::REQUEST_HEADER_LEN..]
    }
}

/// All requests of all rounds, in the order of each thread.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Journal {
    pub entries: Vec<Entry>,
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) {
        return Err(format!("ungerade Zahl von Hexziffern: {s}"));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

impl Journal {
    /// The next round number.
    pub fn next_round(&self) -> u32 {
        self.entries.iter().map(|e| e.round + 1).max().unwrap_or(0)
    }

    /// Text: one line per request, `<round> <thread> <request> <response|->`
    /// with the frames in hex.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        for e in &self.entries {
            let response = e.response.as_deref().map_or_else(|| "-".into(), hex);
            out.push_str(&format!(
                "{} {} {} {response}\n",
                e.round,
                e.thread,
                hex(&e.request)
            ));
        }
        out
    }

    pub fn from_text(text: &str) -> Result<Journal, String> {
        let mut entries = Vec::new();
        for (n, line) in text
            .lines()
            .enumerate()
            .filter(|(_, l)| !l.trim().is_empty())
        {
            let bad = |what: &str| format!("Journal, Zeile {}: {what}", n + 1);
            let parts: Vec<&str> = line.split(' ').collect();
            let [round, thread, request, response] = parts.as_slice() else {
                return Err(bad("vier Felder erwartet"));
            };
            let request = unhex(request).map_err(|e| bad(&e))?;
            if request.len() < mesa_proto::frame::REQUEST_HEADER_LEN {
                return Err(bad("Anfrage kürzer als ihr Kopf"));
            }
            entries.push(Entry {
                round: round.parse().map_err(|_| bad("Runde"))?,
                thread: thread.parse().map_err(|_| bad("Thread"))?,
                request,
                response: match *response {
                    "-" => None,
                    r => Some(unhex(r).map_err(|e| bad(&e))?),
                },
            });
        }
        Ok(Journal { entries })
    }

    pub fn read(path: &Path) -> Result<Journal, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Journal::from_text(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Journal::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn write(&self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.to_text()).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn confirmed(&self) -> usize {
        self.entries.iter().filter(|e| e.response.is_some()).count()
    }

    pub fn open(&self) -> usize {
        self.entries.len() - self.confirmed()
    }
}

/// An exchange that records every frame.
struct Recording<E> {
    inner: E,
    log: Arc<Log>,
}

type Log = Mutex<Vec<(Vec<u8>, Option<Vec<u8>>)>>;

impl<E: Exchange> Exchange for Recording<E> {
    fn exchange<R>(
        &self,
        request: impl FnOnce(&mut Vec<u8>) -> std::io::Result<()>,
        response: impl FnOnce(&[u8]) -> R,
    ) -> std::io::Result<R> {
        let mut sent = Vec::new();
        let mut received = None;
        let result = self.inner.exchange(
            |frame| {
                let r = request(frame);
                sent = frame.clone();
                r
            },
            |frame| {
                received = Some(frame.to_vec());
                response(frame)
            },
        );
        self.log.lock().unwrap().push((sent, received));
        result
    }
}

/// A small xorshift generator: enough for choosing operations.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// A seed from the clock, different for every thread and round.
pub fn seed(round: u32, thread: u32) -> u64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |d| d.as_nanos() as u64);
    (nanos ^ (u64::from(round) << 40) ^ (u64::from(thread) << 20)) | 1
}

/// Random writes on the lists of one thread until the connection breaks,
/// `stop` is set or `limit` has passed. Every request has a new request
/// ID; the thread ends at the first error of the connection, so at most
/// its last request is open.
fn thread_load(
    socket: &Path,
    round: u32,
    thread: u32,
    stop: &AtomicBool,
    limit: Duration,
) -> Vec<Entry> {
    let log = Arc::new(Log::default());
    // Every other thread over shared memory (ADR 0022): a killed server
    // must end those calls too, and their requests are checked the same.
    if thread % 2 == 1 {
        let client = TodoClient::with_exchange(Recording {
            inner: ShmExchange::new(socket),
            log: Arc::clone(&log),
        });
        drive(client, round, thread, stop, limit);
    } else {
        let client = TodoClient::with_exchange(Recording {
            inner: SocketExchange::new(socket),
            log: Arc::clone(&log),
        });
        drive(client, round, thread, stop, limit);
    }
    let log = std::mem::take(&mut *log.lock().unwrap());
    log.into_iter()
        .map(|(request, response)| Entry {
            round,
            thread,
            request,
            response,
        })
        .collect()
}

/// The random writes of [`thread_load`] through `client`.
fn drive<E: Exchange>(
    client: TodoClient<E>,
    round: u32,
    thread: u32,
    stop: &AtomicBool,
    limit: Duration,
) {
    let mut rng = Rng(seed(round, thread));
    let mut lists: Vec<ListsId> = Vec::new();
    let mut todos: Vec<(ListsId, TodosId)> = Vec::new();
    let mut n = 0u32;
    let start = Instant::now();
    while !stop.load(Ordering::SeqCst) && start.elapsed() < limit {
        n += 1;
        let rid = RequestId::new();
        let pick = rng.below(100);
        let broke = if lists.is_empty() || pick < 10 {
            let title = if rng.below(30) == 0 {
                String::new()
            } else {
                format!("r{round}-t{thread}-{n}")
            };
            match client.create_list(rid, &title) {
                Ok(id) => {
                    lists.push(id);
                    false
                }
                Err(e) => matches!(e, Error::Io(_)),
            }
        } else if pick < 50 || todos.is_empty() {
            let list = lists[rng.below(lists.len() as u64) as usize];
            let priority = [Priority::Low, Priority::Normal, Priority::High][rng.below(3) as usize];
            let due = (rng.below(2) == 0).then(|| (rng.below(1 << 40)) as i64);
            match client.add_todo(rid, list, &format!("Aufgabe {n}"), priority, due) {
                Ok(id) => {
                    todos.push((list, id));
                    false
                }
                Err(e) => matches!(e, Error::Io(_)),
            }
        } else if pick < 70 {
            let (_, todo) = todos[rng.below(todos.len() as u64) as usize];
            matches!(
                client.set_done(rid, todo, rng.below(2) == 0),
                Err(Error::Io(_))
            )
        } else if pick < 80 {
            let (_, todo) = todos[rng.below(todos.len() as u64) as usize];
            matches!(
                client.rename_todo(rid, todo, &format!("umbenannt {n}")),
                Err(Error::Io(_))
            )
        } else if pick < 92 {
            let i = rng.below(todos.len() as u64) as usize;
            let (_, todo) = todos[i];
            match client.delete_todo(rid, todo) {
                Ok(()) => {
                    todos.swap_remove(i);
                    false
                }
                Err(e) => matches!(e, Error::Io(_)),
            }
        } else {
            // Often aborts with NotEmpty: aborts are stored too.
            let i = rng.below(lists.len() as u64) as usize;
            let list = lists[i];
            match client.delete_list(rid, list) {
                Ok(()) => {
                    lists.swap_remove(i);
                    false
                }
                Err(e) => matches!(e, Error::Io(_)),
            }
        };
        if broke {
            break;
        }
    }
}

/// Runs `threads` load threads against `socket` until the connection
/// breaks (the server was killed), `stop` is set or `limit` has passed.
pub fn load(
    socket: &Path,
    round: u32,
    threads: u32,
    stop: &AtomicBool,
    limit: Duration,
) -> Vec<Entry> {
    std::thread::scope(|s| {
        let handles: Vec<_> = (0..threads)
            .map(|t| s.spawn(move || thread_load(socket, round, t, stop, limit)))
            .collect();
        handles
            .into_iter()
            .flat_map(|h| h.join().expect("a load thread"))
            .collect()
    })
}

/// What [`check_store`] found.
#[derive(Debug, Default)]
pub struct Report {
    pub confirmed: usize,
    pub open: usize,
    /// Open requests whose entry is in `_requests`: they ran.
    pub open_committed: usize,
    pub lists: usize,
    pub todos: usize,
    pub last_time: Option<i64>,
    /// The stored response frames of the open requests that ran.
    pub stored_open: HashMap<RequestId, Vec<u8>>,
}

/// The decoded parts of a response frame.
fn parse_response(frame: &[u8]) -> Result<(Status, Vec<u8>), String> {
    let head: &[u8; RESPONSE_HEADER_LEN] = frame
        .get(..RESPONSE_HEADER_LEN)
        .and_then(|h| h.try_into().ok())
        .ok_or("Antwort kürzer als ihr Kopf")?;
    let h = ResponseHeader::decode(head).map_err(|e| e.to_string())?;
    Ok((h.status, frame[RESPONSE_HEADER_LEN..].to_vec()))
}

/// The state the journal says the store must have.
#[derive(Default)]
struct Model {
    lists: BTreeMap<u64, String>,
    todos: BTreeMap<u64, (u64, String, bool, Priority, Option<i64>)>,
}

fn decode<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    mesa_proto::payload::decode(bytes)
}

impl Model {
    /// Applies a request that ran with `Ok` and this result payload.
    fn apply(&mut self, e: &Entry, result: &[u8]) -> Result<(), String> {
        let p = e.payload();
        match e.method() {
            m::CREATE_LIST => {
                let (title,): (String,) = decode(p)?;
                self.lists.insert(decode(result)?, title);
            }
            m::ADD_TODO => {
                let (list, title, prio, due): (u64, String, Priority, Option<i64>) = decode(p)?;
                self.todos
                    .insert(decode(result)?, (list, title, false, prio, due));
            }
            m::SET_DONE => {
                let (todo, done): (u64, bool) = decode(p)?;
                self.todos.get_mut(&todo).ok_or("set_done ohne Aufgabe")?.2 = done;
            }
            m::RENAME_TODO => {
                let (todo, title): (u64, String) = decode(p)?;
                self.todos
                    .get_mut(&todo)
                    .ok_or("rename_todo ohne Aufgabe")?
                    .1 = title;
            }
            m::DELETE_TODO => {
                let (todo,): (u64,) = decode(p)?;
                self.todos.remove(&todo).ok_or("delete_todo ohne Aufgabe")?;
            }
            m::DELETE_LIST => {
                let (list,): (u64,) = decode(p)?;
                self.lists.remove(&list).ok_or("delete_list ohne Liste")?;
            }
            other => return Err(format!("unbekannte Methode {other:#010x} im Journal")),
        }
        Ok(())
    }
}

/// Checks the store of the stopped server in `data_dir` against the
/// journal. Every violated invariant is an error with a German message.
pub fn check_store(data_dir: &Path, journal: &Journal) -> Result<Report, String> {
    if !data_dir.join("data.mdb").is_file() {
        return Err(format!("in {} liegt keine Datenbank", data_dir.display()));
    }
    let store = Store::open(
        data_dir,
        MAP_SIZE,
        &<todo_server::Server as mesa_runtime::Service>::SPEC,
        ManualClock::new(0),
        IdKeys::Random,
    )
    .map_err(|e| format!("die Datenbank öffnet nach dem Abbruch nicht: {e}"))?;
    let db = Dbs::new(&store);
    let rt = |e: mesa_runtime::RtError| e.to_string();
    let (lists, todos, by_list, by_title) = store
        .read(|r| {
            Ok((
                table_rows::<ListsRow>(r, &db.lists)?,
                table_rows::<TodosRow>(r, &db.todos)?,
                index_entries(r, &db.todos_by_list)?,
                unique_entries(r, &db.lists_by_title)?,
            ))
        })
        .map_err(rt)?;

    // Indexes match their tables exactly.
    // With their values: the entry value of `include` (ADR 0020).
    let expected: BTreeSet<(Vec<u8>, Vec<u8>)> = todos
        .iter()
        .map(|(id, row)| {
            let mut k = todos_by_list_key(*id, row).into_bytes();
            k.extend_from_slice(&id.to_be_bytes());
            (k, todos_by_list_value(row))
        })
        .collect();
    let actual: BTreeSet<(Vec<u8>, Vec<u8>)> = by_list.into_iter().collect();
    if expected != actual {
        return Err(format!(
            "i/todos/by_list passt nicht zu t/todos: {} fehlen, {} zu viel",
            expected.difference(&actual).count(),
            actual.difference(&expected).count()
        ));
    }
    let expected: BTreeSet<(Vec<u8>, u64, Vec<u8>)> = lists
        .iter()
        .map(|(id, row)| {
            (
                lists_by_title_key(*id, row).into_bytes(),
                *id,
                lists_by_title_value(row),
            )
        })
        .collect();
    let actual: BTreeSet<(Vec<u8>, u64, Vec<u8>)> = by_title.into_iter().collect();
    if expected != actual {
        return Err(format!(
            "iu/lists/by_title passt nicht zu t/lists: {} fehlen, {} zu viel",
            expected.difference(&actual).count(),
            actual.difference(&expected).count()
        ));
    }
    let list_ids: BTreeSet<u64> = lists.iter().map(|(id, _)| *id).collect();
    if let Some((id, t)) = todos.iter().find(|(_, t)| !list_ids.contains(&t.list_id)) {
        return Err(format!(
            "die Aufgabe {id:016x} verweist auf die fehlende Liste {:016x}",
            t.list_id
        ));
    }

    // Every stored entry belongs to the journal; every confirmed response
    // is stored byte for byte.
    let stored: HashMap<RequestId, mesa_runtime::RequestEntry> =
        store.request_entries().map_err(rt)?.into_iter().collect();
    let in_journal: HashMap<RequestId, &Entry> = journal
        .entries
        .iter()
        .map(|e| (e.request_id(), e))
        .collect();
    if let Some(rid) = stored.keys().find(|r| !in_journal.contains_key(r)) {
        return Err(format!(
            "_requests enthält {rid}, das nicht im Journal steht"
        ));
    }
    let mut report = Report {
        confirmed: journal.confirmed(),
        open: journal.open(),
        ..Report::default()
    };
    let mut model = Model::default();
    // Request time of every created row, by key.
    let mut created_at: HashMap<(u32, u64), i64> = HashMap::new();
    let mut ok_times = Vec::new();
    let mut ok_creates = (BTreeSet::new(), BTreeSet::new());
    for e in &journal.entries {
        let rid = e.request_id();
        let entry = stored.get(&rid);
        match (&e.response, entry) {
            (Some(_), None) => {
                return Err(format!(
                    "der bestätigte Vorgang {rid} fehlt in _requests: eine bestätigte Wirkung ging verloren"
                ));
            }
            (Some(resp), Some(s)) if s.response.to_frame() != *resp => {
                return Err(format!(
                    "die gespeicherte Antwort zu {rid} weicht von der bestätigten ab"
                ));
            }
            (None, Some(s)) => {
                report.open_committed += 1;
                report.stored_open.insert(rid, s.response.to_frame());
            }
            _ => {}
        }
        // The effect is there exactly when the entry is there.
        let Some(s) = entry else { continue };
        if s.method != e.method() {
            return Err(format!("_requests nennt für {rid} eine andere Methode"));
        }
        if s.response.status == Status::Ok {
            model.apply(e, &s.response.payload)?;
            ok_times.push(s.time);
            match e.method() {
                m::CREATE_LIST => {
                    let id: u64 = decode(&s.response.payload)?;
                    ok_creates.0.insert(id);
                    created_at.insert((0, id), s.time);
                }
                m::ADD_TODO => {
                    let id: u64 = decode(&s.response.payload)?;
                    ok_creates.1.insert(id);
                    created_at.insert((1, id), s.time);
                }
                _ => {}
            }
        } else if s.response.status != Status::Abort {
            return Err(format!("_requests speichert zu {rid} einen Fehler"));
        }
    }

    // No half transactions: the store is exactly the effect of the
    // requests in `_requests`.
    let actual_lists: BTreeMap<u64, String> =
        lists.iter().map(|(id, r)| (*id, r.title.clone())).collect();
    if actual_lists != model.lists {
        return Err(format!(
            "t/lists passt nicht zu den gespeicherten Vorgängen: {} Listen erwartet, {} vorhanden",
            model.lists.len(),
            actual_lists.len()
        ));
    }
    let actual_todos: BTreeMap<u64, (u64, String, bool, Priority, Option<i64>)> = todos
        .iter()
        .map(|(id, t)| {
            let prio = match t.priority {
                todo_server::Priority::Low => Priority::Low,
                todo_server::Priority::Normal => Priority::Normal,
                todo_server::Priority::High => Priority::High,
            };
            (*id, (t.list_id, t.title.clone(), t.done, prio, t.due))
        })
        .collect();
    if actual_todos != model.todos {
        let differ = model
            .todos
            .iter()
            .filter(|(k, v)| actual_todos.get(k) != Some(v))
            .count();
        return Err(format!(
            "t/todos passt nicht zu den gespeicherten Vorgängen: {} erwartet, {} vorhanden, {differ} abweichend",
            model.todos.len(),
            actual_todos.len()
        ));
    }

    // Counters: one step per insert that ran, the IDs are the permuted
    // counter values.
    for (table, ids) in [("lists", &ok_creates.0), ("todos", &ok_creates.1)] {
        let counter = store.counter(table).map_err(rt)?;
        let perm = store.table(table).expect("a table").ids();
        let expected: BTreeSet<u64> = (1..=counter).map(|c| perm.id(c)).collect();
        if *ids != expected {
            return Err(format!(
                "auto/{table} = {counter}, aber {} Einfügungen liefen; die IDs passen nicht zum Zähler",
                ids.len()
            ));
        }
    }

    // Time: strictly increasing over committed transactions, `last_time`
    // is the latest, `created` is the time of the creating transaction.
    let last = store.last_time().map_err(rt)?;
    let mut sorted = ok_times.clone();
    sorted.sort_unstable();
    sorted.dedup();
    if sorted.len() != ok_times.len() {
        return Err("zwei übernommene Transaktionen haben dieselbe Zeit".into());
    }
    if last != sorted.last().copied() {
        return Err(format!(
            "last_time = {last:?}, die letzte übernommene Transaktion hat {:?}",
            sorted.last()
        ));
    }
    for (id, r) in &lists {
        if created_at.get(&(0, *id)) != Some(&r.created) {
            return Err(format!(
                "created der Liste {id:016x} ist nicht die Zeit ihres Vorgangs"
            ));
        }
    }
    for (id, t) in &todos {
        if created_at.get(&(1, *id)) != Some(&t.created) {
            return Err(format!(
                "created der Aufgabe {id:016x} ist nicht die Zeit ihres Vorgangs"
            ));
        }
    }
    report.lists = lists.len();
    report.todos = todos.len();
    report.last_time = last;
    Ok(report)
}

/// Sends a frame over a new connection and reads the response frame.
pub fn raw_call(socket: &Path, frame: &[u8]) -> Result<Vec<u8>, String> {
    let mut conn =
        mesa_runtime::connect(socket).map_err(|e| format!("{}: {e}", socket.display()))?;
    conn.write_all(frame).map_err(|e| e.to_string())?;
    let mut head = [0u8; RESPONSE_HEADER_LEN];
    conn.read_exact(&mut head).map_err(|e| e.to_string())?;
    let h = ResponseHeader::decode(&head).map_err(|e| e.to_string())?;
    let mut out = head.to_vec();
    out.resize(RESPONSE_HEADER_LEN + h.len as usize, 0);
    conn.read_exact(&mut out[RESPONSE_HEADER_LEN..])
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// What [`replay`] did.
#[derive(Debug, Default)]
pub struct Replayed {
    pub confirmed: usize,
    pub open: usize,
}

/// Sends every request of the journal again. A confirmed request must get
/// its response byte for byte; an open one whose entry was stored
/// (`stored_open`) the stored response; any other open one runs now and
/// must end with `Ok` or `Abort`.
pub fn replay(
    socket: &Path,
    journal: &Journal,
    stored_open: &HashMap<RequestId, Vec<u8>>,
) -> Result<Replayed, String> {
    let mut done = Replayed::default();
    for e in &journal.entries {
        let rid = e.request_id();
        let got = raw_call(socket, &e.request)?;
        match (&e.response, stored_open.get(&rid)) {
            (Some(resp), _) | (None, Some(resp)) => {
                if got != *resp {
                    return Err(format!(
                        "die Wiederholung von {rid} liefert eine andere Antwort als gespeichert"
                    ));
                }
            }
            (None, None) => {
                let (status, message) = parse_response(&got)?;
                if status == Status::Error {
                    return Err(format!(
                        "die Wiederholung des offenen Vorgangs {rid} scheitert: {}",
                        String::from_utf8_lossy(&message)
                    ));
                }
            }
        }
        if e.response.is_some() {
            done.confirmed += 1;
        } else {
            done.open += 1;
        }
    }
    Ok(done)
}

/// One transaction outside the load threads, as a journal entry: a new
/// request ID, sent as a raw frame, recorded with its response.
pub fn call_recorded<P: serde::Serialize>(
    socket: &Path,
    round: u32,
    thread: u32,
    method: u32,
    args: &P,
) -> Result<Entry, String> {
    let payload = mesa_proto::payload::encode(args);
    let mut request = mesa_proto::frame::RequestHeader {
        method,
        request_id: RequestId::new(),
        len: payload.len() as u32,
    }
    .encode()
    .to_vec();
    request.extend_from_slice(&payload);
    let response = raw_call(socket, &request)?;
    Ok(Entry {
        round,
        thread,
        request,
        response: Some(response),
    })
}

/// The result payload of an `Ok` response frame.
pub fn ok_payload(frame: &[u8]) -> Result<Vec<u8>, String> {
    match parse_response(frame)? {
        (Status::Ok, payload) => Ok(payload),
        (status, payload) => Err(format!(
            "erwartet Ok, erhalten {status:?}: {}",
            String::from_utf8_lossy(&payload)
        )),
    }
}
