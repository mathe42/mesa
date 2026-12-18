//! The data format of postcard 1.x, read and written without serde, for
//! generated code (ADR 0018). The bytes are those of postcard: rows
//! (`spec/storage.md`, section 4) and payloads (`spec/protocol.md`,
//! section 4) stay the same.
//!
//! The rules of postcard 1.2 that matter here:
//!
//! - unsigned integers are varints (LEB128), at most 10 bytes for `u64`
//!   and 5 for `u32`; the last of the maximum number of bytes may only
//!   carry the bits that are left; longer than necessary encodings are
//!   accepted;
//! - `i64` is zigzag, then varint;
//! - `bool` is one byte 0 or 1, an `Option` one tag byte 0 or 1 before the
//!   value;
//! - a string is its length in bytes as varint, then valid UTF-8;
//! - an enum is the variant number as `u32` varint;
//! - a sequence is its length as varint, then the elements; structs and
//!   tuples are their fields one after the other.
//!
//! A reader returns `None` for anything postcard rejects. Generated code
//! then falls back to serde, so that error messages stay the same.

/// Reads values from bytes, front to back.
#[derive(Clone, Debug)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { bytes, pos: 0 }
    }

    /// How many bytes are read.
    #[inline]
    pub fn pos(&self) -> usize {
        self.pos
    }

    /// Whether all bytes are read.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.pos == self.bytes.len()
    }

    #[inline]
    pub fn byte(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    #[inline]
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        let s = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(s)
    }

    #[inline(always)]
    pub fn u64(&mut self) -> Option<u64> {
        let rest = &self.bytes[self.pos..];
        let first = *rest.first()?;
        if first < 0x80 {
            self.pos += 1;
            return Some(u64::from(first));
        }
        // Eight bytes at once: where the varint ends, and its 7-bit groups
        // put together without a loop. Longer ones go on byte by byte.
        if let Some(word) = rest.get(..8) {
            let w = u64::from_le_bytes(word.try_into().expect("8 bytes"));
            let stops = !w & 0x8080_8080_8080_8080;
            let len = if stops == 0 {
                8
            } else {
                (stops.trailing_zeros() / 8 + 1) as usize
            };
            let x = if len == 8 {
                w
            } else {
                w & ((1u64 << (8 * len)) - 1)
            } & 0x7f7f_7f7f_7f7f_7f7f;
            let low = (x & 0x7f)
                | ((x >> 1) & (0x7f << 7))
                | ((x >> 2) & (0x7f << 14))
                | ((x >> 3) & (0x7f << 21))
                | ((x >> 4) & (0x7f << 28))
                | ((x >> 5) & (0x7f << 35))
                | ((x >> 6) & (0x7f << 42))
                | ((x >> 7) & (0x7f << 49));
            if stops != 0 {
                self.pos += len;
                return Some(low);
            }
            // Bytes 9 and 10: the last may carry one bit.
            let b8 = *rest.get(8)?;
            let mut out = low | (u64::from(b8 & 0x7f) << 56);
            if b8 < 0x80 {
                self.pos += 9;
                return Some(out);
            }
            let b9 = *rest.get(9)?;
            if b9 > 0x01 {
                return None;
            }
            out |= u64::from(b9) << 63;
            self.pos += 10;
            return Some(out);
        }
        let mut out = 0u64;
        for (i, &b) in rest.iter().take(10).enumerate() {
            out |= u64::from(b & 0x7f) << (7 * i);
            if b < 0x80 {
                if i == 9 && b > 0x01 {
                    return None;
                }
                self.pos += i + 1;
                return Some(out);
            }
        }
        None
    }

    /// Skips a `u64` varint (also a key or a zigzag `i64`) without putting
    /// its value together: what postcard accepts as `u64`, at most 10 bytes
    /// with at most one bit in the tenth (ADR 0021).
    #[inline(always)]
    pub fn skip_varint(&mut self) -> Option<()> {
        let rest = &self.bytes[self.pos..];
        if let Some(word) = rest.get(..8) {
            let w = u64::from_le_bytes(word.try_into().expect("8 bytes"));
            let stops = !w & 0x8080_8080_8080_8080;
            if stops != 0 {
                self.pos += (stops.trailing_zeros() / 8 + 1) as usize;
                return Some(());
            }
            // Bytes 9 and 10: the last may carry one bit.
            if *rest.get(8)? < 0x80 {
                self.pos += 9;
                return Some(());
            }
            if *rest.get(9)? > 0x01 {
                return None;
            }
            self.pos += 10;
            return Some(());
        }
        for (i, &b) in rest.iter().enumerate() {
            if b < 0x80 {
                self.pos += i + 1;
                return Some(());
            }
        }
        None
    }

    #[inline]
    pub fn u32(&mut self) -> Option<u32> {
        let rest = &self.bytes[self.pos..];
        let mut out = 0u32;
        for (i, &b) in rest.iter().take(5).enumerate() {
            out |= u32::from(b & 0x7f) << (7 * i);
            if b < 0x80 {
                if i == 4 && b > 0x0f {
                    return None;
                }
                self.pos += i + 1;
                return Some(out);
            }
        }
        None
    }

    #[inline]
    pub fn i64(&mut self) -> Option<i64> {
        let n = self.u64()?;
        Some(((n >> 1) as i64) ^ -((n & 1) as i64))
    }

    #[inline]
    pub fn bool(&mut self) -> Option<bool> {
        match self.byte()? {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    /// The tag of an `Option`: whether a value follows.
    #[inline]
    pub fn option(&mut self) -> Option<bool> {
        self.bool()
    }

    /// A length: of a string or a sequence.
    #[inline]
    pub fn len(&mut self) -> Option<usize> {
        usize::try_from(self.u64()?).ok()
    }

    /// Steps over a string: its length and that many bytes, without the
    /// UTF-8 check. For the server, which copies stored strings and never
    /// makes a `&str` of them (ADR 0020, E5).
    #[inline]
    pub fn skip_str(&mut self) -> Option<()> {
        let n = self.len()?;
        self.take(n).map(|_| ())
    }

    #[inline]
    pub fn str(&mut self) -> Option<&'a str> {
        let n = self.len()?;
        std::str::from_utf8(self.take(n)?).ok()
    }

    /// The number of an enum variant, below `count`.
    #[inline]
    pub fn variant(&mut self, count: u32) -> Option<u32> {
        self.u32().filter(|v| *v < count)
    }
}

