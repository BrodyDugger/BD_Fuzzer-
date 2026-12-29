// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Crash minimization, with plain functions and fake targets: no processes.

mod common;

use common::{file_names, scratch_dir};
use dumbfuzz::crash_store::{crash_name, save_crash};
use dumbfuzz::fingerprint::CrashKey;
use dumbfuzz::guided::CrashRecord;
use dumbfuzz::minimize::{describe, minimize_crash, minimize_run, shrink, How, Minimization, Stored};
use dumbfuzz::target::{CoverageTarget, Outcome, Target};
use std::cell::Cell;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::Path;



fn never_stop() -> bool {
    false
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|window| window == needle)
}

/// 18 bytes of filler, FUZZ, 18 more: 40 bytes.
fn padded_fuzz() -> Vec<u8> {
    [vec![b'a'; 18], b"FUZZ".to_vec(), vec![b'b'; 18]].concat()
}

#[test]
fn shrinks_to_fuzz() {
    let shrunk = shrink(&padded_fuzz(), &mut |c| Ok(contains(c, b"FUZZ")), &never_stop).unwrap();
    assert_eq!(shrunk.input, b"FUZZ");
    assert!(!shrunk.stopped);
}

#[test]
fn keeps_what_the_crash_needs() {
    // Like the toy's overflow: a B, then more than 8 bytes in all.
    let input = [b"B".to_vec(), vec![b'x'; 20]].concat();
    let shrunk = shrink(&input, &mut |c| Ok(c.first() == Some(&b'B') && c.len() > 8), &never_stop).unwrap();
    assert_eq!(shrunk.input.len(), 9);
    assert_eq!(shrunk.input[0], b'B');
}

#[test]
fn result_is_one_minimal() {
    let same = |c: &[u8]| contains(c, b"FUZZ");
    let shrunk = shrink(&padded_fuzz(), &mut |c| Ok(same(c)), &never_stop).unwrap();
    for at in 0..shrunk.input.len() {
        let mut fewer = shrunk.input.clone();
        fewer.remove(at);
        assert!(!same(&fewer), "byte {at} could still go: {:?}", shrunk.input);
    }
}

#[test]
fn result_is_always_an_accepted_input() {
    // An odd rule, so many candidates are rejected; the result must be the
    // original or one `same` said yes to, never a rejected one.
    let input = b"aFbFcUdZeZfFgUhZiZj".to_vec();
    let mut accepted: HashSet<Vec<u8>> = HashSet::from([input.clone()]);
    let mut same = |c: &[u8]| {
        let yes = c.len() % 2 == 1 && contains(c, b"F") && contains(c, b"Z");
        if yes {
            accepted.insert(c.to_vec());
        }
        Ok(yes)
    };
    let shrunk = shrink(&input, &mut same, &never_stop).unwrap();
    assert!(accepted.contains(&shrunk.input), "{:?}", shrunk.input);
}

#[test]
fn already_minimal_is_unchanged() {
    let shrunk = shrink(b"FUZZ", &mut |c| Ok(contains(c, b"FUZZ")), &never_stop).unwrap();
    assert_eq!(shrunk.input, b"FUZZ");
    assert!(!shrunk.stopped);
}

#[test]
fn same_input_same_result() {
    let run = || shrink(&padded_fuzz(), &mut |c| Ok(contains(c, b"FUZZ")), &never_stop).unwrap();
    assert_eq!(run(), run());
}

#[test]
fn stops_early_keeping_the_last_good_input() {
    let calls = Cell::new(0);
    let mut same = |c: &[u8]| {
        calls.set(calls.get() + 1);
        Ok(contains(c, b"FUZZ"))
    };
    let shrunk = shrink(&padded_fuzz(), &mut same, &|| calls.get() >= 3).unwrap();
    assert!(shrunk.stopped);
    assert_eq!(shrunk.tries, 3);
    assert!(contains(&shrunk.input, b"FUZZ"), "{:?}", shrunk.input);
    assert!(shrunk.input.len() < padded_fuzz().len(), "nothing shrunk in 3 tries");
}

#[test]
fn an_error_is_returned() {
    let calls = Cell::new(0);
    let mut same = |_: &[u8]| {
        calls.set(calls.get() + 1);
        if calls.get() == 2 { Err(io::Error::other("target died")) } else { Ok(false) }
    };
    let err = shrink(&padded_fuzz(), &mut same, &never_stop).unwrap_err();
    assert_eq!(err.to_string(), "target died");
}

