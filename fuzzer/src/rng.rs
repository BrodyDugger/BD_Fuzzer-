// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

/// xorshift64*: small, fast, and deterministic. Not cryptographic; it only
/// has to be reproducible from a seed so that a run can be replayed.
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Rng {
        // xorshift never leaves 0, so a 0 seed is swapped for a fixed constant.
        let state = if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed };
        Rng { state }
    }

    pub fn next_u64(&mut self) -> u64 {
        // xorshift64* algorithm
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }

    /// A value in `lo..=hi`. Modulo bias is fine for fuzzing.
    pub fn range_inclusive(&mut self, lo: usize, hi: usize) -> usize {
        assert!(lo <= hi, "empty range {lo}..={hi}");
        match ((hi - lo) as u64).checked_add(1) {
            Some(span) => lo + (self.next_u64() % span) as usize,
            None => self.next_u64() as usize, // the whole of usize
        }
    }

    /// An index into `weights`, chosen with probability proportional to its
    /// weight. `weights` must be non-empty, finite, non-negative, with a
    /// positive sum. Deterministic for a given seed.
    pub fn weighted_index(&mut self, weights: &[f64]) -> usize {
        assert!(!weights.is_empty(), "weighted_index needs at least one weight");
        let total: f64 = weights.iter().sum();
        // A fraction in [0, 1) from the top 53 bits, then scaled to the sum.
        let fraction = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
        let mut target = fraction * total;
        for (index, &weight) in weights.iter().enumerate() {
            target -= weight;
            if target < 0.0 {
                return index;
            }
        }
        weights.len() - 1 // floating-point drift overshot the last boundary
    }

    pub fn fill_bytes(&mut self, buf: &mut [u8]) {
        for chunk in buf.chunks_mut(8) {
            let bytes = self.next_u64().to_le_bytes();
            chunk.copy_from_slice(&bytes[..chunk.len()]);
        }
    }
}
