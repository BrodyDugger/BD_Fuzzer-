// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Runs the built `dumbfuzz` binary and checks its exit codes and output.

mod common;

use common::{c_fixture, file_names, scratch_dir};
use serde_json::Value;
use std::fs;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};


fn fixture(name: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    path.to_string_lossy().into_owned()
}

fn dumbfuzz(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_dumbfuzz")).args(args).output().unwrap()
}

fn summary(out: &Path) -> Value {
    serde_json::from_str(&fs::read_to_string(out.join("summary.json")).unwrap()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn a_run_with_no_crashes_exits_0_and_writes_the_summary() {
    let out = scratch_dir("cli-ok");
    let target = fixture("noread_exit3.sh");
    let output = dumbfuzz(&["--iterations", "20", "--seed", "1", "--out", out.to_str().unwrap(), "--", &target]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stderr(&output).contains("seed 1"), "{}", stderr(&output));
    let summary = summary(&out);
    assert_eq!(summary["execs"], 20);
    assert_eq!(summary["seed"], 1);
    assert_eq!(summary["command"][0], target.as_str());
}

#[test]
fn a_run_that_finds_crashes_still_exits_0() {
    let out = scratch_dir("cli-crashes");
    let output = dumbfuzz(&["--iterations", "5", "--out", out.to_str().unwrap(), "--", &fixture("segv.sh")]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(summary(&out)["crashes"], 5);
    assert!(out.join("crashes").is_dir());
}

#[test]
fn without_seed_the_clock_seed_is_printed_and_recorded() {
    let out = scratch_dir("cli-clock");
    let output = dumbfuzz(&["--iterations", "1", "--out", out.to_str().unwrap(), "--", &fixture("noread_exit3.sh")]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let seed = summary(&out)["seed"].as_u64().expect("seed is not a number");
    assert!(stderr(&output).contains(&format!("seed {seed}")), "{}", stderr(&output));
}

#[test]
fn a_missing_target_exits_1() {
    let out = scratch_dir("cli-missing");
    let output = dumbfuzz(&["--out", out.to_str().unwrap(), "--", "/no/such/program"]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
}

#[test]
fn an_unwritable_out_exits_1_before_fuzzing() {
    let dir = scratch_dir("cli-unwritable");
    let file = dir.join("a-file");
    fs::write(&file, "").unwrap();
    let out = file.join("out"); // a directory inside a file cannot be created
    let output = dumbfuzz(&["--out", out.to_str().unwrap(), "--", &fixture("noread_exit3.sh")]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
}

#[test]
fn bad_arguments_exit_2_with_usage() {
    for args in [&[][..], &["--", ][..], &["--speed", "9", "--", "./toy"][..]] {
        let output = dumbfuzz(args);
        assert_eq!(output.status.code(), Some(2), "{args:?}: {}", stderr(&output));
        assert!(stderr(&output).contains("usage:"), "{args:?}: {}", stderr(&output));
    }
}

#[test]
fn guided_without_runtime_exits_1() {
    // A program not built with the coverage runtime never starts the
    // forkserver: a clear error, at once, not a hang.
    let out = scratch_dir("cli-guided-no-runtime");
    let began = std::time::Instant::now();
    let output = dumbfuzz(&["--guided", "--out", out.to_str().unwrap(), "--", &fixture("noread_exit3.sh")]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(stderr(&output).contains("runtime"), "{}", stderr(&output));
    assert!(began.elapsed() < std::time::Duration::from_secs(5), "took {:?}", began.elapsed());
}

#[test]
fn guided_writes_a_report() {
    // branches.c has one if, so a guided run covers it all and stops quickly.
    let out = scratch_dir("cli-guided-report");
    let target = c_fixture("branches").display().to_string();
    let output = dumbfuzz(&["--guided", "--seed", "1", "--out", out.to_str().unwrap(), "--", &target]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let html = fs::read_to_string(out.join("report.html")).expect("no report.html");
    assert!(html.contains("Paths through branches.c"), "{html}");
    assert!(html.contains("c == 'A'"), "{html}");
}

#[test]
fn guided_report_without_the_marker_is_a_function_table() {
    let out = scratch_dir("cli-guided-table");
    let target = c_fixture("never").display().to_string();
    let output = dumbfuzz(&["--guided", "--seed", "1", "--iterations", "50", "--out", out.to_str().unwrap(), "--", &target]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let html = fs::read_to_string(out.join("report.html")).expect("no report.html");
    assert!(html.contains("Functions of never.c") && html.contains("<code>main</code>"), "{html}");
    assert!(!html.contains("Paths through"), "{html}");
}

#[test]
fn report_failure_exits_1_but_keeps_the_summary() {
    // With no PATH, llvm-symbolizer cannot be found. The fuzzing itself
    // works (the target is given by its full path), so the summary is saved.
    let out = scratch_dir("cli-report-fails");
    let target = c_fixture("branches").display().to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_dumbfuzz"))
        .args(["--guided", "--seed", "1", "--out", out.to_str().unwrap(), "--", &target])
        .env("PATH", "")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(stderr(&output).contains("report"), "{}", stderr(&output));
    assert!(out.join("summary.json").is_file(), "summary was not saved");
    assert!(!out.join("report.html").exists());
}

#[test]
fn crashes_are_saved_without_a_symbolizer() {
    // With no PATH, llvm-symbolizer cannot be found: reports have no names,
    // but still say what happened and where in the binary.
    let out = scratch_dir("cli-no-symbolizer");
    let target = c_fixture("overflow_on_x").display().to_string();
    let output = Command::new(env!("CARGO_BIN_EXE_dumbfuzz"))
        .args(["--guided", "--seed", "1", "--iterations", "3000"])
        .args(["--out", out.to_str().unwrap(), "--", &target])
        .env("PATH", "")
        .output()
        .unwrap();
    let crashes = out.join("crashes");
    assert!(crashes.is_dir(), "no crash found: {}", stderr(&output));
    let name = file_names(&crashes).into_iter().find(|name| name.ends_with(".txt")).expect("no report");
    let report = fs::read_to_string(crashes.join(name)).unwrap();
    assert!(report.contains("heap-buffer-overflow") && report.contains("overflow_on_x+0x"), "{report}");
}

/// A folder holding these samples.
fn samples_dir(name: &str, samples: &[&[u8]]) -> PathBuf {
    let dir = scratch_dir(name);
    for (index, sample) in samples.iter().enumerate() {
        fs::write(dir.join(format!("sample-{index}")), sample).unwrap();
    }
    dir
}

#[test]
fn samples_are_run_and_recorded() {
    let out = scratch_dir("cli-samples");
    let samples = samples_dir("cli-samples-in", &[b"A", b"B"]);
    let target = c_fixture("branches").display().to_string();
    let output = dumbfuzz(&[
        "--guided", "--seed", "1", "--iterations", "50", "--samples", samples.to_str().unwrap(),
        "--out", out.to_str().unwrap(), "--", &target,
    ]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stderr(&output).contains("dumbfuzz: samples: 2 run, "), "{}", stderr(&output));
    assert_eq!(summary(&out)["samples"]["run"], 2);
    assert_eq!(summary(&out)["samples"]["dir"], samples.to_str().unwrap());
}

#[test]
fn without_samples_nothing_about_them_is_said() {
    let out = scratch_dir("cli-no-samples");
    let target = c_fixture("branches").display().to_string();
    let output = dumbfuzz(&["--guided", "--seed", "1", "--iterations", "50", "--out", out.to_str().unwrap(), "--", &target]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(!stderr(&output).contains("dumbfuzz: samples:"), "{}", stderr(&output));
    assert!(summary(&out).get("samples").is_none());
}

#[test]
fn a_missing_samples_folder_stops_before_fuzzing() {
    let out = scratch_dir("cli-samples-missing");
    let missing = out.join("no-such-folder");
    let target = c_fixture("branches").display().to_string();
    let output = dumbfuzz(&[
        "--guided", "--samples", missing.to_str().unwrap(), "--out", out.to_str().unwrap(), "--", &target,
    ]);
    assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
    assert!(stderr(&output).contains("no-such-folder"), "{}", stderr(&output));
    assert!(!out.join("summary.json").exists());
}

#[test]
fn live_without_guided_exits_2() {
    let output = dumbfuzz(&["--live", "--", &fixture("noread_exit3.sh")]);
    assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
    assert!(stderr(&output).contains("--live"), "{}", stderr(&output));
}

#[test]
fn live_without_a_terminal_falls_back() {
    // A test's stderr is a pipe, not a terminal: --live notes that, then runs
    // exactly like plain --guided, with no escape codes in the output.
    let out = scratch_dir("cli-live-fallback");
    let target = c_fixture("branches").display().to_string();
    let output = dumbfuzz(&["--guided", "--live", "--seed", "1", "--out", out.to_str().unwrap(), "--", &target]);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stderr(&output).contains("--live needs a terminal"), "{}", stderr(&output));
    assert!(!stderr(&output).contains('\x1b'), "escape codes in: {:?}", stderr(&output));
    assert!(out.join("report.html").is_file());
}

#[test]
fn ctrl_c_stops_cleanly() {
    // A terminal's Ctrl-C sends SIGINT to the whole foreground process group,
    // so this does the same: dumbfuzz in a group of its own, SIGINT to the
    // group. The run must stop like a finished one, with results saved, and
    // the target must not have been hit by it (no signal-2 crash).
    let out = scratch_dir("cli-ctrl-c");
    let target = c_fixture("never").display().to_string();
    let mut child = Command::new(env!("CARGO_BIN_EXE_dumbfuzz"))
        .args(["--guided", "--seed", "1", "--out", out.to_str().unwrap(), "--", &target])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    thread::sleep(Duration::from_secs(1));
    // SAFETY: plain system call; a negative pid means "this process group".
    unsafe { libc::kill(-(child.id() as i32), libc::SIGINT) };

    let began = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        assert!(began.elapsed() < Duration::from_secs(5), "still running 5 s after Ctrl-C");
        thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(status.code(), Some(0), "{status:?}");
    let summary: Value = serde_json::from_str(&fs::read_to_string(out.join("summary.json")).unwrap()).unwrap();
    assert!(summary["execs"].as_u64().unwrap() > 0, "{summary}");
    assert_eq!(summary["crashes"], 0, "the target was hit by the Ctrl-C: {summary}");
    assert!(out.join("report.html").is_file());
}
