//! Dispatch of calls, independent of the transport (concept, section 6;
//! ADR 0004): header checks, the method table, queries in a read
//! transaction of the calling thread, transactions over a channel to the
//! single writer thread, which runs what waits in the channel as one group
//! with one synchronous commit (ADR 0023).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

use mesa_clock::Clock;
use mesa_proto::frame::{
    ErrorCode, HeaderError, REQUEST_HEADER_LEN, RESPONSE_HEADER_LEN, RequestHeader, RequestId,
    Response,
};
use mesa_proto::payload;

use mesa_lmdb::{ResetTxn, RoTxn};

use crate::service::{MethodKind, Service, unknown_method};
use crate::{RtError, Store};

/// The largest request payload the server accepts unless configured
/// otherwise: 1 MiB. A setting of the server, not part of the frame format
/// (`spec/protocol.md`, section 2.1); later `[server] max_request`.
pub const DEFAULT_MAX_REQUEST: u32 = 1 << 20;

/// How large a group of transactions may grow (ADR 0023). The writer
/// thread takes only what already waits; it never waits to fill a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupLimit {
    /// At most this many transactions in one commit; 1 commits each alone.
    pub max_txns: usize,
    /// At most this many payload bytes in one commit; the first
    /// transaction always fits.
    pub max_bytes: usize,
}

impl GroupLimit {
    /// 64 transactions and 4 MiB of payload.
    pub const DEFAULT: GroupLimit = GroupLimit {
        max_txns: 64,
        max_bytes: 4 << 20,
    };
}

impl Default for GroupLimit {
    fn default() -> Self {
        GroupLimit::DEFAULT
    }
}

/// A transaction on its way to the writer thread.
struct Job<S: Service> {
    request_id: RequestId,
    method: u32,
    fingerprint: [u8; 32],
    /// The payload length, for [`GroupLimit::max_bytes`].
    size: usize,
    call: S::TxnCall,
    reply: mpsc::SyncSender<Result<Response, RtError>>,
}

/// What to do with the connection after a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum After {
    /// Read the payload (if not yet read) and go on.
    Continue,
    /// Answer, then close: the rest of the stream cannot be trusted.
    Close,
}

/// The result of checking a request header.
pub enum Checked {
    /// Read `len` payload bytes and call [`Dispatcher::call_into`].
    Call(RequestHeader),
    /// Answer this, then close the connection.
    Refuse(Response),
    /// Not a Mesa frame: close without an answer.
    Drop,
}

/// The read transaction of a connection between its calls (ADR 0018, B1;
/// ADR 0019): reset after each query, renewed for the next, so a query
/// does not begin a transaction of its own. Renewing reads the last
/// committed state. Not `Send`: it belongs to the connection's thread.
#[derive(Default)]
pub struct ReadSlot<'e> {
    reset: Option<ResetTxn<'e>>,
    /// For one call only: the transaction ends instead of being reset.
    once: bool,
}

impl<'e> ReadSlot<'e> {
    pub fn new() -> Self {
        ReadSlot::default()
    }

    /// A slot for a single call, which keeps nothing.
    fn once() -> Self {
        ReadSlot {
            reset: None,
            once: true,
        }
    }

    /// Frees the handle: before the connection blocks, so an idle
    /// connection holds nothing of the store.
    pub fn release(&mut self) {
        self.reset = None;
    }

    /// Whether a reset transaction waits for the next query.
    pub fn holds(&self) -> bool {
        self.reset.is_some()
    }

