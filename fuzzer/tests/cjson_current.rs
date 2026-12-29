// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Fast sanity for the current-cJSON baseline target: the committed sample
//! inputs run cleanly in both modes (parse and minify), the set covers both
//! modes, and a short guided run on the real forkserver reaches a floor of
//! edges. No test asserts a crash — the current code may well be clean (that
//! is the point of a robustness baseline). The campaign itself lives in the
//! target README. See targets/cjson-current/.

mod common;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use common::scratch_dir;
use dumbfuzz::forkserver::ForkserverTarget;
use dumbfuzz::fuzz::Config;
use dumbfuzz::guided::fuzz_guided;
use dumbfuzz::samples::load;

/// A guided run with these samples reaches ~241 edges (seed 1, 1500 runs,
/// measured 2026-12-24); 120 is a deliberately low floor so an rng-path change
/// cannot make this flaky (the ISSUE-0013 lesson).
const FLOOR: usize = 120;

fn targets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../targets")
}

fn samples_dir() -> PathBuf {
    targets().join("cjson-current/samples")
}

/// targets/cjson-current/cjson-current-cov, built with make (which downloads
/// the current cJSON).
fn cjson_current_cov() -> PathBuf {
    let dir = targets().join("cjson-current");
    let ok = Command::new("make").arg("-s").arg("-C").arg(&dir)
        .status().expect("could not run make").success();
    assert!(ok, "building the cjson-current target failed");
    dir.join("cjson-current-cov")
}

/// stderr from running `input`, and whether the process exited cleanly.
fn replay(binary: &Path, input: &[u8]) -> (String, bool) {
    let mut child = Command::new(binary)
        .env("ASAN_OPTIONS", "detect_leaks=0")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    (String::from_utf8_lossy(&out.stderr).into_owned(), out.status.success())
}

/// Every committed sample runs cleanly in both modes (mode byte forced to 0 =
/// parse, 1 = minify): a sample must never be a self-crashing seed.
#[test]
fn the_samples_run_clean_in_both_modes() {
    let binary = cjson_current_cov();
    let samples = load(&samples_dir(), 64).unwrap();
    assert!(samples.len() >= 8, "only {} samples", samples.len());
    for sample in &samples {
        for mode in [0u8, 1u8] {
            let mut input = sample.clone();
            input[0] = mode;
            let (stderr, ok) = replay(&binary, &input);
            assert!(
                ok && !stderr.contains("AddressSanitizer") && !stderr.contains("runtime error"),
                "a sample crashed in mode {mode}:\n{stderr}"
            );
        }
    }
}

/// The committed set carries both a parse-mode and a minify-mode seed (first
/// byte even for some, odd for others).
#[test]
fn the_set_covers_both_modes() {
    let samples = load(&samples_dir(), 64).unwrap();
    assert!(samples.iter().any(|s| s[0] % 2 == 0), "no parse-mode sample");
    assert!(samples.iter().any(|s| s[0] % 2 == 1), "no minify-mode sample");
}

/// A short guided run on the real forkserver is reproducible and reaches at
/// least a conservative floor of edges — a floor, not a pinned count.
#[test]
fn a_short_guided_run_covers_a_floor() {
    let binary = cjson_current_cov();
    let samples = load(&samples_dir(), 512).unwrap();
    let out = scratch_dir("cjson-current-guided");
    let cfg = Config { seed: 1, iterations: 1500, duration: None, max_len: 512, out, samples, dict: Vec::new() };
    let mut t = ForkserverTarget::start(
        vec![binary.to_str().unwrap().to_string()],
        Duration::from_secs(5),
        None,
    )
    .unwrap();
    let g = fuzz_guided(&mut t, &cfg, true, &mut |_, _| {}).unwrap();
    assert!(g.stats.execs > 0, "no runs happened");
    assert!(g.edges_covered >= FLOOR, "only {} edges covered", g.edges_covered);
}
