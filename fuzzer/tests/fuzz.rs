// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The fuzz loop against fake targets: in memory, no processes.

mod common;

use common::{file_names, scratch_dir};
use dumbfuzz::fuzz::{fuzz, Config};
use dumbfuzz::target::{Outcome, Target};
use std::io::{self, ErrorKind};
use std::path::Path;
use std::thread;
use std::time::Duration;

fn config(out: &Path, iterations: u64) -> Config {
    Config { seed: 1, iterations, duration: None, max_len: 16, out: out.to_path_buf(), samples: Vec::new(), dict: Vec::new() }
}

/// Crashes on call number `on` (1-based) and on no other.
struct CrashOnCall {
    on: u64,
    calls: u64,
}

impl Target for CrashOnCall {
    fn run(&mut self, _input: &[u8]) -> io::Result<Outcome> {
        self.calls += 1;
        Ok(if self.calls == self.on {
            Outcome::Crash { report: "fake crash".into() }
        } else {
            Outcome::Ok
        })
    }
}

/// Returns the same outcome every time.
struct Always(Outcome);

impl Target for Always {
    fn run(&mut self, _input: &[u8]) -> io::Result<Outcome> {
        Ok(self.0.clone())
    }
}

/// Cannot be run at all, like a program that does not exist.
struct Broken;

impl Target for Broken {
    fn run(&mut self, _input: &[u8]) -> io::Result<Outcome> {
        Err(io::Error::new(ErrorKind::NotFound, "no such program"))
    }
}

/// Remembers every input it is given.
#[derive(Default)]
struct Recorder(Vec<Vec<u8>>);

impl Target for Recorder {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        self.0.push(input.to_vec());
        Ok(Outcome::Ok)
    }
}

/// Takes 10 ms per run.
struct Slow;

impl Target for Slow {
    fn run(&mut self, _input: &[u8]) -> io::Result<Outcome> {
        thread::sleep(Duration::from_millis(10));
        Ok(Outcome::Ok)
    }
}

#[test]
fn crash_on_call_5_is_the_first_crash_and_is_saved() {
    let out = scratch_dir("fuzz-crash5");
    let stats = fuzz(&mut CrashOnCall { on: 5, calls: 0 }, &config(&out, 10)).unwrap();
    assert_eq!(stats.execs, 10);
    assert_eq!(stats.crashes, 1);
    assert_eq!(stats.unique_crash_inputs, 1);
    assert_eq!(stats.first_crash.expect("no first crash").execs, 5);
    assert_eq!(file_names(&out.join("crashes")).len(), 2); // input + report
}

#[test]
fn no_crash_means_no_first_crash() {
    let out = scratch_dir("fuzz-none");
    let stats = fuzz(&mut Always(Outcome::Ok), &config(&out, 50)).unwrap();
    assert_eq!(stats.execs, 50);
    assert_eq!(stats.crashes, 0);
    assert_eq!(stats.first_crash, None);
}

#[test]
fn timeouts_are_counted() {
    let out = scratch_dir("fuzz-timeouts");
    let stats = fuzz(&mut Always(Outcome::Timeout), &config(&out, 20)).unwrap();
    assert_eq!(stats.timeouts, 20);
    assert_eq!(stats.crashes, 0);
}

#[test]
fn out_of_memory_runs_are_counted() {
    let out = scratch_dir("fuzz-oom");
    let stats = fuzz(&mut Always(Outcome::OutOfMemory), &config(&out, 20)).unwrap();
    assert_eq!(stats.out_of_memory, 20);
    assert_eq!(stats.crashes, 0);
    assert_eq!(stats.timeouts, 0);
}

#[test]
fn repeated_crashing_input_is_counted_but_saved_once() {
    let out = scratch_dir("fuzz-dedup");
    let mut cfg = config(&out, 5);
    cfg.max_len = 0; // every input is empty, so every crash is the same input
    let crash = Outcome::Crash { report: "r".into() };
    let stats = fuzz(&mut Always(crash), &cfg).unwrap();
    assert_eq!(stats.crashes, 5);
    assert_eq!(stats.unique_crash_inputs, 1);
}

#[test]
fn crashes_are_counted_by_bug_type() {
    let out = scratch_dir("fuzz-bug-types");
    let report = "==1==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x0\n";
    let stats = fuzz(&mut Always(Outcome::Crash { report: report.into() }), &config(&out, 4)).unwrap();
    assert_eq!(stats.bug_types.len(), 1, "{:?}", stats.bug_types);
    assert_eq!(stats.bug_types["heap-buffer-overflow"], 4);
}

#[test]
fn no_crash_means_no_bug_types() {
    let out = scratch_dir("fuzz-no-bug-types");
    let stats = fuzz(&mut Always(Outcome::Ok), &config(&out, 10)).unwrap();
    assert!(stats.bug_types.is_empty(), "{:?}", stats.bug_types);
}


#[test]
fn target_error_stops_the_fuzzer() {
    let out = scratch_dir("fuzz-error");
    let err = fuzz(&mut Broken, &config(&out, 10)).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::NotFound);
}

#[test]
fn same_seed_gives_the_same_inputs() {
    let out = scratch_dir("fuzz-seed");
    let (mut a, mut b, mut c) = (Recorder::default(), Recorder::default(), Recorder::default());
    fuzz(&mut a, &config(&out, 100)).unwrap();
    fuzz(&mut b, &config(&out, 100)).unwrap();
    let mut other_seed = config(&out, 100);
    other_seed.seed = 2;
    fuzz(&mut c, &other_seed).unwrap();
    assert_eq!(a.0.len(), 100);
    assert_eq!(a.0, b.0);
    assert_ne!(a.0, c.0);
}

#[test]
fn duration_stops_long_before_iterations() {
    let out = scratch_dir("fuzz-duration");
    let mut cfg = config(&out, 1_000_000);
    cfg.duration = Some(Duration::from_millis(100));
    let stats = fuzz(&mut Slow, &cfg).unwrap();
    assert!(stats.execs >= 1, "never ran");
    assert!(stats.execs < 50, "ran {} times in ~100 ms of 10 ms runs", stats.execs);
    assert!(stats.elapsed < Duration::from_secs(1), "took {:?}", stats.elapsed);
}

#[test]
fn rerun_into_the_same_out_counts_the_same_unique_inputs() {
    // ISSUE-0007: the second run finds its crash files already saved by the
    // first, but "unique" counts distinct crashing inputs in this run.
    let out = scratch_dir("fuzz-rerun");
    let crash = Outcome::Crash { report: "r".into() };
    let first = fuzz(&mut Always(crash.clone()), &config(&out, 20)).unwrap();
    let second = fuzz(&mut Always(crash), &config(&out, 20)).unwrap();
    assert!(first.unique_crash_inputs > 1, "{first:?}");
    assert_eq!(second.unique_crash_inputs, first.unique_crash_inputs);
}

