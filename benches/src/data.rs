//! The data set (ADR 0016): deterministic, the same for every system.
//!
//! Mesa is loaded first, through the generated client in the same process,
//! with a manual clock and fixed `auto` keys, so IDs and `created` are the
//! same on every run. Then every row is read back with `get_todo` and
//! written unchanged into SQLite (and by [`crate::pg::load`] into
//! PostgreSQL). Loading is not measured.
//!
//! A prepared directory holds:
//!
//! - `mesa/`: the data directory of the server;
//! - `mesa-inproc/`: a copy for Mesa in the same process, so the server's
//!   directory belongs to the server alone (`spec/storage.md`, section 1);
//! - `sqlite.db`;
//! - `keys.txt`: the stamp of the data set and all keys, written last.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use mesa_clock::ManualClock;
use mesa_runtime::{DEFAULT_MAX_REQUEST, Dispatcher, IdKeys, Store};
use todo_client::{ListsId, Priority, RequestId, TodoClient, TodosId};

use crate::mesa::{InProcess, todo_row};
use crate::{Row, SplitMix64};

/// The size of the LMDB map for every Mesa store of the benchmark. The full
/// data set takes far less; on Windows LMDB creates the file in this size.
pub const MAP_SIZE: usize = 256 << 20;

/// The clock of the load: the first transaction gets this time, every
/// further one a microsecond more (concept, section 3.4).
pub const START: i64 = 1_700_000_000_000_000;

const SEED: u64 = 0x5EED_0016;

/// The shape of a data set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spec {
    pub name: &'static str,
    /// Lists with `small_size` todos each.
    pub small_lists: usize,
    pub small_size: usize,
    /// Lists with `large_size` todos each; with a quarter done, more than
    /// 500 stay open, so `open_todos` is cut at its limit.
    pub large_lists: usize,
    pub large_size: usize,
}

/// The data set of the measurement: 990 lists with 100 todos and 10 with
/// 1 000, 109 000 todos.
pub const FULL: Spec = Spec {
    name: "full",
    small_lists: 990,
    small_size: 100,
    large_lists: 10,
    large_size: 1000,
};

/// A tiny data set for tests and trial runs, still with one list cut at
/// the limit.
pub const TINY: Spec = Spec {
    name: "tiny",
    small_lists: 4,
    small_size: 8,
    large_lists: 1,
    large_size: 680,
};

impl Spec {
    pub fn by_name(name: &str) -> Option<Spec> {
        [FULL, TINY].into_iter().find(|s| s.name == name)
    }

    pub fn lists(&self) -> usize {
        self.small_lists + self.large_lists
    }

    pub fn todos(&self) -> usize {
        self.small_lists * self.small_size + self.large_lists * self.large_size
    }

    /// Identifies the data set; a prepared directory with another stamp is
    /// prepared again. It names the storage format version, so a store of
    /// another version is never opened (ADR 0020).
    pub fn stamp(&self) -> String {
        format!(
            "mesa-bench data v1 {}: {}x{} + {}x{}, seed {SEED:#x}, Format {}",
            self.name,
            self.small_lists,
            self.small_size,
            self.large_lists,
            self.large_size,
            mesa_runtime::FORMAT_VERSION
        )
    }

    /// The directory of the data set under `target/bench/`.
    pub fn default_dir(&self) -> PathBuf {
        crate::repo_root()
            .join("target")
            .join("bench")
            .join(self.name)
    }

    fn size_of(&self, list: usize) -> usize {
        if list < self.large_lists {
            self.large_size
        } else {
            self.small_size
        }
    }
}

/// One todo to create.
#[derive(Clone, Debug)]
struct NewTodo {
    list: usize,
    title: String,
    priority: Priority,
    due: Option<i64>,
    done: bool,
}

const WORDS: &[&str] = &[
    "Milch",
    "Brot",
    "Steuererklärung",
    "Zahnarzt",
    "Fahrrad",
    "Rechnung",
    "Geschenk",
    "Wäsche",
    "Übersetzung",
    "Präsentation",
    "Bericht",
    "Termin",
    "Garten",
    "Küche",
    "anrufen",
    "abholen",
    "prüfen",
    "schreiben",
    "bezahlen",
    "für",
    "mit",
    "bis",
    "Freitag",
    "Größe",
];

/// A title of 8 to 60 bytes, some with umlauts.
fn title(rng: &mut SplitMix64) -> String {
    let target = 8 + rng.below(53) as usize;
    let mut t = String::new();
    loop {
        let w = WORDS[rng.below(WORDS.len() as u64) as usize];
        let extra = usize::from(!t.is_empty()) + w.len();
        if t.len() + extra > 60 {
            break;
        }
        if !t.is_empty() {
            t.push(' ');
        }
        t.push_str(w);
        if t.len() >= target {
            break;
        }
    }
    while t.len() < 8 {
        t.push('!');
    }
    t
}