    fn txn(&mut self, env: &'e mesa_lmdb::Env) -> Result<RoTxn<'e>, RtError> {
        Ok(match self.reset.take() {
            Some(reset) => reset.renew()?,
            None => env.read_txn()?,
        })
    }

    fn keep(&mut self, txn: RoTxn<'e>) {
        if !self.once {
            self.reset = Some(txn.reset());
        }
    }
}

/// Dispatches calls to the generated functions. Cheap to clone: one per
/// connection thread.
pub struct Dispatcher<S: Service> {
    env: mesa_lmdb::Env,
    dbs: Arc<S::Dbs>,
    writer: mpsc::Sender<Job<S>>,
    max_request: u32,
    groups: Arc<AtomicU64>,
}

impl<S: Service> Clone for Dispatcher<S> {
    fn clone(&self) -> Self {
        Dispatcher {
            env: self.env.clone(),
            dbs: Arc::clone(&self.dbs),
            writer: self.writer.clone(),
            max_request: self.max_request,
            groups: Arc::clone(&self.groups),
        }
    }
}

impl<S: Service> Dispatcher<S> {
    /// Starts the writer thread with [`GroupLimit::DEFAULT`]; see
    /// [`Dispatcher::start_grouped`].
    pub fn start<C: Clock>(store: Store<C>, max_request: u32) -> (Self, JoinHandle<()>) {
        Self::start_grouped(store, max_request, GroupLimit::DEFAULT)
    }

    /// Starts the writer thread, which takes the store and commits the
    /// transactions waiting for it in groups up to `limit`. It runs until
    /// the last clone of the dispatcher is dropped; join the handle to
    /// wait for the last commit.
    pub fn start_grouped<C: Clock>(
        store: Store<C>,
        max_request: u32,
        limit: GroupLimit,
    ) -> (Self, JoinHandle<()>) {
        let dbs = Arc::new(S::dbs(&store));
        let env = store.env().clone();
        let (tx, rx) = mpsc::channel::<Job<S>>();
        let writer_dbs = Arc::clone(&dbs);
        let groups = Arc::new(AtomicU64::new(0));
        let writer_groups = Arc::clone(&groups);
        let handle = std::thread::Builder::new()
            .name("mesa-writer".into())
            .spawn(move || writer::<S, C>(store, &writer_dbs, rx, limit, &writer_groups))
            .expect("the writer thread starts");
        (
            Dispatcher {
                env,
                dbs,
                writer: tx,
                max_request,
                groups,
            },
            handle,
        )
    }

    /// How many groups the writer thread has finished so far, committed
    /// or failed: with the number of transactions, the mean group size.
    pub fn groups(&self) -> u64 {
        self.groups.load(Ordering::Relaxed)
    }

    /// Checks a request header in the order of `spec/protocol.md`,
    /// section 2.1: magic, version, flags, session ID, length.
    pub fn check_header(&self, head: &[u8; REQUEST_HEADER_LEN]) -> Checked {
        match RequestHeader::decode(head) {
            Err(HeaderError::Magic(_)) => Checked::Drop,
            Err(e) => Checked::Refuse(Response::error(ErrorCode::BadHeader, e.to_string())),
            Ok(h) if h.len > self.max_request => Checked::Refuse(Response::error(
                ErrorCode::LimitExceeded,
                format!(
                    "die Nutzlast hat {} Bytes, der Server nimmt höchstens {}",
                    h.len, self.max_request
                ),
            )),
            Ok(h) => Checked::Call(h),
        }
    }

    /// Runs one call whose header passed [`Dispatcher::check_header`] and
    /// appends the whole response frame to `out`; a query reads in a
    /// transaction of its own.
    pub fn call_into(&self, header: &RequestHeader, payload: &[u8], out: &mut Vec<u8>) {
        self.call_in(header, payload, out, &mut ReadSlot::once());
    }

    /// [`Dispatcher::call_into`] for a connection: a query reads in the
    /// transaction of `slot`, renewed.
    pub fn call_in<'e>(
        &'e self,
        header: &RequestHeader,
        payload: &[u8],
        out: &mut Vec<u8>,
        slot: &mut ReadSlot<'e>,
    ) {
        let Some(kind) = S::method(header.method) else {
            return unknown_method(header.method).write_frame(out);
        };
        match (kind, header.request_id.is_none()) {
            (MethodKind::Query, false) => {
                return Response::error(
                    ErrorCode::BadHeader,
                    "eine Abfrage trägt keine Vorgangs-ID",
                )
                .write_frame(out);
            }
            (MethodKind::Txn, true) => {
                return Response::error(
                    ErrorCode::BadHeader,
                    "eine Transaktion braucht eine Vorgangs-ID",
                )
                .write_frame(out);
            }
            _ => {}
        }
        let start = out.len();
        let result = match kind {
            MethodKind::Query => self.query(header.method, payload, out, slot),
            MethodKind::Txn => self.txn(header, payload).map(|r| r.write_frame(out)),
        };
        if let Err(e) = result {
            eprintln!("mesa: interner Fehler: {e}");
            out.truncate(start);
            Response::error(ErrorCode::Internal, e.to_string()).write_frame(out);
        }
    }

