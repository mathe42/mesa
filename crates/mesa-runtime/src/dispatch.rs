//! Dispatch of calls, independent of the transport (concept, section 6;
//! ADR 0004): header checks, the method table, queries in a read
//! transaction of the calling thread, transactions over a channel to the
//! single writer thread, which commits each synchronously.

use std::sync::Arc;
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

/// A transaction on its way to the writer thread.
struct Job<S: Service> {
    request_id: RequestId,
    method: u32,
    fingerprint: [u8; 32],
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
}

impl<S: Service> Clone for Dispatcher<S> {
    fn clone(&self) -> Self {
        Dispatcher {
            env: self.env.clone(),
            dbs: Arc::clone(&self.dbs),
            writer: self.writer.clone(),
            max_request: self.max_request,
        }
    }
}

impl<S: Service> Dispatcher<S> {
    /// Starts the writer thread, which takes the store. It runs until the
    /// last clone of the dispatcher is dropped; join the handle to wait
    /// for the last commit.
    pub fn start<C: Clock>(store: Store<C>, max_request: u32) -> (Self, JoinHandle<()>) {
        let dbs = Arc::new(S::dbs(&store));
        let env = store.env().clone();
        let (tx, rx) = mpsc::channel::<Job<S>>();
        let writer_dbs = Arc::clone(&dbs);
        let handle = std::thread::Builder::new()
            .name("mesa-writer".into())
            .spawn(move || writer::<S, C>(store, &writer_dbs, rx))
            .expect("the writer thread starts");
        (
            Dispatcher {
                env,
                dbs,
                writer: tx,
                max_request,
            },
            handle,
        )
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

/// The writer thread: one transaction after the other, each committed
/// synchronously before it answers. Group commit and the change stream
/// will come here.
fn writer<S: Service, C: Clock>(mut store: Store<C>, dbs: &S::Dbs, jobs: mpsc::Receiver<Job<S>>) {
    for job in jobs {
        let result = store.execute(&job.request_id, job.method, &job.fingerprint, |w| {
            S::run_txn(dbs, w, &job.call)
        });
        // The caller may have gone away; the transaction stays committed.
        let _ = job.reply.send(result);
    }
}