/// All todos in the order of creation: the todos of all lists randomly
/// interleaved, as an application would create them, so the rows of one
/// list are not stored next to each other on any system.
fn plan(spec: &Spec) -> Vec<NewTodo> {
    let mut rng = SplitMix64::new(SEED);
    let mut slots: Vec<(usize, usize)> = (0..spec.lists())
        .flat_map(|l| (0..spec.size_of(l)).map(move |i| (l, i)))
        .collect();
    rng.shuffle(&mut slots);
    slots
        .into_iter()
        .map(|(list, i)| NewTodo {
            list,
            title: title(&mut rng),
            priority: match i % 3 {
                0 => Priority::Low,
                1 => Priority::Normal,
                _ => Priority::High,
            },
            due: (rng.below(3) == 0).then(|| START + rng.below(365 * 86_400) as i64 * 1_000_000),
            // Exactly a quarter of each list is done.
            done: i % 4 == 3,
        })
        .collect()
}

/// The keys of a prepared data set.
#[derive(Clone, Debug, Default)]
pub struct Keys {
    /// All todos.
    pub todos: Vec<u64>,
    /// Lists with `small_size` todos.
    pub small: Vec<u64>,
    /// Lists cut at the limit.
    pub large: Vec<u64>,
}

/// A prepared data set.
#[derive(Clone, Debug)]
pub struct Prepared {
    pub dir: PathBuf,
    pub spec: Spec,
    pub keys: Keys,
}

impl Prepared {
    pub fn mesa_dir(&self) -> PathBuf {
        self.dir.join("mesa")
    }

    pub fn mesa_inproc_dir(&self) -> PathBuf {
        self.dir.join("mesa-inproc")
    }

    pub fn sqlite_path(&self) -> PathBuf {
        self.dir.join("sqlite.db")
    }

    pub fn socket_path(&self) -> PathBuf {
        self.dir.join("todo.sock")
    }

    /// Opens a prepared directory; fails if it is missing or holds another
    /// data set.
    pub fn open(dir: &Path, spec: Spec) -> Result<Prepared, String> {
        let path = dir.join("keys.txt");
        let text = std::fs::read_to_string(&path).map_err(|e| {
            format!(
                "{}: {e}; zuerst `bench-prepare --size {}`",
                path.display(),
                spec.name
            )
        })?;
        let mut lines = text.lines();
        if lines.next() != Some(spec.stamp().as_str()) {
            return Err(format!(
                "{} gehört zu einem anderen Datensatz; `bench-prepare --size {}` legt ihn neu an",
                path.display(),
                spec.name
            ));
        }
        let mut keys = Keys::default();
        for line in lines {
            let (kind, hex) = line
                .split_once(' ')
                .ok_or_else(|| format!("{}: Zeile `{line}` unlesbar", path.display()))?;
            let key = u64::from_str_radix(hex, 16)
                .map_err(|_| format!("{}: Schlüssel `{hex}` unlesbar", path.display()))?;
            match kind {
                "T" => keys.todos.push(key),
                "S" => keys.small.push(key),
                "L" => keys.large.push(key),
                _ => return Err(format!("{}: Zeile `{line}` unlesbar", path.display())),
            }
        }
        Ok(Prepared {
            dir: dir.to_path_buf(),
            spec,
            keys,
        })
    }

    /// All rows with their list, read back from SQLite in the order of
    /// creation.
    pub fn rows(&self) -> Result<Vec<(u64, Row)>, String> {
        crate::sqlite::all_rows(&self.sqlite_path())
    }
}

/// Prepares `dir` for `spec` unless it already holds it: loads Mesa,
/// copies its store for the in-process run, writes SQLite and the keys.
/// Prints progress to stderr.
pub fn prepare(dir: &Path, spec: Spec) -> Result<Prepared, String> {
    if let Ok(p) = Prepared::open(dir, spec) {
        eprintln!("bench: {} ist schon vorbereitet", dir.display());
        return Ok(p);
    }
    if dir.exists() {
        std::fs::remove_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;

    let started = std::time::Instant::now();
    let (keys, rows) = load_mesa(&dir.join("mesa"), &spec)?;
    eprintln!(
        "bench: Mesa geladen ({} Listen, {} Aufgaben) in {:.1} s",
        spec.lists(),
        rows.len(),
        started.elapsed().as_secs_f64()
    );
    copy_store(&dir.join("mesa"), &dir.join("mesa-inproc"))?;
    crate::sqlite::create(&dir.join("sqlite.db"), &rows)?;

    let mut text = spec.stamp();
    text.push('\n');
    for (kind, list) in [("T", &keys.todos), ("S", &keys.small), ("L", &keys.large)] {
        for k in list {
            let _ = writeln!(text, "{kind} {k:016x}");
        }
    }
    let path = dir.join("keys.txt");
    std::fs::write(&path, text).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Prepared {
        dir: dir.to_path_buf(),
        spec,
        keys,
    })
}

