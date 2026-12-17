//! SipHash-2-4 with 64-bit output, written after the reference
//! implementation by Jean-Philippe Aumasson and Daniel J. Bernstein
//! (<https://github.com/veorq/SipHash>, paper "SipHash: a fast short-input
//! PRF", 2012). It is the round function of the `auto` permutation
//! ([`crate::ids`]) and is checked against the 64 reference vectors.

/// SipHash-2-4 of `msg` under the 128-bit `key`. As in the reference, the
/// key is read as two little-endian words `k0 = key[0..8]` and
/// `k1 = key[8..16]`, and the result is the 64-bit word
/// `v0 ^ v1 ^ v2 ^ v3` (the reference writes it out little-endian).
pub fn siphash24(key: &[u8; 16], msg: &[u8]) -> u64 {
    let (k0, k1) = key.split_at(8);
    let k0 = u64::from_le_bytes(k0.try_into().expect("8 bytes"));
    let k1 = u64::from_le_bytes(k1.try_into().expect("8 bytes"));
    let mut v = [
        k0 ^ 0x736f_6d65_7073_6575,
        k1 ^ 0x646f_7261_6e64_6f6d,
        k0 ^ 0x6c79_6765_6e65_7261,
        k1 ^ 0x7465_6462_7974_6573,
    ];

    let (blocks, rest) = msg.as_chunks::<8>();
    for block in blocks {
        compress(&mut v, u64::from_le_bytes(*block));
    }
    // The last block: the remaining bytes little-endian, the message
    // length modulo 256 in the top byte.
    let mut last = [0u8; 8];
    last[..rest.len()].copy_from_slice(rest);
    last[7] = msg.len() as u8;
    compress(&mut v, u64::from_le_bytes(last));

    v[2] ^= 0xff;
    for _ in 0..4 {
        round(&mut v);
    }
    v[0] ^ v[1] ^ v[2] ^ v[3]
}

/// One message word with two rounds (the "2" in SipHash-2-4).
fn compress(v: &mut [u64; 4], m: u64) {
    v[3] ^= m;
    round(v);
    round(v);
    v[0] ^= m;
}

/// SipRound.
fn round(v: &mut [u64; 4]) {
    v[0] = v[0].wrapping_add(v[1]);
    v[1] = v[1].rotate_left(13);
    v[1] ^= v[0];
    v[0] = v[0].rotate_left(32);
    v[2] = v[2].wrapping_add(v[3]);
    v[3] = v[3].rotate_left(16);
    v[3] ^= v[2];
    v[0] = v[0].wrapping_add(v[3]);
    v[3] = v[3].rotate_left(21);
    v[3] ^= v[0];
    v[2] = v[2].wrapping_add(v[1]);
    v[1] = v[1].rotate_left(17);
    v[1] ^= v[2];
    v[2] = v[2].rotate_left(32);
}
