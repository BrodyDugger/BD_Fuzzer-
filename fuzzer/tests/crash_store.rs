// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

mod common;

use common::{file_names, scratch_dir};
use dumbfuzz::crash_store::save_crash;
use std::fs;

#[test]
fn creates_missing_directories_and_writes_input_and_report() {
    let dir = scratch_dir("store-creates").join("out/crashes");
    assert!(save_crash(&dir, b"BBBBBBBBB", "the report").unwrap());

    let names = file_names(&dir);
    assert_eq!(names.len(), 2, "{names:?}");
    let input = &names[0]; // "crash-<hash>" sorts before "crash-<hash>.txt"
    assert!(input.starts_with("crash-"), "{input}");
    assert_eq!(names[1], format!("{input}.txt"));
    assert_eq!(fs::read(dir.join(input)).unwrap(), b"BBBBBBBBB");
    assert_eq!(fs::read_to_string(dir.join(&names[1])).unwrap(), "the report");
}

#[test]
fn same_input_is_stored_once() {
    let dir = scratch_dir("store-once");
    assert!(save_crash(&dir, b"x", "first").unwrap());
    assert!(!save_crash(&dir, b"x", "second").unwrap(), "a repeat must report false");
    let names = file_names(&dir);
    assert_eq!(names.len(), 2, "{names:?}");
    assert_eq!(fs::read_to_string(dir.join(&names[1])).unwrap(), "first");
}

#[test]
fn different_inputs_are_stored_separately() {
    let dir = scratch_dir("store-different");
    assert!(save_crash(&dir, b"a", "r").unwrap());
    assert!(save_crash(&dir, b"b", "r").unwrap());
    assert_eq!(file_names(&dir).len(), 4);
}

#[test]
fn empty_input_works() {
    let dir = scratch_dir("store-empty");
    assert!(save_crash(&dir, b"", "r").unwrap());
    let names = file_names(&dir);
    assert_eq!(fs::read(dir.join(&names[0])).unwrap(), b"");
}
