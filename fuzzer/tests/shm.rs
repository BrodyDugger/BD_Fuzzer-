// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The coverage map the fuzzer shares with the target.

mod common;

use common::{c_fixture, run};
use dumbfuzz::shm::{CoverageMap, MAP_SIZE};

#[test]
fn map_is_cleared() {
    let mut map = CoverageMap::new().unwrap();
    assert!(run(&c_fixture("branches"), b"A", &[("DUMBFUZZ_SHM_ID", map.id().to_string())]));
    assert!(map.as_slice().iter().any(|&b| b != 0));
    map.clear();
    assert_eq!(map.as_slice().len(), MAP_SIZE);
    assert!(map.as_slice().iter().all(|&b| b == 0));
}
