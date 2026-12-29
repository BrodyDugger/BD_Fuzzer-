// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

use crate::rng::Rng;

/// A fresh random input: length uniform in `0..=max_len`, every byte random.
/// No mutation and no feedback; that is what makes this fuzzer "dumb".
pub fn random_input(rng: &mut Rng, max_len: usize) -> Vec<u8> {
    let len = rng.range_inclusive(0, max_len);
    let mut buf = vec![0u8; len];
    rng.fill_bytes(&mut buf);
    buf

}