    /// A whole request frame in, a whole response frame out: the
    /// transport-free form of a connection, for a client in the same
    /// process.
    pub fn exchange(&self, frame: &[u8]) -> (Vec<u8>, After) {
        // Room for a small answer at once; larger ones grow.
        let mut out = Vec::with_capacity(RESPONSE_HEADER_LEN + 256);
        let after = self.exchange_into(frame, &mut out);
        (out, after)
    }

    /// [`Dispatcher::exchange`] into a buffer of the caller, which can be
    /// used again for the next call (ADR 0021). `out` is cleared first; it
    /// stays empty where `exchange` answers nothing.
    pub fn exchange_into(&self, frame: &[u8], out: &mut Vec<u8>) -> After {
        out.clear();
        let Some(head) = frame.get(..REQUEST_HEADER_LEN) else {
            return After::Close;
        };
        let head: &[u8; REQUEST_HEADER_LEN] = head.try_into().expect("40 bytes");
        match self.check_header(head) {
            Checked::Drop => After::Close,
            Checked::Refuse(r) => {
                r.write_frame(out);
                After::Close
            }
            Checked::Call(h) => {
                let payload = &frame[REQUEST_HEADER_LEN..];
                if payload.len() != h.len as usize {
                    return After::Close;
                }
                self.call_into(&h, payload, out);
                After::Continue
            }
        }
    }

    fn query<'e>(
        &'e self,
        method: u32,
        payload: &[u8],
        out: &mut Vec<u8>,
        slot: &mut ReadSlot<'e>,
    ) -> Result<(), RtError> {
        let txn = slot.txn(&self.env)?;
        let result = S::run_query(&self.dbs, &txn, method, payload, out);
        slot.keep(txn);
        result
    }

    fn txn(&self, header: &RequestHeader, payload: &[u8]) -> Result<Response, RtError> {
        let (call, canonical) = match S::decode_txn(header.method, payload) {
            Ok(decoded) => decoded,
            Err(message) => return Ok(Response::error(ErrorCode::BadPayload, message)),
        };
        let (reply, answer) = mpsc::sync_channel(1);
        let job = Job {
            request_id: header.request_id,
            method: header.method,
            fingerprint: payload::fingerprint(&canonical),
            size: payload.len(),
            call,
            reply,
        };
        if self.writer.send(job).is_err() {
            return Err(RtError::Corrupt(
                "der Schreibthread läuft nicht mehr".into(),
            ));
        }
        answer
            .recv()
            .map_err(|_| RtError::Corrupt("der Schreibthread hat nicht geantwortet".into()))?
    }
}

/// The writer thread: blocks for a transaction, takes what else waits up
/// to `limit`, runs them in that order in one write transaction and
/// commits it synchronously; only then does each get its answer
/// (ADR 0023). The change stream will come here.
fn writer<S: Service, C: Clock>(
    mut store: Store<C>,
    dbs: &S::Dbs,
    jobs: mpsc::Receiver<Job<S>>,
    limit: GroupLimit,
    groups: &AtomicU64,
) {
    let mut batch = Vec::new();
    let mut answers = Vec::new();
    // A job taken that did not fit into the last group: it starts the next.
    let mut carry = None;
    loop {
        let first = match carry.take() {
            Some(job) => job,
            None => match jobs.recv() {
                Ok(job) => job,
                Err(_) => break,
            },
        };
        carry = take_group(first, &jobs, limit, |j| j.size, &mut batch);
        run_group::<S, C>(&mut store, dbs, &batch, &mut answers);
        groups.fetch_add(1, Ordering::Relaxed);
        for (job, answer) in batch.drain(..).zip(answers.drain(..)) {
            // The caller may have gone away; the transaction stays committed.
            let _ = job.reply.send(answer);
        }
    }
}

