// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! What makes two crashes the same crash, from real reports.

use dumbfuzz::fingerprint::{crash_key, fingerprint, Fingerprint};
use std::path::Path;

const OVERFLOW_RAW: &str = include_str!("fixtures/reports/overflow-raw.txt");
const UAF_RAW: &str = include_str!("fixtures/reports/use-after-free-raw.txt");
const OVERFLOW: &str = include_str!("fixtures/reports/overflow-1.txt");

fn toy_cov() -> &'static Path {
    Path::new("/somewhere/else/toy-cov")
}

/// The report as another run would print it: another process id and
/// other addresses, the same offsets.
fn another_run(report: &str) -> String {
    let lines: Vec<String> = report
        .lines()
        .map(|line| {
            if let Some((_, after)) = line.strip_prefix("==").and_then(|rest| rest.split_once("==")) {
                return format!("==9999=={after}");
            }
            let frame = line.trim_start();
            if frame.starts_with('#') {
                // "#1 0x630bdb94fc61  (…)": swap the address, the 2nd word.
                let mut words: Vec<&str> = frame.split(' ').collect();
                if words.get(1).is_some_and(|word| word.starts_with("0x")) {
                    words[1] = "0x7fffdeadbeef";
                }
                return format!("    {}", words.join(" "));
            }
            line.to_string()
        })
        .collect();
    lines.join("\n")
}

#[test]
fn same_bug_same_fingerprint_despite_addresses() {
    let other = another_run(OVERFLOW_RAW);
    assert_ne!(other, OVERFLOW_RAW);
    assert_eq!(fingerprint(&other, toy_cov()), fingerprint(OVERFLOW_RAW, toy_cov()));
}

#[test]
fn overflow_and_uaf_differ() {
    assert_ne!(fingerprint(OVERFLOW_RAW, toy_cov()), fingerprint(UAF_RAW, toy_cov()));
    assert_eq!(fingerprint(OVERFLOW_RAW, toy_cov()).bug_type, "heap-buffer-overflow");
}

#[test]
fn uaf_has_three_stacks() {
    // libc frames dropped; ASan's free/malloc frames and _start are in
    // toy-cov, so they count.
    let stacks = fingerprint(UAF_RAW, toy_cov()).stacks;
    assert_eq!(stacks.iter().map(Vec::len).collect::<Vec<_>>(), [3, 4, 4], "{stacks:x?}");
}

#[test]
fn freed_by_stack_counts() {
    let changed = UAF_RAW.replace("+0x116e52)", "+0x116e53)");
    assert_ne!(changed, UAF_RAW);
    assert_ne!(fingerprint(&changed, toy_cov()), fingerprint(UAF_RAW, toy_cov()));
}

#[test]
fn signal_crash_fingerprint() {
    let print = fingerprint("killed by signal 6\n", toy_cov());
    assert_eq!(print, Fingerprint { bug_type: "signal-6".into(), stacks: vec![] });
}

#[test]
fn crash_key_of_the_symbolized_overflow() {
    let key = crash_key(OVERFLOW);
    assert_eq!(key.bug_type, "heap-buffer-overflow");
    let (function, file, line) = &key.stacks[0][0];
    assert_eq!((function.as_str(), line), ("parse", &25));
    assert!(file.ends_with("/toy.c"), "{file}");
}

#[test]
fn crash_key_same_line_different_caller_differs() {
    let report = |caller: &str| {
        format!(
            "==1==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x1\n    \
             #0 0x1 in parse /x/toy.c:25:13\n    #1 0x2 in {caller} /x/toy.c:41:5\n"
        )
    };
    assert_ne!(crash_key(&report("main")), crash_key(&report("load_file")));
    assert_eq!(crash_key(&report("main")), crash_key(&report("main")));
}
