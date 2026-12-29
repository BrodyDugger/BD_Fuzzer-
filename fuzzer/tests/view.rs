// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Which targets get the branch tree and which the function table, from real
//! binaries.

mod common;

use common::{c_fixture, scratch_dir};
use dumbfuzz::forkserver::ForkserverTarget;
use dumbfuzz::view::{View, TREE_MARKER};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

fn load(binary: &Path) -> View {
    let target = ForkserverTarget::start(vec![binary.display().to_string()], Duration::from_secs(5), None).unwrap();
    View::load(binary, target.guard_offsets()).unwrap()
}

/// The functions in a table view; panics on a tree.
fn functions(view: &View) -> Vec<&str> {
    match view {
        View::Table(table) => table.functions.iter().map(|function| function.name.as_str()).collect(),
        View::Tree(tree) => panic!("got the tree of {}", tree.source_name),
    }
}

#[test]
fn a_marked_source_gets_the_tree() {
    match load(&c_fixture("branches")) {
        View::Tree(tree) => {
            assert_eq!(tree.source_name, "branches.c");
            assert_eq!(tree.nodes.len(), 1);
        }
        View::Table(table) => panic!("got the table of {}", table.source_name),
    }
}

#[test]
fn the_toy_is_marked() {
    assert!(include_str!("../../targets/toy/toy.c").contains(TREE_MARKER));
}

#[test]
fn a_source_without_the_marker_gets_the_table() {
    assert_eq!(functions(&load(&c_fixture("never"))), ["main"]);
}

#[test]
fn a_missing_source_gets_the_table() {
    // branches.c has the marker, but nobody can read it once it is gone.
    let dir = scratch_dir("view-missing-source");
    let fixture = c_fixture("branches");
    fs::copy(fixture.with_extension("c"), dir.join("gone.c")).unwrap();
    let ok = Command::new("clang")
        .args(["-O0", "-g", "-fsanitize=address", "-fsanitize-coverage=trace-pc-guard,pc-table", "-o", "gone", "gone.c"])
        .arg(fixture.with_file_name("cov_runtime.o"))
        .current_dir(&dir)
        .status()
        .unwrap()
        .success();
    assert!(ok, "building gone.c failed");
    fs::remove_file(dir.join("gone.c")).unwrap();
    assert_eq!(functions(&load(&dir.join("gone"))), ["main"]);
}

#[test]
fn a_binary_with_no_debug_info_is_an_error() {
    // Offset 1 of a real binary is no instruction, so it has no source line.
    let err = View::load(&c_fixture("never"), &[1]).unwrap_err();
    assert!(err.to_string().contains("-g"), "{err}");
}