/// Fills `group` with `first` and whatever waits in `rest` without
/// blocking, within the limit of transactions and bytes; the first always
/// fits. Returns the job taken that did not fit any more: it starts the
/// next group (a channel cannot be peeked).
fn take_group<T>(
    first: T,
    rest: &mpsc::Receiver<T>,
    limit: GroupLimit,
    size: impl Fn(&T) -> usize,
    group: &mut Vec<T>,
) -> Option<T> {
    let mut bytes = size(&first);
    group.push(first);
    while group.len() < limit.max_txns {
        let Ok(job) = rest.try_recv() else {
            return None;
        };
        bytes = bytes.saturating_add(size(&job));
        if bytes > limit.max_bytes {
            return Some(job);
        }
        group.push(job);
    }
    None
}

/// Runs one group: an answer per job, in order. If the group fails, every
/// job gets an error and nothing is written.
fn run_group<S: Service, C: Clock>(
    store: &mut Store<C>,
    dbs: &S::Dbs,
    batch: &[Job<S>],
    answers: &mut Vec<Result<Response, RtError>>,
) {
    let failed = |answers: &mut Vec<Result<Response, RtError>>, e: &dyn std::fmt::Display| {
        answers.clear();
        answers.extend(
            batch
                .iter()
                .map(|_| Err(RtError::GroupFailed(e.to_string()))),
        );
    };
    let mut group = match store.group() {
        Ok(g) => g,
        Err(e) => return failed(answers, &e),
    };
    for job in batch {
        match group.execute(&job.request_id, job.method, &job.fingerprint, |w| {
            S::run_txn(dbs, w, &job.call)
        }) {
            Ok(answer) => answers.push(answer),
            Err(e) => {
                drop(group);
                return failed(answers, &e);
            }
        }
    }
    if let Err(e) = group.commit() {
        answers.clear();
        answers.extend(batch.iter().map(|_| Err(RtError::Lmdb(e.clone()))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit(max_txns: usize, max_bytes: usize) -> GroupLimit {
        GroupLimit {
            max_txns,
            max_bytes,
        }
    }

    /// Groups of sizes as the writer thread would take them, with
    /// `waiting` already in the channel.
    fn groups(waiting: &[usize], limit: GroupLimit) -> Vec<Vec<usize>> {
        let (tx, rx) = mpsc::channel();
        for &n in waiting {
            tx.send(n).unwrap();
        }
        drop(tx);
        let mut out = Vec::new();
        let mut carry = None;
        loop {
            let first = match carry.take() {
                Some(n) => n,
                None => match rx.recv() {
                    Ok(n) => n,
                    Err(_) => break,
                },
            };
            let mut group = Vec::new();
            carry = take_group(first, &rx, limit, |&n| n, &mut group);
            out.push(group);
        }
        out
    }

    #[test]
    fn a_group_takes_what_waits_up_to_the_number() {
        assert_eq!(groups(&[1], limit(64, 100)), vec![vec![1]]);
        assert_eq!(
            groups(&[1, 2, 3, 4, 5], limit(2, 100)),
            vec![vec![1, 2], vec![3, 4], vec![5]]
        );
        assert_eq!(
            groups(&[1, 2, 3], limit(1, 100)),
            vec![vec![1], vec![2], vec![3]]
        );
    }

    #[test]
    fn a_group_stays_within_the_bytes_and_the_first_always_fits() {
        assert_eq!(
            groups(&[4, 4, 4, 4], limit(64, 10)),
            vec![vec![4, 4], vec![4, 4]]
        );
        assert_eq!(
            groups(&[50, 1, 9, 1], limit(64, 10)),
            vec![vec![50], vec![1, 9], vec![1]]
        );
        // Order is kept: a job that does not fit is not overtaken.
        assert_eq!(
            groups(&[6, 6, 1, 1], limit(64, 10)),
            vec![vec![6], vec![6, 1, 1]]
        );
    }

    #[test]
    fn a_group_never_waits_for_more() {
        let (tx, rx) = mpsc::channel::<usize>();
        let mut group = Vec::new();
        // The sender is still alive: try_recv finds nothing and returns.
        assert!(take_group(7, &rx, GroupLimit::DEFAULT, |&n| n, &mut group).is_none());
        assert_eq!(group, vec![7]);
        drop(tx);
    }
}