/// An unsymbolized ASan report, as `toy-cov` prints it, with these stacks
/// (each a list of offsets in `toy-cov`).
fn raw_report(bug_type: &str, stacks: &[&[u64]]) -> String {
    let mut report = format!("==1==ERROR: AddressSanitizer: {bug_type} on address 0x1 at pc 0x2\n");
    for stack in stacks {
        for (number, offset) in stack.iter().enumerate() {
            report.push_str(&format!("    #{number} 0x5555  (/x/toy-cov+0x{offset:x}) (BuildId: ab)\n"));
        }
    }
    report
}

const TOY_COV: &str = "/anywhere/toy-cov";
const UAF: &[&[u64]] = &[&[0x116e92, 0x116b6e], &[0xd26ba, 0x116e52]];
const OTHER_STACK: &[&[u64]] = &[&[0x116e92, 0x116000], &[0xd26ba, 0x116e52]];

/// A target in memory: `outcome(input, call number)` decides each run.
struct Fake<F: FnMut(&[u8], usize) -> Outcome> {
    outcome: F,
    calls: usize,
}

impl<F: FnMut(&[u8], usize) -> Outcome> Target for Fake<F> {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        self.calls += 1;
        Ok((self.outcome)(input, self.calls))
    }
}

/// No coverage: every crash with the same stack then counts as the same.
impl<F: FnMut(&[u8], usize) -> Outcome> CoverageTarget for Fake<F> {
    fn coverage(&self) -> &[u8] {
        &[]
    }
    fn edges(&self) -> usize {
        0
    }
}

fn crash(bug_type: &str, stacks: &[&[u64]]) -> Outcome {
    Outcome::Crash { report: raw_report(bug_type, stacks) }
}

/// The original report the fuzzer saved (symbolized; only its bug type is read).
const ORIGINAL_UAF: &str = "==7==ERROR: AddressSanitizer: heap-use-after-free on address 0x9\n";

fn minimize(target: &mut dyn CoverageTarget, input: &[u8]) -> Minimization {
    minimize_crash(target, input, ORIGINAL_UAF, Path::new(TOY_COV), &[], &never_stop).unwrap()
}

