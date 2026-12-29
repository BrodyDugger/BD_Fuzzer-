// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Random inputs.

use dumbfuzz::input::random_input;
use dumbfuzz::rng::Rng;
use std::collections::HashSet;

#[test]
fn length_never_exceeds_max_and_varies() {
    let mut rng = Rng::new(11);
    let mut lengths = HashSet::new();
    for _ in 0..1000 {
        let input = random_input(&mut rng, 64);
        assert!(input.len() <= 64);
        lengths.insert(input.len());
    }
    assert!(lengths.contains(&0), "never produced an empty input");
    assert!(lengths.len() > 32, "lengths barely vary: {}", lengths.len());
}

#[test]
fn max_len_zero_gives_empty_inputs() {
    let mut rng = Rng::new(11);
    assert!(random_input(&mut rng, 0).is_empty());
}

#[test]
fn same_seed_gives_same_inputs() {
    let mut a = Rng::new(5);
    let mut b = Rng::new(5);
    for _ in 0..50 {
        assert_eq!(random_input(&mut a, 64), random_input(&mut b, 64));
    }
}
