//! The seam between the runtime and generated code.
//!
//! Generated code implements [`Service`]: its method table and one typed
//! function per operation. The runtime decodes frames, checks headers,
//! sends transactions to the writer thread and encodes responses. It never
//! looks at the meaning of an operation; the generated code never looks at
//! frames. The helpers here are the generic glue the generated `match`
//! arms call with concrete types.

use mesa_proto::frame::{ErrorCode, Response, ResponseFrame, Status};
use mesa_proto::payload;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{Outcome, Rows, RtError, StoreSpec, TxnError, Write};

/// Whether a method reads or writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MethodKind {
    /// A query: runs in a read transaction of the connection thread and
    /// carries no request ID.
    Query,
    /// A transaction: runs on the writer thread and carries a request ID.
    Txn,
}

/// The arguments of one operation, as a generated struct with the
/// parameters in order. postcard encodes it like a tuple.
pub trait Args: Serialize + DeserializeOwned + Send + 'static {
    /// Checks what the type alone does not: string bounds in bytes. The
    /// message names the parameter.
    fn check(&self) -> Result<(), String>;

    /// The arguments read without serde (generated code, ADR 0018), or
    /// `None` for anything that is not a valid payload; serde then decides
    /// and reports.
    fn fast(_payload: &[u8]) -> Option<Self> {
        None
    }
}

/// An abort of a transaction, as a generated error enum.
pub trait AbortCode {
    /// The code in the protocol (`spec/protocol.md`, section 3.2).
    fn code(&self) -> u32;
}

/// The generated part of a server.
pub trait Service: Send + Sync + 'static {
    /// Handles to all tables and indexes, looked up once at start.
    type Dbs: Send + Sync + 'static;
    /// A decoded transaction call with typed arguments, sent to the writer.
    type TxnCall: Send + 'static;

    /// The databases of the store and the schema digest.
    const SPEC: StoreSpec;

    fn dbs<C: mesa_clock::Clock>(store: &crate::Store<C>) -> Self::Dbs;

    /// The method table: which IDs exist and what they are.
    fn method(id: u32) -> Option<MethodKind>;

    /// Decodes the arguments of a query, runs it and appends the whole
    /// response frame to `out`. On an error, what was appended is
    /// discarded by the caller.
    fn run_query(
        dbs: &Self::Dbs,
        txn: &crate::RoTxn,
        method: u32,
        payload: &[u8],
        out: &mut Vec<u8>,
    ) -> Result<(), RtError>;

    /// Decodes and checks the arguments of a transaction. Returns the call
    /// and the canonical encoding of its arguments (for the fingerprint),
    /// or a message for `BadPayload`.
    fn decode_txn(method: u32, payload: &[u8]) -> Result<(Self::TxnCall, Vec<u8>), String>;

    /// Runs a decoded transaction on the writer thread.
    fn run_txn(
        dbs: &Self::Dbs,
        w: &mut Write<'_>,
        call: &Self::TxnCall,
    ) -> Result<Outcome, RtError>;

    /// The migration from format version 1 (`spec/storage.md`, section 8):
    /// writes the value of every index entry with `include`, after checking
    /// that every row has its entry and no entry is left over. Without
    /// `include` there is nothing to write.
    fn migrate_values(_dbs: &Self::Dbs, _w: &mut Write<'_>) -> Result<(), RtError> {
        Ok(())
    }
}

/// Decodes and checks arguments: `BadPayload` on any violation.
pub fn decode_args<A: Args>(payload: &[u8]) -> Result<A, String> {
    if let Some(args) = A::fast(payload) {
        args.check()?;
        return Ok(args);
    }
    let args: A =
        payload::decode(payload).map_err(|e| format!("Parameter ungültig kodiert: {e}"))?;
    args.check()?;
    Ok(args)
}

/// Decodes the arguments of a transaction and re-encodes them canonically.
pub fn txn_args<A: Args>(payload: &[u8]) -> Result<(A, Vec<u8>), String> {
    let args: A = decode_args(payload)?;
    let canonical = payload::encode(&args);
    Ok((args, canonical))
}

