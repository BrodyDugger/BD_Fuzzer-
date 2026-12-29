// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

use crate::rng::Rng;

/// A changed copy of `input`: 1 or 2 small edits stacked on top of each
/// other, each one of: flip a bit, set a byte to a random value, insert a
/// random byte, or delete a byte. More edits mostly undo the progress an
/// input carries (ISSUE-0006). The result is at most `max_len` bytes. An
/// edit that cannot apply (deleting from an empty input, inserting at
/// `max_len`) is skipped, so the result can occasionally equal the input.
///
/// When `dict` is non-empty two more edits join the mix — overwrite a span
/// with a dictionary token, and insert a token — so structured input is built
/// a whole keyword at a time. When `dict` is empty the selector and every
/// draw are exactly as before, so a no-dict run is byte-for-byte unchanged.
pub fn mutate(rng: &mut Rng, input: &[u8], max_len: usize, dict: &[Vec<u8>]) -> Vec<u8> {
    let mut out = input[..input.len().min(max_len)].to_vec();
    let last_op = if dict.is_empty() { 3 } else { 5 };
    for _ in 0..rng.range_inclusive(1, 2) {
        match rng.range_inclusive(0, last_op) {
            0 if !out.is_empty() => {
                let bit = rng.range_inclusive(0, out.len() * 8 - 1);
                out[bit / 8] ^= 1 << (bit % 8);
            }
            1 if !out.is_empty() => {
                let at = rng.range_inclusive(0, out.len() - 1);
                out[at] = rng.next_u64() as u8;
            }
            2 if out.len() < max_len => {
                let at = rng.range_inclusive(0, out.len());
                out.insert(at, rng.next_u64() as u8);
            }
            3 if !out.is_empty() => {
                let at = rng.range_inclusive(0, out.len() - 1);
                out.remove(at);
            }
            4 => {
                // Overwrite a span with a token, keeping the tail.
                let token = &dict[rng.range_inclusive(0, dict.len() - 1)];
                let at = rng.range_inclusive(0, out.len());
                let end = (at + token.len()).min(out.len());
                out.splice(at..end, token.iter().copied());
                out.truncate(max_len);
            }
            5 => {
                // Insert a token, shifting the tail along.
                let token = &dict[rng.range_inclusive(0, dict.len() - 1)];
                let at = rng.range_inclusive(0, out.len());
                out.splice(at..at, token.iter().copied());
                out.truncate(max_len);
            }
            _ => {} // this edit cannot apply to `out` as it is
        }
    }
    out
}

/// A crossover of two inputs: a random prefix of `a` followed by a random
/// suffix of `b`, truncated to `max_len`. Generic — it needs no format
/// knowledge, so the structure comes from the corpus entries themselves.
pub fn splice(rng: &mut Rng, a: &[u8], b: &[u8], max_len: usize) -> Vec<u8> {
    let i = rng.range_inclusive(0, a.len());
    let j = rng.range_inclusive(0, b.len());
    let mut out = a[..i].to_vec();
    out.extend_from_slice(&b[j..]);
    out.truncate(max_len);
    out
}