/// A value in the data format of postcard, read and written by generated
/// code.
pub trait Wire: Sized {
    fn read(r: &mut Reader<'_>) -> Option<Self>;
    fn write(&self, out: &mut Vec<u8>);
}

/// Reads one value that takes all of `bytes`.
#[inline]
pub fn exact<T>(bytes: &[u8], read: impl FnOnce(&mut Reader<'_>) -> Option<T>) -> Option<T> {
    let mut r = Reader::new(bytes);
    let v = read(&mut r)?;
    r.is_empty().then_some(v)
}

/// Reads an `Option<T>`.
#[inline]
pub fn read_option<T: Wire>(r: &mut Reader<'_>) -> Option<Option<T>> {
    Some(if r.option()? { Some(T::read(r)?) } else { None })
}

/// Reads a sequence of `T`.
#[inline]
pub fn read_seq<T: Wire>(r: &mut Reader<'_>) -> Option<Vec<T>> {
    let n = r.len()?;
    // Every element takes at least one byte: no more room than bytes left.
    let mut v = Vec::with_capacity(n.min(r.bytes.len() - r.pos));
    for _ in 0..n {
        v.push(T::read(r)?);
    }
    Some(v)
}

/// Writes an `Option<T>`.
#[inline]
pub fn write_option<T: Wire>(v: &Option<T>, out: &mut Vec<u8>) {
    match v {
        Some(x) => {
            out.push(1);
            x.write(out);
        }
        None => out.push(0),
    }
}

/// Writes a sequence of `T`.
#[inline]
pub fn write_seq<T: Wire>(v: &[T], out: &mut Vec<u8>) {
    put_u64(out, v.len() as u64);
    for x in v {
        x.write(out);
    }
}

/// The number of bytes of `v` as varint.
#[inline]
pub fn varint_len(mut v: u64) -> usize {
    let mut n = 1;
    while v >= 0x80 {
        v >>= 7;
        n += 1;
    }
    n
}

#[inline]
pub fn put_u64(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push((v as u8) | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

/// `v` as varint into a buffer on the stack; returns the number of bytes,
/// the same bytes as [`put_u64`].
#[inline]
pub fn varint_into(buf: &mut [u8; 10], mut v: u64) -> usize {
    let mut n = 0;
    while v >= 0x80 {
        buf[n] = (v as u8) | 0x80;
        v >>= 7;
        n += 1;
    }
    buf[n] = v as u8;
    n + 1
}

#[inline]
pub fn put_u32(out: &mut Vec<u8>, v: u32) {
    put_u64(out, u64::from(v));
}

#[inline]
pub fn put_i64(out: &mut Vec<u8>, v: i64) {
    put_u64(out, ((v << 1) ^ (v >> 63)) as u64);
}

#[inline]
pub fn put_bool(out: &mut Vec<u8>, v: bool) {
    out.push(u8::from(v));
}

#[inline]
pub fn put_str(out: &mut Vec<u8>, v: &str) {
    put_u64(out, v.len() as u64);
    out.extend_from_slice(v.as_bytes());
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use serde::{Deserialize, Serialize};

    use super::*;

    proptest! {
        /// `skip_str` steps over what `str` reads, and over any bytes of
        /// the right length, UTF-8 or not (ADR 0020, E5).
        #[test]
        fn skip_str_steps_over_any_string(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
            let mut enc = Vec::new();
            put_u64(&mut enc, bytes.len() as u64);
            enc.extend_from_slice(&bytes);
            enc.push(0x2A);
            let mut r = Reader::new(&enc);
            prop_assert_eq!(r.skip_str(), Some(()));
            prop_assert_eq!(r.byte(), Some(0x2A));
            let mut r = Reader::new(&enc);
            prop_assert_eq!(r.str().is_some(), std::str::from_utf8(&bytes).is_ok());
            // Cut short: refused.
            let mut r = Reader::new(&enc[..enc.len() - 2]);
            prop_assert_eq!(r.skip_str(), None);
        }

        #[test]
        fn varint_into_writes_what_put_u64_writes(v in any::<u64>()) {
            let mut buf = [0u8; 10];
            let n = varint_into(&mut buf, v);
            let mut out = Vec::new();
            put_u64(&mut out, v);
            prop_assert_eq!(&buf[..n], &out[..]);
            prop_assert_eq!(n, varint_len(v));
        }
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    enum Three {
        A,
        B,
        C,
    }

    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct All {
        a: u64,
        b: i64,
        c: bool,
        d: String,
        e: Option<i64>,
        f: Three,
        g: Vec<Option<String>>,
    }

    fn three(v: u32) -> Three {
        [Three::A, Three::B, Three::C][v as usize].clone()
    }

    impl Wire for All {
        fn read(r: &mut Reader<'_>) -> Option<All> {
            let a = r.u64()?;
            let b = r.i64()?;
            let c = r.bool()?;
            let d = r.str()?.to_owned();
            let e = if r.option()? { Some(r.i64()?) } else { None };
            let f = three(r.variant(3)?);
            let n = r.len()?;
            let mut g = Vec::new();
            for _ in 0..n {
                g.push(if r.option()? {
                    Some(r.str()?.to_owned())
                } else {
                    None
                });
            }
            Some(All {
                a,
                b,
                c,
                d,
                e,
                f,
                g,
            })
        }

        fn write(&self, out: &mut Vec<u8>) {
            put_u64(out, self.a);
            put_i64(out, self.b);
            put_bool(out, self.c);
            put_str(out, &self.d);
            match self.e {
                Some(x) => {
                    out.push(1);
                    put_i64(out, x);
                }
                None => out.push(0),
            }
            put_u32(out, self.f.clone() as u32);
            put_u64(out, self.g.len() as u64);
            for x in &self.g {
                match x {
                    Some(s) => {
                        out.push(1);
                        put_str(out, s);
                    }
                    None => out.push(0),
                }
            }
        }
    }

    fn all() -> impl Strategy<Value = All> {
        (
            any::<u64>(),
            any::<i64>(),
            any::<bool>(),
            ".{0,20}",
            any::<Option<i64>>(),
            0u32..3,
            prop::collection::vec(prop::option::of(".{0,5}"), 0..4),
        )
            .prop_map(|(a, b, c, d, e, f, g)| All {
                a,
                b,
                c,
                d,
                e,
                f: three(f),
                g,
            })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        /// The same bytes as postcard, and back.
        #[test]
        fn writes_what_postcard_writes(v in all()) {
            let mut out = Vec::new();
            v.write(&mut out);
            prop_assert_eq!(&out, &postcard::to_allocvec(&v).unwrap());
            prop_assert_eq!(exact(&out, All::read), Some(v));
        }

        /// On any bytes, both accept the same value or both refuse.
        #[test]
        fn reads_what_postcard_reads(bytes in prop::collection::vec(any::<u8>(), 0..40)) {
            let ours = exact(&bytes, All::read);
            let theirs = postcard::from_bytes::<All>(&bytes)
                .ok()
                .filter(|_| postcard::take_from_bytes::<All>(&bytes).is_ok_and(|(_, rest)| rest.is_empty()));
            prop_assert_eq!(ours, theirs);
        }

        /// Varints at the edges: as postcard, including overlong encodings
        /// and the last byte.
        #[test]
        fn varints_as_postcard(bytes in prop::collection::vec(prop_oneof![Just(0x80u8), Just(0xffu8), Just(0x00), Just(0x01), Just(0x0f), Just(0x10), Just(0x02)], 1..12)) {
            prop_assert_eq!(exact(&bytes, |r| r.u64()), postcard::from_bytes::<u64>(&bytes).ok().filter(|_| postcard::take_from_bytes::<u64>(&bytes).is_ok_and(|(_, r)| r.is_empty())));
            prop_assert_eq!(exact(&bytes, |r| r.u32()), postcard::from_bytes::<u32>(&bytes).ok().filter(|_| postcard::take_from_bytes::<u32>(&bytes).is_ok_and(|(_, r)| r.is_empty())));
            prop_assert_eq!(exact(&bytes, |r| r.i64()), postcard::from_bytes::<i64>(&bytes).ok().filter(|_| postcard::take_from_bytes::<i64>(&bytes).is_ok_and(|(_, r)| r.is_empty())));
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(20000))]

        /// A varint followed by more bytes: value and length as postcard,
        /// on the word-at-a-time path and the byte loop.
        #[test]
        fn varint_prefix_as_postcard(
            bytes in prop::collection::vec(
                prop_oneof![any::<u8>(), 0x80u8..=0xff, 0x80u8..=0xff, 0u8..2],
                0..16,
            )
        ) {
            let mut r = Reader::new(&bytes);
            let ours = r.u64().map(|v| (v, bytes.len() - r.pos()));
            let theirs = postcard::take_from_bytes::<u64>(&bytes).ok().map(|(v, rest)| (v, rest.len()));
            prop_assert_eq!(ours, theirs);
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(20000))]

        /// Skipping accepts what postcard reads as `u64` and stops where it
        /// does, on the word-at-a-time path and the byte loop.
        #[test]
        fn skipping_a_varint_as_postcard(
            bytes in prop::collection::vec(
                prop_oneof![any::<u8>(), 0x80u8..=0xff, 0x80u8..=0xff, 0u8..2],
                0..16,
            )
        ) {
            let mut r = Reader::new(&bytes);
            let ours = r.skip_varint().map(|()| bytes.len() - r.pos());
            let theirs = postcard::take_from_bytes::<u64>(&bytes).ok().map(|(_, rest)| rest.len());
            prop_assert_eq!(ours, theirs);
        }
    }

    #[test]
    fn lengths() {
        for v in [0u64, 1, 127, 128, 16383, 16384, u64::MAX] {
            let mut out = Vec::new();
            put_u64(&mut out, v);
            assert_eq!(out.len(), varint_len(v), "{v}");
        }
    }
}