/// The fixed permutation key of a table (as in `tests/diff`).
fn key_of(table: &str) -> [u8; 16] {
    let mut k = [0xB5; 16];
    k[..table.len()].copy_from_slice(table.as_bytes());
    k
}

/// A request ID from a counter: the load is reproducible down to
/// `_requests`. Never all zeros.
fn request_id(n: u64) -> RequestId {
    let mut b = [0u8; 16];
    b[0] = 0xB0;
    b[8..].copy_from_slice(&n.to_be_bytes());
    RequestId(b)
}

/// Loads Mesa; returns the keys and every row with its list.
fn load_mesa(dir: &Path, spec: &Spec) -> Result<(Keys, Vec<(u64, Row)>), String> {
    let clock = ManualClock::new(START);
    let store = Store::open(
        dir,
        MAP_SIZE,
        &<todo_server::Server as mesa_runtime::Service>::SPEC,
        clock,
        IdKeys::Fixed(&key_of),
    )
    .map_err(|e| format!("{}: {e}", dir.display()))?;
    let (dispatcher, writer) = Dispatcher::<todo_server::Server>::start(store, DEFAULT_MAX_REQUEST);
    let client = TodoClient::with_exchange(InProcess(dispatcher));
    let mut n = 0u64;
    let mut next_id = || {
        n += 1;
        request_id(n)
    };

    let mut lists = Vec::with_capacity(spec.lists());
    for l in 0..spec.lists() {
        let id = client
            .create_list(next_id(), &format!("Liste {l:04}"))
            .map_err(|e| format!("create_list: {e}"))?;
        lists.push(id);
    }
    let plan = plan(spec);
    let mut ids = Vec::with_capacity(plan.len());
    for t in &plan {
        let id = client
            .add_todo(next_id(), lists[t.list], &t.title, t.priority, t.due)
            .map_err(|e| format!("add_todo: {e}"))?;
        ids.push(id);
    }
    for (t, &id) in plan.iter().zip(&ids) {
        if t.done {
            client
                .set_done(next_id(), id, true)
                .map_err(|e| format!("set_done: {e}"))?;
        }
    }

    // Read every row back: this is what SQLite and PostgreSQL get.
    let mut rows = Vec::with_capacity(ids.len());
    for (t, &id) in plan.iter().zip(&ids) {
        let row = client
            .get_todo(id)
            .map_err(|e| format!("get_todo: {e}"))?
            .ok_or_else(|| format!("get_todo({id}) findet die eben angelegte Aufgabe nicht"))?;
        rows.push((lists[t.list].0, todo_row(row)));
    }
    drop(client);
    writer
        .join()
        .map_err(|_| "der Schreibthread ist abgestürzt".to_string())?;

    let keys = Keys {
        todos: ids.iter().map(|&TodosId(id)| id).collect(),
        small: lists[spec.large_lists..]
            .iter()
            .map(|&ListsId(id)| id)
            .collect(),
        large: lists[..spec.large_lists]
            .iter()
            .map(|&ListsId(id)| id)
            .collect(),
    };
    Ok((keys, rows))
}

/// Copies a closed LMDB store (only `data.mdb`; LMDB creates the lock file
/// again).
fn copy_store(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| format!("{}: {e}", to.display()))?;
    std::fs::copy(from.join("data.mdb"), to.join("data.mdb"))
        .map_err(|e| format!("{}: {e}", from.join("data.mdb").display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_fit_the_schema() {
        let mut rng = SplitMix64::new(1);
        for _ in 0..10_000 {
            let t = title(&mut rng);
            assert!((8..=60).contains(&t.len()), "{t:?}");
        }
    }

    #[test]
    fn a_quarter_is_done_and_large_lists_are_cut() {
        for spec in [FULL, TINY] {
            let plan = plan(&spec);
            assert_eq!(plan.len(), spec.todos());
            for l in 0..spec.lists() {
                let open = plan.iter().filter(|t| t.list == l && !t.done).count();
                assert_eq!(open, spec.size_of(l) - spec.size_of(l) / 4);
                assert_eq!(open > crate::LIMIT, l < spec.large_lists);
            }
        }
    }
}
