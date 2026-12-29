// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

mod common;

use common::{file_names, scratch_dir};
use dumbfuzz::bug_type::bug_type;
use dumbfuzz::process::ProcessTarget;
use dumbfuzz::target::{Outcome, Target};
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::Once;
use std::time::Duration;


/// The path of targets/toy/toy, built (once per test run) with make.
/// The path of targets/toy/toy (or toy-cov), built (once per test run) with make.
fn toy_path() -> String {
    toy_build("toy")
}

fn toy_build(name: &str) -> String {
    static BUILD: Once = Once::new();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../targets/toy");
    BUILD.call_once(|| {
        let ok = Command::new("make").arg("-s").arg("-C").arg(&dir).arg("all")
            .status().expect("could not run make").success();
        assert!(ok, "building the toy target failed");
    });
    dir.join(name).to_string_lossy().into_owned()
}


/// A ProcessTarget for the toy.
fn toy() -> ProcessTarget {
    ProcessTarget::new(vec![toy_path()], Duration::from_secs(5), None)
}

#[test]
fn toy_benign_input_is_ok() {
    assert_eq!(toy().run(b"hello").unwrap(), Outcome::Ok);
    assert_eq!(toy().run(b"BBBBBBBB").unwrap(), Outcome::Ok);
}

#[test]
fn toy_easy_bug_is_a_heap_overflow_crash() {
    match toy().run(b"BBBBBBBBB").unwrap() {
        Outcome::Crash { report } => assert_eq!(bug_type(&report), "heap-buffer-overflow", "{report}"),
        other => panic!("expected Crash, got {other:?}"),
    }
}

#[test]
fn toy_hard_bug_is_a_use_after_free_crash() {
    match toy().run(b"FUZZ").unwrap() {
        Outcome::Crash { report } => assert_eq!(bug_type(&report), "heap-use-after-free", "{report}"),
        other => panic!("expected Crash, got {other:?}"),
    }
}

/// End to end: the real binary against the real toy. Seed 1 first generates
/// an easy-bug input on run 626, so 700 runs are enough; at ~25 runs/sec
/// (ISSUE-0003) this takes about 30 seconds. It relies on the 3 s default
/// timeout: at the old 1 s default, ASan's ~400 ms crash report ran over
/// with other tests running beside it, and the crash was counted as a timeout.
#[test]
fn fuzzing_the_toy_with_seed_1_finds_the_easy_bug() {
    let out = scratch_dir("toy-end-to-end");
    let output = Command::new(env!("CARGO_BIN_EXE_dumbfuzz"))
        .args(["--seed", "1", "--iterations", "700"])
        .args(["--out", out.to_str().unwrap(), "--"])
        .arg(toy_path())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");

    let summary: Value =
        serde_json::from_str(&fs::read_to_string(out.join("summary.json")).unwrap()).unwrap();
    // Same seed, same inputs: the first crash is always run 626.
    assert_eq!(summary["first_crash"]["execs"], 626, "{summary}");
    // Every crash is the easy bug; the hard one is never found.
    assert_eq!(summary["bug_types"], json!({"heap-buffer-overflow": summary["crashes"]}), "{summary}");

    let crashes = out.join("crashes");
    let inputs: Vec<String> =
        file_names(&crashes).into_iter().filter(|name| !name.ends_with(".txt")).collect();
    assert!(!inputs.is_empty(), "no crash inputs saved");
    for name in &inputs {
        let input = fs::read(crashes.join(name)).unwrap();
        assert_eq!(input.first(), Some(&b'B'), "{name} does not start with B");
        let report = fs::read_to_string(crashes.join(format!("{name}.txt"))).unwrap();
        assert!(report.contains("heap-buffer-overflow"), "{name}: {report}");
    }
}


/// End to end, guided: the real binary with --guided on toy-cov finds both
/// bugs and stops by itself once every edge is covered. Seed 1 measured at
/// 9,282 runs, ~58 s (ISSUE-0006); --duration 120 is only a safety net, so a
/// broken stop rule fails the test instead of hanging it.
#[test]
fn guided_finds_fuzz_and_stops_by_itself() {
    let out = scratch_dir("toy-guided");
    let output = Command::new(env!("CARGO_BIN_EXE_dumbfuzz"))
        .args(["--guided", "--seed", "1", "--duration", "120"])
        .args(["--out", out.to_str().unwrap(), "--"])
        .arg(toy_build("toy-cov"))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");

    let summary: Value =
        serde_json::from_str(&fs::read_to_string(out.join("summary.json")).unwrap()).unwrap();
    assert_eq!(summary["edges_covered"], summary["edges_total"], "stopped early: {summary}");
    assert!(summary["elapsed_secs"].as_f64().unwrap() < 120.0, "hit the safety net: {summary}");
    assert!(summary["bug_types"]["heap-use-after-free"].as_u64() >= Some(1), "{summary}");
    assert!(summary["bug_types"]["heap-buffer-overflow"].as_u64() >= Some(1), "{summary}");
    eprintln!("guided: {} runs, {:.1} s", summary["execs"], summary["elapsed_secs"].as_f64().unwrap());

    // The report: the whole funnel reached, both bugs in the table.
    let html = fs::read_to_string(out.join("report.html")).expect("no report.html");
    assert!(html.contains("Paths through toy.c"));
    assert!(!html.contains("class=\"unreached\""), "a branch was never reached");
    assert!(html.contains("2 distinct bugs"));
    assert!(html.contains("<code>toy.c:25</code>") && html.contains("<code>toy.c:34</code>"));

    // Minimized: one input per distinct crash, each with its original
    // report, which is symbolized (the minimizer's own reports are not).
    let crashes = out.join("crashes");
    let mut inputs: Vec<(Vec<u8>, String)> = file_names(&crashes)
        .iter()
        .filter(|name| !name.ends_with(".txt"))
        .map(|name| {
            let report = fs::read_to_string(crashes.join(format!("{name}.txt"))).expect("an input without its report");
            (fs::read(crashes.join(name)).unwrap(), report)
        })
        .collect();
    inputs.sort(); // the B... input first
    assert_eq!(inputs.len(), 2, "{inputs:?}");
    assert_eq!(file_names(&crashes).len(), 4, "a report without its input");
    let (overflow, overflow_report) = &inputs[0];
    assert_eq!((overflow.len(), overflow[0]), (9, b'B'), "{overflow:?}");
    assert!(overflow_report.contains("heap-buffer-overflow") && overflow_report.contains("toy.c:25"), "{overflow_report}");
    let (uaf, uaf_report) = &inputs[1];
    assert_eq!(uaf, b"FUZZ");
    assert!(uaf_report.contains("heap-use-after-free") && uaf_report.contains("toy.c:34"), "{uaf_report}");
    assert!(html.contains("&quot;FUZZ&quot;</code> (4 B, from "), "{html}");
    assert!(stderr.contains("heap-use-after-free  ") && stderr.contains(" -> 4 bytes ("), "{stderr}");
}
