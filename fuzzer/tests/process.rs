// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

mod common;

use common::c_fixture;
use dumbfuzz::process::ProcessTarget;
use dumbfuzz::target::{Outcome, Target};
use std::io::ErrorKind;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn fixture(name: &str, timeout: Duration) -> ProcessTarget {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    ProcessTarget::new(vec![path.to_string_lossy().into_owned()], timeout, None)
}

const T: Duration = Duration::from_secs(5);

#[test]
fn killed_by_signal_is_a_crash() {
    match fixture("segv.sh", T).run(b"x").unwrap() {
        Outcome::Crash { report } => assert!(report.contains("signal 11"), "{report}"),
        other => panic!("expected Crash, got {other:?}"),
    }
}

#[test]
fn asan_report_is_a_crash_even_with_a_plain_exit_code() {
    match fixture("fake_asan.sh", T).run(b"x").unwrap() {
        Outcome::Crash { report } => assert!(report.contains("AddressSanitizer"), "{report}"),
        other => panic!("expected Crash, got {other:?}"),
    }
}

#[test]
fn nonzero_exit_without_report_is_ok_even_if_input_is_not_read() {
    let big = vec![b'A'; 1_000_000]; // far more than a pipe holds
    assert_eq!(fixture("noread_exit3.sh", T).run(&big).unwrap(), Outcome::Ok);
}

#[test]
fn lots_of_stderr_does_not_deadlock() {
    assert_eq!(fixture("noisy.sh", T).run(b"").unwrap(), Outcome::Ok);
}

#[test]
fn hang_is_killed_at_the_timeout() {
    let start = Instant::now();
    let big = vec![b'A'; 1_000_000]; // the stdin writer must not block us either
    let outcome = fixture("hang.sh", Duration::from_millis(200)).run(&big).unwrap();
    assert_eq!(outcome, Outcome::Timeout);
    assert!(start.elapsed() < Duration::from_secs(2), "took {:?}", start.elapsed());
}

#[test]
fn missing_target_is_an_error() {
    let err = fixture("does-not-exist", T).run(b"").unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
}

fn fixture_with_args(name: &str, args: &[&str]) -> ProcessTarget {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    let mut command = vec![path.to_string_lossy().into_owned()];
    command.extend(args.iter().map(|a| a.to_string()));
    ProcessTarget::new(command, T, None)
}

const MB: u64 = 1024 * 1024;

/// The value show_path.sh printed for $1, read back from the crash report.
fn shown_path(outcome: Outcome) -> PathBuf {
    match outcome {
        Outcome::Crash { report } => {
            let line = report.lines().find(|l| l.starts_with("path=")).expect("no path= line");
            PathBuf::from(&line["path=".len()..])
        }
        other => panic!("expected Crash, got {other:?}"),
    }
}

#[test]
fn at_at_passes_the_input_as_a_file() {
    let mut target = fixture_with_args("boom.sh", &["@@"]);
    assert!(matches!(target.run(b"boom").unwrap(), Outcome::Crash { .. }));
    assert_eq!(target.run(b"fine").unwrap(), Outcome::Ok);
}

#[test]
fn without_at_at_the_input_is_not_a_file() {
    assert_eq!(fixture_with_args("boom.sh", &[]).run(b"boom").unwrap(), Outcome::Ok);
}

#[test]
fn at_at_is_replaced_by_a_real_file_that_is_removed_on_drop() {
    let mut target = fixture_with_args("show_path.sh", &["@@"]);
    let path = shown_path(target.run(b"x").unwrap());
    assert_ne!(path, PathBuf::from("@@"), "@@ was passed through unreplaced");
    assert!(path.exists(), "{} does not exist while the target is alive", path.display());
    drop(target);
    assert!(!path.exists(), "{} was left behind", path.display());
}

#[test]
fn two_targets_get_different_input_files() {
    let a = shown_path(fixture_with_args("show_path.sh", &["@@"]).run(b"x").unwrap());
    let b = shown_path(fixture_with_args("show_path.sh", &["@@"]).run(b"x").unwrap());
    assert_ne!(a, b);
}

/// A C fixture, run as a plain process with a per-run memory cap.
fn capped_c(name: &str, rss_limit: Option<u64>) -> ProcessTarget {
    ProcessTarget::new(vec![c_fixture(name).to_string_lossy().into_owned()], T, rss_limit)
}

#[test]
fn a_memory_hog_is_out_of_memory_not_a_timeout() {
    let start = Instant::now();
    let outcome = capped_c("hog", Some(64 * MB)).run(b"").unwrap();
    assert_eq!(outcome, Outcome::OutOfMemory);
    // The cap fires on memory, not the clock: it is caught long before the 5 s
    // timeout the fixture would otherwise run under.
    assert!(start.elapsed() < Duration::from_secs(2), "took {:?}", start.elapsed());
}

#[test]
fn the_limit_does_not_kill_a_small_program() {
    // branches reads one byte and prints a line: nowhere near 64 MB.
    assert_eq!(capped_c("branches", Some(64 * MB)).run(b"A").unwrap(), Outcome::Ok);
}
