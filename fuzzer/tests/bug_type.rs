// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Reading the bug type out of a crash report.

use dumbfuzz::bug_type::bug_type;

// The first lines of real reports from targets/toy/toy.
const HEAP_OVERFLOW: &str = "\
=================================================================
==62795==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x76d91d8e0018 at pc 0x5eb8a256a602 bp 0x7ffed5ab6960 sp 0x7ffed5ab6120
WRITE of size 61 at 0x76d91d8e0018 thread T0
";
const USE_AFTER_FREE: &str = "\
=================================================================
==2687==ERROR: AddressSanitizer: heap-use-after-free on address 0x738dd25e0010 at pc 0x61dd7540ec05 bp 0x7fffba776880 sp 0x7fffba776878
WRITE of size 1 at 0x738dd25e0010 thread T0
";

#[test]
fn toy_heap_overflow() {
    assert_eq!(bug_type(HEAP_OVERFLOW), "heap-buffer-overflow");
}

#[test]
fn toy_use_after_free() {
    assert_eq!(bug_type(USE_AFTER_FREE), "heap-use-after-free");
}

#[test]
fn asan_report_with_no_detail_after_the_type() {
    // fake_asan.sh's line: the type is followed by "(fake)", not "on address".
    let report = "==1==ERROR: AddressSanitizer: heap-buffer-overflow (fake)\n";
    assert_eq!(bug_type(report), "heap-buffer-overflow");
}

#[test]
fn asan_report_after_a_signal_line_still_counts_as_asan() {
    // ProcessTarget puts "killed by signal" first when ASan also aborted.
    let report = format!("killed by signal 6\n{HEAP_OVERFLOW}");
    assert_eq!(bug_type(&report), "heap-buffer-overflow");
}

#[test]
fn signal_without_asan() {
    assert_eq!(bug_type("killed by signal 11\n"), "signal-11");
}

#[test]
fn anything_else_is_unknown() {
    assert_eq!(bug_type(""), "unknown");
    assert_eq!(bug_type("fake crash"), "unknown");
    assert_eq!(bug_type("ERROR: AddressSanitizer: "), "unknown");
}
