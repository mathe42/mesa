//! The seam between the runtime and generated code.
//!
//! Generated code implements [`Service`]: its method table and one typed
//! function per operation. The runtime decodes frames, checks headers,
//! sends transactions to the writer thread and encodes responses. It never
//! looks at the meaning of an operation; the generated code never looks at
//! frames. The helpers here are the generic glue the generated `match`
//! arms call with concrete types.

use mesa_proto::frame::{ErrorCode, Response};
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

    /// Decodes the arguments of a query and runs it.
    fn run_query(
        dbs: &Self::Dbs,
        txn: &crate::RoTxn,
        method: u32,
        payload: &[u8],
    ) -> Result<Response, RtError>;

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
}

/// Decodes and checks arguments: `BadPayload` on any violation.
pub fn decode_args<A: Args>(payload: &[u8]) -> Result<A, String> {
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

/// Runs a query returning `Option<R>`.
pub fn query_one<A: Args, T: Serialize>(
    payload: &[u8],
    run: impl FnOnce(A) -> Result<Option<T>, RtError>,
) -> Result<Response, RtError> {
    match decode_args(payload) {
        Ok(args) => Ok(Response::ok(payload::encode(&run(args)?), 0)),
        Err(message) => Ok(bad_payload(message)),
    }
}

/// Runs a query returning `Seq<R>`: the rows as payload, `truncated` as
/// flag.
pub fn query_seq<A: Args, T: Serialize>(
    payload: &[u8],
    run: impl FnOnce(A) -> Result<Rows<T>, RtError>,
) -> Result<Response, RtError> {
    match decode_args(payload) {
        Ok(args) => {
            let rows = run(args)?;
            let flags = if rows.truncated {
                mesa_proto::frame::FLAG_TRUNCATED
            } else {
                0
            };
            Ok(Response::ok(payload::encode(&rows.rows), flags))
        }
        Err(message) => Ok(bad_payload(message)),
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
