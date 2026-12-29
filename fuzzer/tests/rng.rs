// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The random number generator.

use dumbfuzz::rng::Rng;

#[test]
fn weighted_index_handles_one_and_equal_weights() {
    let mut rng = Rng::new(1);
    assert_eq!(rng.weighted_index(&[1.0]), 0); // single entry
    let mut seen = [0u32; 2];
    for _ in 0..1000 {
        seen[rng.weighted_index(&[1.0, 1.0])] += 1;
    }
    assert!(seen[0] > 300 && seen[1] > 300, "{seen:?}");
}

#[test]
fn weighted_index_is_proportional() {
    let mut rng = Rng::new(1);
    let mut seen = [0u32; 2];
    for _ in 0..4000 {
        seen[rng.weighted_index(&[3.0, 1.0])] += 1;
    }
    // ~75% index 0; generous bounds, deterministic for this seed.
    assert!((2700..=3300).contains(&seen[0]), "{seen:?}");
}

#[test]
fn weighted_index_never_starves_a_small_weight() {
    // The demerit floor: 1/(1+d) is never 0, so a penalized entry stays
    // reachable. A tiny weight must still be picked at least once.
    let mut rng = Rng::new(1);
    let picked_small = (0..5000).any(|_| rng.weighted_index(&[0.01, 1.0]) == 0);
    assert!(picked_small);
}

#[test]
fn same_seed_gives_same_sequence() {
    let mut a = Rng::new(42);
    let mut b = Rng::new(42);
    for _ in 0..100 {
        assert_eq!(a.next_u64(), b.next_u64());
    }
}

#[test]
fn different_seeds_give_different_sequences() {
    let mut a = Rng::new(1);
    let mut b = Rng::new(2);
    let xs: Vec<u64> = (0..10).map(|_| a.next_u64()).collect();
    let ys: Vec<u64> = (0..10).map(|_| b.next_u64()).collect();
    assert_ne!(xs, ys);
}

#[test]
fn zero_seed_does_not_stick_at_zero() {
    let mut r = Rng::new(0);
    assert!((0..100).any(|_| r.next_u64() != 0));
}

#[test]
fn range_inclusive_stays_in_bounds_and_hits_both_ends() {
    let mut r = Rng::new(7);
    let mut seen = [false; 4];
    for _ in 0..1000 {
        let v = r.range_inclusive(3, 6);
        assert!((3..=6).contains(&v), "{v} out of 3..=6");
        seen[v - 3] = true;
    }
    assert!(seen.iter().all(|&s| s), "missed a value: {seen:?}");
}

#[test]
fn range_inclusive_single_value_and_full_range() {
    let mut r = Rng::new(3);
    assert_eq!(r.range_inclusive(5, 5), 5);
    r.range_inclusive(0, usize::MAX); // must not overflow or divide by zero
}

#[test]
fn fill_bytes_handles_lengths_not_a_multiple_of_8() {
    let mut a = [0u8; 13];
    let mut b = [0u8; 13];
    Rng::new(9).fill_bytes(&mut a);
    Rng::new(9).fill_bytes(&mut b);
    assert_eq!(a, b);
    assert!(a.iter().any(|&x| x != 0));
}
