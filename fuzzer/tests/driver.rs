// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The shared main, targets/runtime/driver.c: every byte of stdin reaches the
//! target, in a buffer of exactly that size.

mod common;

use common::c_fixture;
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn run(fixture: &str, input: &[u8]) -> Output {
    let mut child = Command::new(c_fixture(fixture))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // Ignored: a target that exits without reading breaks the pipe, and the
    // checks on its output say more than that error would.
    let _ = child.stdin.take().unwrap().write_all(input);
    child.wait_with_output().unwrap()
}

/// What exact_read prints for this input.
fn size_and_sum(input: &[u8]) -> String {
    format!("{} {}\n", input.len(), input.iter().map(|&byte| byte as u64).sum::<u64>())
}

#[test]
fn reading_one_past_the_end_crashes() {
    // Size 0 is the hard one: ASan lets malloc(0) be read by one byte.
    for size in [0, 1, 100] {
        let output = run("one_past_end", &vec![b'x'; size]);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "size {size} did not crash");
        assert!(stderr.contains("heap-buffer-overflow"), "size {size}: {stderr}");
    }
}

#[test]
fn reading_exactly_the_input_is_fine() {
    for size in [0, 1, 100] {
        let input = vec![b'x'; size];
        let output = run("exact_read", &input);
        assert!(output.status.success(), "size {size}: {}", String::from_utf8_lossy(&output.stderr));
        assert_eq!(String::from_utf8_lossy(&output.stdout), size_and_sum(&input));
    }
}

#[test]
fn a_large_input_arrives_whole() {
    let input: Vec<u8> = (0..3_000_000).map(|i| (i % 251) as u8).collect();
    let output = run("exact_read", &input);
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stdout), size_and_sum(&input));
}
