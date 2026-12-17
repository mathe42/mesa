//! Method IDs and abort codes (`spec/protocol.md`, section 3). Both are
//! stable: they end up in clients built against a server.

use sha2::{Digest, Sha256};

/// The first four bytes of SHA-256 over `text`, big-endian.
fn hash32(text: &str) -> u32 {
    let digest = Sha256::digest(text.as_bytes());
    u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]])
}

/// The method ID of an operation: the first four bytes of SHA-256 over its
/// canonical signature, such as
/// `txn add_todo(Id<lists>,str[..200],Priority,timestamp?)->Id<todos>`.
/// A changed type gives a new ID, so an old client cannot call a changed
/// method by mistake.
pub fn method_id(signature: &str) -> u32 {
    hash32(signature)
}

/// Bit 31 is set in the code of every `abort Name` and in no built-in code.
pub const USER_ABORT_BIT: u32 = 0x8000_0000;

/// Built-in abort: a unique index would hold the same values twice.
pub const CONFLICT: u32 = 1;
/// Built-in abort: a `ref` field names a row that does not exist.
pub const REFERENCE_MISSING: u32 = 2;
/// Built-in abort: a deleted row is still referenced.
pub const REFERENCE_IN_USE: u32 = 3;

/// The built-in aborts every transaction has, with their fixed codes.
pub const BUILTIN_ABORTS: &[(&str, u32)] = &[
    ("Conflict", CONFLICT),
    ("ReferenceMissing", REFERENCE_MISSING),
    ("ReferenceInUse", REFERENCE_IN_USE),
];

/// The code of an abort: fixed for the built-in errors, otherwise the
/// first four bytes of SHA-256 over `abort <Name>` with bit 31 set. The
/// code depends on the name only, not on the transaction or the order of
/// the aborts in it.
pub fn abort_code(name: &str) -> u32 {
    match BUILTIN_ABORTS.iter().find(|(n, _)| *n == name) {
        Some((_, code)) => *code,
        None => hash32(&format!("abort {name}")) | USER_ABORT_BIT,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_ids_are_fixed() {
        // These values must never change (`spec/protocol.md`).
        let sig = "txn add_todo(Id<lists>,str[..200],Priority,timestamp?)->Id<todos>";
        assert_eq!(method_id(sig), 0xc094_4b7e);
        assert_eq!(
            method_id("abc"),
            0xba78_16bf,
            "SHA-256(\"abc\") = ba7816bf…"
        );
    }

    #[test]
    fn abort_codes() {
        assert_eq!(abort_code("Conflict"), 1);
        assert_eq!(abort_code("ReferenceMissing"), 2);
        assert_eq!(abort_code("ReferenceInUse"), 3);
        let c = abort_code("NotFound");
        assert_ne!(c & USER_ABORT_BIT, 0);
        assert_eq!(
            c, 0xa2d3_879d,
            "SHA-256(\"abort NotFound\") = 22d3879d…, bit 31 set"
        );
        assert_ne!(abort_code("NotFound"), abort_code("NotEmpty"));
    }
}
