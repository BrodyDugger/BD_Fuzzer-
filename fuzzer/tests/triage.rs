// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Grouping crashes into bugs, from real reports.

use dumbfuzz::fingerprint::crash_key;
use dumbfuzz::minimize::{How, Stored};
use dumbfuzz::triage::{crash_location, Triage};

// Real reports from targets/toy/toy-cov.
const OVERFLOW_1: &str = include_str!("fixtures/reports/overflow-1.txt");
const OVERFLOW_2: &str = include_str!("fixtures/reports/overflow-2.txt");
const USE_AFTER_FREE: &str = include_str!("fixtures/reports/use-after-free.txt");

fn line_of(report: &str) -> (bool, u32) {
    let (file, line) = crash_location(report).expect("no location");
    (file.ends_with("/toy.c"), line)
}

#[test]
fn overflow_location_is_the_memcpy() {
    // Frame #0 is ASan's __asan_memcpy; the location is frame #1.
    assert_eq!(line_of(OVERFLOW_1), (true, 25));
}

#[test]
fn uaf_location_is_the_write() {
    assert_eq!(line_of(USE_AFTER_FREE), (true, 34));
}

#[test]
fn signal_crash_has_no_location() {
    assert_eq!(crash_location("killed by signal 6\n"), None);
}

#[test]
fn runtime_frames_are_skipped() {
    let report = "    #0 0x1 in forkserver /x/targets/runtime/cov_runtime.c:120:5\n    #1 0x2 in main /x/toy.c:41:5\n";
    assert_eq!(crash_location(report), Some(("/x/toy.c".to_string(), 41)));
}

#[test]
fn add_reports_a_new_bug_then_a_repeat() {
    let mut triage = Triage::default();
    assert!(triage.add(1, b"BBBBBBBBBB", OVERFLOW_1)); // first time: new
    assert!(!triage.add(2, b"BBBBBBBBBBBB", OVERFLOW_2)); // same bug: known
}

#[test]
fn add_reports_known_for_a_repeat_without_a_location() {
    // A signal-only report has location None; two of them are still one bug.
    let mut triage = Triage::default();
    assert!(triage.add(1, b"a", "killed by signal 11\n"));
    assert!(!triage.add(2, b"b", "killed by signal 11\n"));
}

#[test]
fn same_type_and_line_is_one_bug() {
    let mut triage = Triage::default();
    triage.add(1, b"BBBBBBBBBB", OVERFLOW_1);
    triage.add(2, b"BBBBBBBBBBBB", OVERFLOW_2);
    assert_eq!(triage.bugs().len(), 1);
    assert_eq!(triage.bugs()[0].count, 2);
    assert_eq!(triage.bugs()[0].bug_type, "heap-buffer-overflow");
}

#[test]
fn different_type_is_two_bugs() {
    let mut triage = Triage::default();
    triage.add(1, b"BBBBBBBBB", OVERFLOW_1);
    triage.add(2, b"FUZZ", USE_AFTER_FREE);
    let types: Vec<&str> = triage.bugs().iter().map(|bug| bug.bug_type.as_str()).collect();
    assert_eq!(types, ["heap-buffer-overflow", "heap-use-after-free"]);
}

#[test]
fn bug_knows_its_function() {
    // Frame #0 of the overflow is ASan's __asan_memcpy, not the target's.
    let mut triage = Triage::default();
    triage.add(1, b"BBBBBBBBB", OVERFLOW_1);
    triage.add(2, b"a", "killed by signal 6\n");
    let functions: Vec<Option<&str>> = triage.bugs().iter().map(|bug| bug.function.as_deref()).collect();
    assert_eq!(functions, [Some("parse"), None]);
}

#[test]
fn signal_crash_groups_by_type_alone() {
    let mut triage = Triage::default();
    triage.add(1, b"a", "killed by signal 6\n");
    triage.add(2, b"b", "killed by signal 6\n");
    triage.add(3, b"c", "killed by signal 11\n");
    let bugs = triage.bugs();
    assert_eq!(bugs.len(), 2);
    assert_eq!((bugs[0].bug_type.as_str(), bugs[0].count, &bugs[0].location), ("signal-6", 2, &None));
}

#[test]
fn shortest_input_wins() {
    let mut triage = Triage::default();
    triage.add(1, b"BBBBBBBBBBBB", OVERFLOW_1);
    triage.add(2, b"BBBBBBBBB", OVERFLOW_2);
    triage.add(3, b"BBBBBBBBBBB", OVERFLOW_1);
    assert_eq!(triage.bugs()[0].shortest, b"BBBBBBBBB");
}

#[test]
fn first_run_is_kept() {
    let mut triage = Triage::default();
    triage.add(7, b"BBBBBBBBBBBB", OVERFLOW_1);
    triage.add(9, b"BBBBBBBBB", OVERFLOW_2);
    assert_eq!(triage.bugs()[0].first_run, 7);
}

/// A crash as minimization stores it.
fn stored(report: &str, input: &[u8], original_len: usize) -> Stored {
    Stored { key: crash_key(report), input: input.to_vec(), original_len, tries: 7, how: How::Minimized }
}

#[test]
fn use_stored_shows_each_bugs_minimized_input() {
    let mut triage = Triage::default();
    triage.add(1, b"BBBBBBBBBBB", OVERFLOW_1);
    triage.add(2, b"FUZZ\xb6", USE_AFTER_FREE);
    // In the other order, so matching by position would fail.
    triage.use_stored(&[stored(USE_AFTER_FREE, b"FUZZ", 5), stored(OVERFLOW_1, b"BBBBBBBBB", 11)]);
    let bugs = triage.bugs();
    assert_eq!((bugs[0].shortest.as_slice(), bugs[0].minimized_from), (&b"BBBBBBBBB"[..], Some(11)));
    assert_eq!((bugs[1].shortest.as_slice(), bugs[1].minimized_from), (&b"FUZZ"[..], Some(5)));
}

#[test]
fn use_stored_takes_the_smallest_of_a_bugs_crashes() {
    // The same bug type and crash line, reached through another caller.
    let other_caller = OVERFLOW_1.replace(" in main ", " in other_main ");
    assert_ne!(crash_key(&other_caller), crash_key(OVERFLOW_1));
    let mut triage = Triage::default();
    triage.add(1, b"BBBBBBBBBBBB", OVERFLOW_1);
    triage.add(2, b"BBBBBBBBBBBBB", &other_caller);
    triage.use_stored(&[stored(OVERFLOW_1, b"BBBBBBBBBB", 12), stored(&other_caller, b"BBBBBBBBB", 13)]);
    assert_eq!(triage.bugs().len(), 1);
    assert_eq!(triage.bugs()[0].shortest, b"BBBBBBBBB");
    assert_eq!(triage.bugs()[0].minimized_from, Some(13));
    assert_eq!(triage.bugs()[0].others, [b"BBBBBBBBBB".to_vec()]);
}

#[test]
fn use_stored_notes_no_size_for_an_input_that_did_not_shrink() {
    let mut triage = Triage::default();
    triage.add(1, b"FUZZ", USE_AFTER_FREE);
    triage.use_stored(&[stored(USE_AFTER_FREE, b"FUZZ", 4)]);
    assert_eq!(triage.bugs()[0].shortest, b"FUZZ");
    assert_eq!(triage.bugs()[0].minimized_from, None);
}
