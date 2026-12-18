//! Payloads (`spec/protocol.md`, section 4): postcard 1.x, the same data
//! format as stored rows. Parameters are encoded as a tuple in parameter
//! order; results as the returned value.

use serde::Serialize;
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};

/// Encodes a value with postcard.
pub fn encode<T: Serialize>(value: &T) -> Vec<u8> {
    postcard::to_allocvec(value).expect("payloads consist of plain values that postcard encodes")
}

/// Appends the postcard encoding of a value to `out`: the same bytes as
/// [`encode`], without a buffer of its own.
#[inline]
pub fn encode_into<T: Serialize>(value: &T, out: &mut Vec<u8>) {
    postcard::serialize_with_flavor(value, Append(out))
        .expect("payloads consist of plain values that postcard encodes")
}

/// A postcard flavor that appends to a vector, slices at once (the
/// flavor of `to_extend` appends byte by byte).
struct Append<'a>(&'a mut Vec<u8>);

impl postcard::ser_flavors::Flavor for Append<'_> {
    type Output = ();

    #[inline(always)]
    fn try_push(&mut self, data: u8) -> postcard::Result<()> {
        self.0.push(data);
        Ok(())
    }

    #[inline(always)]
    fn try_extend(&mut self, data: &[u8]) -> postcard::Result<()> {
        self.0.extend_from_slice(data);
        Ok(())
    }

    fn finalize(self) -> postcard::Result<()> {
        Ok(())
    }
}

/// Decodes a payload. Bytes left after the value are an error, so that
/// every accepted payload is exactly one value.
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, String> {
    let (value, rest) = postcard::take_from_bytes(bytes).map_err(|e| e.to_string())?;
    if rest.is_empty() {
        Ok(value)
    } else {
        Err(format!("{} Bytes nach dem letzten Wert", rest.len()))
    }
}

/// The fingerprint of the parameters of a call: SHA-256 over their
/// canonical encoding, which is the postcard encoding of the decoded
/// values ([`encode`] after [`decode`]), not the bytes as received.
pub fn fingerprint(canonical: &[u8]) -> [u8; 32] {
    Sha256::digest(canonical).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parameters_as_tuple() {
        // add_todo(list = 300, title = "Milch", priority = high (2), due = none)
        let bytes = encode(&(300u64, "Milch", 2u32, None::<i64>));
        assert_eq!(
            bytes,
            [0xAC, 0x02, 0x05, b'M', b'i', b'l', b'c', b'h', 0x02, 0x00]
        );
        let back: (u64, String, u32, Option<i64>) = decode(&bytes).unwrap();
        assert_eq!(back, (300, "Milch".to_string(), 2, None));
    }

    #[test]
    fn encode_into_appends_the_same_bytes() {
        let value = (300u64, "Milch", 2u32, None::<i64>);
        let mut out = vec![9, 9];
        encode_into(&value, &mut out);
        assert_eq!(out[..2], [9, 9]);
        assert_eq!(out[2..], encode(&value)[..]);
    }

    #[test]
    fn trailing_bytes_are_rejected() {
        let mut bytes = encode(&(1u64,));
        bytes.push(0);
        assert!(decode::<(u64,)>(&bytes).is_err());
        assert!(decode::<(u64,)>(&[]).is_err());
    }

    #[test]
    fn fingerprint_is_sha256() {
        assert_eq!(
            fingerprint(b"abc")[..4],
            [0xba, 0x78, 0x16, 0xbf],
            "SHA-256(\"abc\")"
        );
    }
}