/// The bound check of a `str[..N]` argument.
pub fn check_str(param: &str, value: &str, max: usize) -> Result<(), String> {
    if value.len() > max {
        Err(format!(
            "`{param}` ist {} Bytes lang, erlaubt sind {max}",
            value.len()
        ))
    } else {
        Ok(())
    }
}

fn bad_payload(message: String) -> Response {
    Response::error(ErrorCode::BadPayload, message)
}

/// Appends an `Ok` frame with `value` as payload, encoded in place.
fn ok_frame<T: Serialize>(out: &mut Vec<u8>, value: &T, flags: u16) {
    let frame = ResponseFrame::begin(out);
    payload::encode_into(value, out);
    frame.finish(out, Status::Ok, flags, 0);
}

/// Appends a whole response frame: for answers that are not results, such
/// as [`unknown_method`].
pub fn respond(out: &mut Vec<u8>, response: &Response) -> Result<(), RtError> {
    response.write_frame(out);
    Ok(())
}

/// Runs a query returning `Option<R>` and appends its response frame.
pub fn query_one<A: Args, T: Serialize>(
    payload: &[u8],
    out: &mut Vec<u8>,
    run: impl FnOnce(A) -> Result<Option<T>, RtError>,
) -> Result<(), RtError> {
    match decode_args(payload) {
        Ok(args) => {
            ok_frame(out, &run(args)?, 0);
            Ok(())
        }
        Err(message) => respond(out, &bad_payload(message)),
    }
}

/// Runs a query returning `Seq<R>` and appends its response frame: the
/// rows as payload, `truncated` as flag.
pub fn query_seq<A: Args, T: Serialize>(
    payload: &[u8],
    out: &mut Vec<u8>,
    run: impl FnOnce(A) -> Result<Rows<T>, RtError>,
) -> Result<(), RtError> {
    match decode_args(payload) {
        Ok(args) => {
            let rows = run(args)?;
            let flags = if rows.truncated {
                mesa_proto::frame::FLAG_TRUNCATED
            } else {
                0
            };
            ok_frame(out, &rows.rows, flags);
            Ok(())
        }
        Err(message) => respond(out, &bad_payload(message)),
    }
}

/// Runs a query whose function writes its result payload itself and
/// returns the response flags: the arguments are decoded and checked, the
/// `Ok` frame is written around the payload (ADR 0018).
pub fn query_into<A: Args>(
    payload: &[u8],
    out: &mut Vec<u8>,
    run: impl FnOnce(A, &mut Vec<u8>) -> Result<u16, RtError>,
) -> Result<(), RtError> {
    match decode_args(payload) {
        Ok(args) => {
            let frame = ResponseFrame::begin(out);
            let flags = run(args, out)?;
            frame.finish(out, Status::Ok, flags, 0);
            Ok(())
        }
        Err(message) => respond(out, &bad_payload(message)),
    }
}

/// Writes an `Option<R>` result; no flags.
pub fn write_one<T: mesa_proto::wire::Wire>(out: &mut Vec<u8>, value: &Option<T>) -> u16 {
    mesa_proto::wire::write_option(value, out);
    0
}

/// Writes a `Seq<R>` result; returns the flag `truncated`.
pub fn write_rows<T: mesa_proto::wire::Wire>(out: &mut Vec<u8>, rows: &Rows<T>) -> u16 {
    mesa_proto::wire::write_seq(&rows.rows, out);
    truncated_flag(rows.truncated)
}

/// The response flags of a `Seq` result.
pub fn truncated_flag(truncated: bool) -> u16 {
    if truncated {
        mesa_proto::frame::FLAG_TRUNCATED
    } else {
        0
    }
}

/// Turns the result of a transaction function into an [`Outcome`].
pub fn outcome<T: Serialize, E: AbortCode>(
    result: Result<T, TxnError<E>>,
) -> Result<Outcome, RtError> {
    match result {
        Ok(value) => Ok(Outcome::Done(payload::encode(&value), 0)),
        Err(TxnError::Abort(e)) => Ok(Outcome::Aborted(e.code())),
        Err(TxnError::Rt(e)) => Err(e),
    }
}

/// The response to a call whose method ID is unknown.
pub fn unknown_method(method: u32) -> Response {
    Response::error(
        ErrorCode::UnknownMethod,
        format!("keine Methode mit der ID {method:#010x}"),
    )
}