#[test]
fn minimizes_a_reproducible_crash() {
    let mut target = Fake {
        outcome: |input: &[u8], _| if contains(input, b"FUZZ") { crash("heap-use-after-free", UAF) } else { Outcome::Ok },
        calls: 0,
    };
    match minimize(&mut target, &padded_fuzz()) {
        Minimization::Minimized(shrunk) => assert_eq!(shrunk.input, b"FUZZ"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn not_reproducible_when_it_no_longer_crashes() {
    let mut target = Fake { outcome: |_: &[u8], _| Outcome::Ok, calls: 0 };
    assert_eq!(minimize(&mut target, &padded_fuzz()), Minimization::NotReproducible);
}

#[test]
fn not_reproducible_when_two_runs_differ() {
    let mut target = Fake {
        outcome: |_: &[u8], call| crash("heap-use-after-free", if call % 2 == 1 { UAF } else { OTHER_STACK }),
        calls: 0,
    };
    assert_eq!(minimize(&mut target, &padded_fuzz()), Minimization::NotReproducible);
}

#[test]
fn not_reproducible_when_the_bug_type_differs() {
    let mut target = Fake { outcome: |_: &[u8], _| crash("heap-buffer-overflow", UAF), calls: 0 };
    assert_eq!(minimize(&mut target, &padded_fuzz()), Minimization::NotReproducible);
}

#[test]
fn a_different_stack_is_rejected_while_shrinking() {
    // Shorter than 10 bytes, FUZZ still crashes, but through another path.
    let mut target = Fake {
        outcome: |input: &[u8], _| match (contains(input, b"FUZZ"), input.len() >= 10) {
            (true, true) => crash("heap-use-after-free", UAF),
            (true, false) => crash("heap-use-after-free", OTHER_STACK),
            _ => Outcome::Ok,
        },
        calls: 0,
    };
    match minimize(&mut target, &padded_fuzz()) {
        Minimization::Minimized(shrunk) => {
            assert_eq!(shrunk.input.len(), 10, "{:?}", shrunk.input);
            assert!(contains(&shrunk.input, b"FUZZ"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_timeout_is_rejected() {
    let mut target = Fake {
        outcome: |input: &[u8], _| match (contains(input, b"FUZZ"), input.len() >= 10) {
            (true, true) => crash("heap-use-after-free", UAF),
            (true, false) => Outcome::Timeout,
            _ => Outcome::Ok,
        },
        calls: 0,
    };
    match minimize(&mut target, &padded_fuzz()) {
        Minimization::Minimized(shrunk) => assert_eq!(shrunk.input.len(), 10, "{:?}", shrunk.input),
        other => panic!("{other:?}"),
    }
}

/// A symbolized report, as the fuzzer saves it: crash at `toy.c:<line>`,
/// called from `caller`.
fn original_report(bug_type: &str, line: u32, caller: &str) -> String {
    format!("==7==ERROR: AddressSanitizer: {bug_type} on address 0x9\n    #0 0x1 in parse /x/toy.c:{line}:5\n    #1 0x2 in {caller} /x/toy.c:41:5\n")
}

/// A target in memory where each run may fail outright.
struct FnTarget<F: FnMut(&[u8]) -> io::Result<Outcome>>(F);

impl<F: FnMut(&[u8]) -> io::Result<Outcome>> Target for FnTarget<F> {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        (self.0)(input)
    }
}

impl<F: FnMut(&[u8]) -> io::Result<Outcome>> CoverageTarget for FnTarget<F> {
    fn coverage(&self) -> &[u8] {
        &[]
    }
    fn edges(&self) -> usize {
        0
    }
}

/// The toy in memory, unsymbolized: FUZZ is the use-after-free, B plus 8 is
/// the overflow, and QQQQ a use-after-free at the same line through
/// another caller.
fn toy(input: &[u8]) -> io::Result<Outcome> {
    Ok(if contains(input, b"FUZZ") {
        crash("heap-use-after-free", UAF)
    } else if contains(input, b"QQQQ") {
        crash("heap-use-after-free", OTHER_STACK)
    } else if input.first() == Some(&b'B') && input.len() > 8 {
        crash("heap-buffer-overflow", &[&[0xd0651, 0x116c61]])
    } else {
        Outcome::Ok
    })
}

/// A crash found this run: its file saved as the fuzzer would, and the record.
fn found(dir: &Path, input: &[u8], report: &str) -> CrashRecord {
    let wrote_file = save_crash(dir, input, report).unwrap();
    CrashRecord { input: input.to_vec(), report: report.to_string(), edges: Vec::new(), wrote_file }
}

fn uaf_report() -> String {
    original_report("heap-use-after-free", 34, "main")
}

fn overflow_report() -> String {
    original_report("heap-buffer-overflow", 25, "main")
}

fn run(dir: &Path, crashes: &[CrashRecord], target: &mut dyn CoverageTarget) -> io::Result<Vec<Stored>> {
    minimize_run(dir, crashes, target, Path::new(TOY_COV), &never_stop, &mut |_| {})
}

/// The stored inputs (not reports) in `dir`.
fn stored_inputs(dir: &Path) -> Vec<Vec<u8>> {
    let mut inputs: Vec<Vec<u8>> = file_names(dir)
        .iter()
        .filter(|name| !name.ends_with(".txt"))
        .map(|name| fs::read(dir.join(name)).unwrap())
        .collect();
    inputs.sort();
    inputs
}

#[test]
fn one_file_pair_per_distinct_crash() {
    let dir = scratch_dir("min-one-per-crash");
    let crashes = [
        found(&dir, b"xxFUZZyyyy", &uaf_report()),
        found(&dir, b"FUZZ\xb6", &uaf_report()),
        found(&dir, b"Bqwertyuiopas", &overflow_report()),
    ];
    let stored = run(&dir, &crashes, &mut FnTarget(toy)).unwrap();
    assert_eq!(stored.len(), 2);
    assert!(stored.iter().all(|s| s.how == How::Minimized), "{stored:?}");
    assert_eq!(file_names(&dir).len(), 4, "{:?}", file_names(&dir));
    let inputs = stored_inputs(&dir);
    assert_eq!(inputs.len(), 2, "{inputs:?}");
    assert!(inputs[0].len() == 9 && inputs[0][0] == b'B', "{:?}", inputs[0]);
    assert_eq!(inputs[1], b"FUZZ");
}

#[test]
fn stored_report_is_the_original() {
    let dir = scratch_dir("min-original-report");
    let crashes = [found(&dir, b"xxFUZZyy", &uaf_report())];
    run(&dir, &crashes, &mut FnTarget(toy)).unwrap();
    let report = fs::read_to_string(dir.join(format!("{}.txt", crash_name(b"FUZZ")))).unwrap();
    assert_eq!(report, uaf_report());
}

#[test]
fn files_from_an_earlier_run_are_untouched() {
    let dir = scratch_dir("min-earlier-run");
    // An earlier run already saved this input; this run hit it again.
    save_crash(&dir, b"FUZZ!!", &uaf_report()).unwrap();
    let crashes = [found(&dir, b"FUZZ!!", &uaf_report()), found(&dir, b"xxFUZZyy", &uaf_report())];
    assert!(!crashes[0].wrote_file);
    run(&dir, &crashes, &mut FnTarget(toy)).unwrap();
    assert!(dir.join(crash_name(b"FUZZ!!")).exists(), "the earlier run's file was deleted");
    assert!(!dir.join(crash_name(b"xxFUZZyy")).exists(), "this run's original was kept");
    assert!(dir.join(crash_name(b"FUZZ")).exists());
}

#[test]
fn same_line_different_stack_keeps_two_files() {
    let dir = scratch_dir("min-two-paths");
    let crashes = [
        found(&dir, b"xxFUZZyy", &original_report("heap-use-after-free", 34, "main")),
        found(&dir, b"xxQQQQyy", &original_report("heap-use-after-free", 34, "load_file")),
    ];
    let stored = run(&dir, &crashes, &mut FnTarget(toy)).unwrap();
    assert_eq!(stored.len(), 2);
    assert_eq!(stored_inputs(&dir), [b"FUZZ".to_vec(), b"QQQQ".to_vec()]);
}

#[test]
fn not_reproducible_keeps_the_shortest() {
    let dir = scratch_dir("min-not-reproducible");
    let crashes = [found(&dir, b"xxFUZZyyyy", &uaf_report()), found(&dir, b"xFUZZy", &uaf_report())];
    let stored = run(&dir, &crashes, &mut FnTarget(|_: &[u8]| Ok(Outcome::Ok))).unwrap();
    assert_eq!(stored[0].how, How::NotReproducible);
    assert_eq!(stored_inputs(&dir), [b"xFUZZy".to_vec()]);
}

#[test]
fn an_error_midway_loses_no_crash() {
    let dir = scratch_dir("min-error-midway");
    let crashes = [
        found(&dir, b"xxFUZZyy", &original_report("heap-use-after-free", 34, "main")),
        found(&dir, b"xxQQQQyy", &original_report("heap-use-after-free", 34, "load_file")),
    ];
    let mut failing = FnTarget(|input: &[u8]| {
        if contains(input, b"QQQQ") { Err(io::Error::other("target died")) } else { toy(input) }
    });
    assert!(run(&dir, &crashes, &mut failing).is_err());
    let inputs = stored_inputs(&dir);
    assert!(inputs.iter().any(|input| contains(input, b"FUZZ")), "{inputs:?}");
    assert!(inputs.iter().any(|input| contains(input, b"QQQQ")), "{inputs:?}");
}

#[test]
fn stop_keeps_the_rest_as_found() {
    let dir = scratch_dir("min-stopped");
    let crashes = [found(&dir, b"xxFUZZyy", &uaf_report()), found(&dir, b"Bqwertyuiopas", &overflow_report())];
    let mut runs = 0;
    let mut counting = FnTarget(|input: &[u8]| {
        runs += 1;
        toy(input)
    });
    let stored = minimize_run(&dir, &crashes, &mut counting, Path::new(TOY_COV), &|| true, &mut |_| {}).unwrap();
    assert!(stored.iter().all(|s| s.how == How::NotMinimized), "{stored:?}");
    assert_eq!(stored_inputs(&dir), [b"Bqwertyuiopas".to_vec(), b"xxFUZZyy".to_vec()]);
    drop(counting);
    assert_eq!(runs, 0, "it ran the target after being stopped");
}

#[test]
fn on_done_is_called_per_crash() {
    let dir = scratch_dir("min-on-done");
    let crashes = [found(&dir, b"xxFUZZyy", &uaf_report()), found(&dir, b"Bqwertyuiopas", &overflow_report())];
    let mut seen = Vec::new();
    minimize_run(&dir, &crashes, &mut FnTarget(toy), Path::new(TOY_COV), &never_stop, &mut |s| {
        seen.push((s.original_len, s.input.len()))
    })
    .unwrap();
    assert_eq!(seen, [(8, 4), (13, 9)]);
}

#[test]
fn describe_says_what_happened_to_a_crash() {
    let line = |input: &[u8], tries, how| {
        let key = CrashKey { bug_type: "heap-use-after-free".into(), stacks: vec![] };
        describe(&Stored { key, input: input.to_vec(), original_len: 5, tries, how })
    };
    assert_eq!(line(b"FUZZ", 7, How::Minimized), "heap-use-after-free  5 -> 4 bytes (7 tries)");
    assert_eq!(line(b"FUZZ", 2, How::StoppedEarly), "heap-use-after-free  5 -> 4 bytes (2 tries, stopped)");
    assert_eq!(line(b"FUZZ!", 0, How::NotReproducible), "heap-use-after-free  kept as found (not reproducible)");
    assert_eq!(line(b"FUZZ!", 0, How::NotMinimized), "heap-use-after-free  kept as found (stopped)");
}

/// Two bugs with one stack, like the two in cJSON_Minify (ISSUE-0011): a
/// comment that is never closed, else a string that is never closed. Both
/// reach edge 1; the comment 2, the string 3, and any `x` before it 4.
struct TwoBugs {
    map: [u8; 5],
}

impl Target for TwoBugs {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        let (comment, string) = (contains(input, b"/*"), contains(input, b"\""));
        self.map = [0, 1, comment as u8, (string && !comment) as u8, contains(input, b"x") as u8];
        Ok(if comment || string { crash("heap-buffer-overflow", UAF) } else { Outcome::Ok })
    }
}

impl CoverageTarget for TwoBugs {
    fn coverage(&self) -> &[u8] {
        &self.map
    }
    fn edges(&self) -> usize {
        4
    }
}

/// These inputs, as crashes found this run, with the edges they reached.
fn found_two_bugs(dir: &Path, inputs: &[&[u8]]) -> Vec<CrashRecord> {
    let mut target = TwoBugs { map: [0; 5] };
    inputs
        .iter()
        .map(|input| {
            target.run(input).unwrap();
            CrashRecord { edges: target.edges_hit(), ..found(dir, input, &overflow_report()) }
        })
        .collect()
}

#[test]
fn same_stack_other_edges_keeps_two_files() {
    let dir = scratch_dir("min-same-stack");
    // Deleting the /* of the last one leaves a string: the same stack, but
    // not the same bug.
    let crashes = found_two_bugs(&dir, &[b"ab\"", b"xab\"cd", b"\"xyz", b"abc/*\"d", b"xx/*abcd"]);
    let stored = run(&dir, &crashes, &mut TwoBugs { map: [0; 5] }).unwrap();
    assert!(stored.iter().all(|s| s.how == How::Minimized), "{stored:?}");
    assert_eq!(stored_inputs(&dir), [b"\"".to_vec(), b"/*".to_vec()]);
    assert_eq!(file_names(&dir).len(), 4, "{:?}", file_names(&dir));
}

#[test]
fn stopped_between_two_bugs_loses_neither() {
    let dir = scratch_dir("min-stopped-between");
    let crashes = found_two_bugs(&dir, &[b"a\"", b"ab/*c", b"abc/*de"]);
    let stop = Cell::new(false);
    let stored = minimize_run(
        &dir, &crashes, &mut TwoBugs { map: [0; 5] }, Path::new(TOY_COV), &|| stop.get(), &mut |_| stop.set(true),
    )
    .unwrap();
    assert_eq!(stored.iter().map(|s| s.how).collect::<Vec<_>>(), [How::Minimized, How::NotMinimized]);
    // What it did not get to is all still there, as found.
    assert_eq!(stored_inputs(&dir), [b"\"".to_vec(), b"ab/*c".to_vec(), b"abc/*de".to_vec()]);
}
