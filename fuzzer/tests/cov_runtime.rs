// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The coverage half of the C runtime, targets/runtime/cov_runtime.c, run as a
//! plain process (no forkserver).

mod common;

use common::{c_fixture, run, scratch_dir};
use dumbfuzz::shm::CoverageMap;
use std::fs;
use std::path::Path;

/// Reads a guard table: (guard, offset) per line.
fn guard_table(path: &Path) -> Vec<(usize, u64)> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|line| {
            let (guard, offset) = line.split_once(' ').expect("line is not `<g> 0x<offset>`");
            let offset = offset.strip_prefix("0x").expect("offset is not hex");
            (guard.parse().unwrap(), u64::from_str_radix(offset, 16).unwrap())
        })
        .collect()
}

#[test]
fn runs_normally_without_the_fuzzer() {
    assert!(run(&c_fixture("branches"), b"A", &[]));
}

#[test]
fn guard_table_lists_every_guard() {
    let table = scratch_dir("cov-table").join("guards");
    assert!(run(&c_fixture("branches"), b"A", &[("DUMBFUZZ_GUARDS", table.display().to_string())]));
    let guards = guard_table(&table);
    assert!(!guards.is_empty());
    for (i, (guard, _)) in guards.iter().enumerate() {
        assert_eq!(*guard, i + 1, "guards are not numbered 1..=N in order");
    }
}

#[test]
fn different_branches_set_different_bytes() {
    let table = scratch_dir("cov-branches").join("guards");
    let mut map = CoverageMap::new().unwrap();
    let env = [
        ("DUMBFUZZ_SHM_ID", map.id().to_string()),
        ("DUMBFUZZ_GUARDS", table.display().to_string()),
    ];

    assert!(run(&c_fixture("branches"), b"A", &env));
    let took_a = map.as_slice().to_vec();
    map.clear();
    assert!(run(&c_fixture("branches"), b"B", &env));
    let took_b = map.as_slice().to_vec();

    let n = guard_table(&table).len();
    assert_ne!(took_a, took_b, "both inputs set the same bytes");
    for map in [&took_a, &took_b] {
        assert_eq!(map[0], 0, "byte 0 is not a guard");
        assert!(map[1..=n].iter().any(|&b| b == 1), "no guard was set");
        assert!(map[n + 1..].iter().all(|&b| b == 0), "a byte past guard {n} was set");
    }
}
