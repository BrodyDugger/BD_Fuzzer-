// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! ISSUE-0013: a shallow crash must not starve a deep bug. The `starved`
//! fixture is the realistic shape of that problem — a shallow crash most inputs
//! hit (`shallow`) guarding a deep bug behind a byte staircase (`deep`), at two
//! distinct source locations triage keys apart. These tests confirm the fixture
//! builds under the runtime and that each path crashes where it should.
//!
//! The mechanism that answers the issue (crash-lineage deprioritization) is
//! proved directly and deterministically in `tests/guided.rs`
//! (`deprioritizing_a_known_crash_wastes_less_budget_refinding_it`): it re-finds
//! a known crash far less often, freeing budget. An end-to-end "finds the deep
//! bug for more seeds" campaign against this binary is not a reliable proof —
//! the deep bug sits behind a coordinated four-byte staircase whose every
//! near-miss crashes shallow, so it is effectively unreachable within any sane
//! fuzzing budget (measured 0/10 seeds with and without the mechanism), and the
//! mechanism only reweights the fallback half of parent selection, not the
//! always-newest half. See the issue for the full write-up.

mod common;

use common::c_fixture;
use dumbfuzz::forkserver::ForkserverTarget;
use dumbfuzz::target::{Outcome, Target};
use std::time::Duration;

const T: Duration = Duration::from_secs(5);

fn target() -> ForkserverTarget {
    ForkserverTarget::start(vec![c_fixture("starved").display().to_string()], T, None).unwrap()
}

#[test]
fn a_shallow_input_crashes_in_shallow() {
    match target().run(b"zzz").unwrap() {
        Outcome::Crash { report } => {
            assert!(report.contains("heap-buffer-overflow"), "{report}");
            assert!(report.contains("in shallow") && report.contains("starved.c"), "{report}");
        }
        other => panic!("expected Crash, got {other:?}"),
    }
}

#[test]
fn the_trigger_input_crashes_in_deep() {
    match target().run(b"FUZX").unwrap() {
        Outcome::Crash { report } => {
            assert!(report.contains("in deep") && report.contains("starved.c"), "{report}");
        }
        other => panic!("expected Crash, got {other:?}"),
    }
}
