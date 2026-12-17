//! The permutation behind `auto` (`spec/keys.md`, final; ADR 0006, 0013).
//!
//! Each table counts inserts in the catalog. The counter value `c` (from
//! 1; 0 is never handed out) becomes the key `P_K(c)`, where `P_K` is a
//! permutation of the 64-bit numbers under the table's own random 128-bit
//! key `K`:
//!
//! - a balanced Feistel network, `L` = upper 32 bits, `R` = lower 32 bits;
//! - [`ROUNDS`] = 8 rounds `i = 0..7`: `(L, R) <- (R, L xor F_i(R))`;
//! - `F_i(x)` = the lower 32 bits of `SipHash-2-4_K([i] ++ BE32(x))`, a
//!   message of 5 bytes;
//! - the result is `L ++ R` after the last round, without a final swap.
//!
//! Each round is reversible (`(L, R) = (R' xor F_i(L'), L')`), so `P_K` is
//! a bijection: no two counter values ever give the same key, and
//! [`IdPermutation::counter`] recovers the counter from a key.

use crate::siphash::siphash24;

/// Rounds of the Feistel network. Fixed forever: changing it would change
/// every stored key (ADR 0013).
pub const ROUNDS: u8 = 8;

/// The permutation of one table.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct IdPermutation {
    key: [u8; 16],
}

impl std::fmt::Debug for IdPermutation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Not secret, but no reason to print it.
        f.write_str("IdPermutation(..)")
    }
}

impl IdPermutation {
    pub fn new(key: [u8; 16]) -> Self {
        IdPermutation { key }
    }

    pub fn key(&self) -> [u8; 16] {
        self.key
    }

    /// The round function `F_i`.
    fn f(&self, round: u8, half: u32) -> u32 {
        let mut msg = [0u8; 5];
        msg[0] = round;
        msg[1..].copy_from_slice(&half.to_be_bytes());
        siphash24(&self.key, &msg) as u32
    }

    /// The key for a counter value.
    pub fn id(&self, counter: u64) -> u64 {
        let (mut l, mut r) = ((counter >> 32) as u32, counter as u32);
        for i in 0..ROUNDS {
            (l, r) = (r, l ^ self.f(i, r));
        }
        (u64::from(l) << 32) | u64::from(r)
    }

    /// The counter value of a key: the inverse of [`IdPermutation::id`].
    pub fn counter(&self, id: u64) -> u64 {
        let (mut l, mut r) = ((id >> 32) as u32, id as u32);
        for i in (0..ROUNDS).rev() {
            (l, r) = (r ^ self.f(i, l), l);
        }
        (u64::from(l) << 32) | u64::from(r)
    }
}
