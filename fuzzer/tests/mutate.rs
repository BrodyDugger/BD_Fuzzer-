// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Mutated inputs.

use dumbfuzz::mutate::{mutate, splice};
use dumbfuzz::rng::Rng;
use std::collections::HashSet;

#[test]
fn never_exceeds_max_len() {
    let mut rng = Rng::new(3);
    let mut input = b"12345678".to_vec();
    for _ in 0..1000 {
        input = mutate(&mut rng, &input, 8, &[]);
        assert!(input.len() <= 8, "{} bytes", input.len());
    }
}

#[test]
fn input_longer_than_max_len_is_cut() {
    let mut rng = Rng::new(3);
    for _ in 0..100 {
        assert!(mutate(&mut rng, b"0123456789", 4, &[]).len() <= 4);
    }
}

#[test]
fn empty_input_can_grow() {
    let mut rng = Rng::new(3);
    let outputs: Vec<Vec<u8>> = (0..100).map(|_| mutate(&mut rng, b"", 64, &[])).collect();
    assert!(outputs.iter().any(|out| !out.is_empty()), "never grew");
    // Only inserts apply to an empty input, and there are at most 2 edits.
    assert!(outputs.iter().all(|out| out.len() <= 2));
}

#[test]
fn at_most_two_edits() {
    // Each edit changes the length by at most 1, so 5 bytes stay 3 to 7.
    let mut rng = Rng::new(3);
    for _ in 0..1000 {
        let out = mutate(&mut rng, b"hello", 64, &[]);
        assert!((3..=7).contains(&out.len()), "{} bytes from 5", out.len());
    }
}

#[test]
fn max_len_zero_stays_empty() {
    let mut rng = Rng::new(3);
    for _ in 0..100 {
        assert!(mutate(&mut rng, b"", 0, &[]).is_empty());
    }
}

#[test]
fn same_seed_same_output() {
    let (mut a, mut b) = (Rng::new(9), Rng::new(9));
    for _ in 0..100 {
        assert_eq!(mutate(&mut a, b"hello", 64, &[]), mutate(&mut b, b"hello", 64, &[]));
    }
}

#[test]
fn usually_changes_the_input() {
    let mut rng = Rng::new(3);
    let changed = (0..100).filter(|_| mutate(&mut rng, b"hello", 64, &[]) != b"hello").count();
    assert!(changed >= 90, "only {changed} of 100 changed");
}

#[test]
fn can_reach_every_kind_of_edit() {
    let mut rng = Rng::new(3);
    let mut lengths = HashSet::new();
    let mut same_length_changes = 0;
    for _ in 0..1000 {
        let out = mutate(&mut rng, b"hello", 64, &[]);
        lengths.insert(out.len().cmp(&5));
        if out.len() == 5 && out != b"hello" {
            same_length_changes += 1;
        }
    }
    assert_eq!(lengths.len(), 3, "lengths never went {:?}", lengths);
    assert!(same_length_changes > 0, "no flip or set ever happened alone");
}

#[test]
fn token_op_can_insert_a_token() {
    let mut rng = Rng::new(3);
    let dict = vec![b"ABCD".to_vec()];
    let found = (0..200).any(|_| {
        mutate(&mut rng, b"xx", 64, &dict)
            .windows(4)
            .any(|w| w == b"ABCD")
    });
    assert!(found, "a dictionary token never landed whole in the output");
}

#[test]
fn token_longer_than_max_len_is_clamped() {
    let mut rng = Rng::new(3);
    let dict = vec![b"ABCDEFGH".to_vec()];
    for _ in 0..200 {
        assert!(mutate(&mut rng, b"xy", 4, &dict).len() <= 4);
    }
}

#[test]
fn splice_is_prefix_of_a_plus_suffix_of_b() {
    let mut rng = Rng::new(5);
    for _ in 0..200 {
        let out = splice(&mut rng, b"AAAA", b"BBBB", 64);
        let a_count = out.iter().take_while(|&&c| c == b'A').count();
        assert!(out[a_count..].iter().all(|&c| c == b'B'), "{out:?}");
    }
}

#[test]
fn splice_clamps_to_max_len() {
    let mut rng = Rng::new(5);
    for _ in 0..200 {
        assert!(splice(&mut rng, b"AAAAAAAA", b"BBBBBBBB", 4).len() <= 4);
    }
}
