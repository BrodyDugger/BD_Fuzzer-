// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! ForkserverTarget against C fixtures built with the dumbfuzz runtime.

mod common;

use common::c_fixture;
use dumbfuzz::forkserver::ForkserverTarget;
use dumbfuzz::target::{CoverageTarget, Outcome, Target};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const T: Duration = Duration::from_secs(5);

fn start(name: &str, args: &[&str], timeout: Duration) -> ForkserverTarget {
    let mut command = vec![c_fixture(name).display().to_string()];
    command.extend(args.iter().map(|a| a.to_string()));
    ForkserverTarget::start(command, timeout, None).unwrap()
}

const MB: u64 = 1024 * 1024;

/// A forkserver target for a C fixture with a per-run memory cap.
fn start_capped(name: &str, rss_limit: Option<u64>) -> ForkserverTarget {
    ForkserverTarget::start(vec![c_fixture(name).display().to_string()], T, rss_limit).unwrap()
}

fn is_crash(outcome: &Outcome) -> bool {
    matches!(outcome, Outcome::Crash { .. })
}

fn shell_fixture(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name).display().to_string()
}

#[test]
fn ok_input_is_ok() {
    assert_eq!(start("branches", &[], T).run(b"A").unwrap(), Outcome::Ok);
}

#[test]
fn coverage_differs_by_input() {
    let mut target = start("branches", &[], T);
    assert!(target.edges() > 0);
    target.run(b"A").unwrap();
    let took_a = target.coverage().to_vec();
    target.run(b"B").unwrap();
    let took_b = target.coverage().to_vec();
    assert_eq!(took_a.len(), target.edges() + 1);
    assert_ne!(took_a, took_b);
}

#[test]
fn asan_report_is_a_crash() {
    match start("overflow_on_x", &[], T).run(b"X").unwrap() {
        Outcome::Crash { report } => assert!(report.contains("heap-buffer-overflow"), "{report}"),
        other => panic!("expected Crash, got {other:?}"),
    }
}

#[test]
fn signal_is_a_crash() {
    // abort() raises SIGABRT, which ASan leaves alone (it reports SIGSEGV
    // itself), so this is a crash with no ASan report.
    match start("boom_file", &["@@"], T).run(b"boom").unwrap() {
        Outcome::Crash { report } => assert!(report.starts_with("killed by signal 6"), "{report}"),
        other => panic!("expected Crash, got {other:?}"),
    }
}

#[test]
fn hang_is_a_timeout_and_the_server_still_works() {
    let mut target = start("hang", &[], Duration::from_millis(200));
    let began = Instant::now();
    assert_eq!(target.run(b"H").unwrap(), Outcome::Timeout);
    assert!(began.elapsed() < Duration::from_secs(2), "took {:?}", began.elapsed());
    assert_eq!(target.run(b"a").unwrap(), Outcome::Ok);
}

#[test]
fn reports_go_to_the_right_run() {
    let mut target = start("overflow_on_x", &[], T);
    let outcomes: Vec<bool> =
        [b"X", b"a", b"X", b"a"].iter().map(|input| is_crash(&target.run(*input).unwrap())).collect();
    assert_eq!(outcomes, [true, false, true, false]);
}

#[test]
fn stdin_is_rewound_each_run() {
    // If the input file were not rewound, the second child would read EOF
    // instead of "X" and not crash.
    let mut target = start("overflow_on_x", &[], T);
    assert_eq!(target.run(b"a").unwrap(), Outcome::Ok);
    assert!(is_crash(&target.run(b"X").unwrap()));
}

#[test]
fn at_at_input_works() {
    let mut target = start("boom_file", &["@@"], T);
    assert!(is_crash(&target.run(b"boom").unwrap()));
    assert_eq!(target.run(b"fine").unwrap(), Outcome::Ok);
}

#[test]
fn program_without_runtime_is_an_error() {
    let began = Instant::now();
    let err = ForkserverTarget::start(vec![shell_fixture("noread_exit3.sh")], T, None).err().expect("started");
    assert!(err.to_string().contains("runtime"), "{err}");
    assert!(began.elapsed() < Duration::from_secs(2), "took {:?}", began.elapsed());
}

#[test]
fn program_that_never_says_hello_is_an_error() {
    // Gives up after the 5 s startup allowance, not the 200 ms run timeout.
    let began = Instant::now();
    let result = ForkserverTarget::start(vec![shell_fixture("hang.sh")], Duration::from_millis(200), None);
    assert!(result.is_err());
    let took = began.elapsed();
    assert!(took >= Duration::from_secs(5) && took < Duration::from_secs(8), "took {took:?}");
}

#[test]
fn a_short_run_timeout_does_not_cut_startup_short() {
    // 1 ms per run is far less than startup takes; start must still succeed.
    let mut target = start("hang", &[], Duration::from_millis(1));
    assert_eq!(target.run(b"H").unwrap(), Outcome::Timeout);
}


#[test]
fn drop_stops_the_server() {
    let target = start("branches", &[], T);
    let pid = target.server_pid() as i32;
    drop(target);
    // SAFETY: signal 0 only checks whether the process exists.
    let alive = unsafe { libc::kill(pid, 0) } == 0;
    assert!(!alive, "server {pid} still running");
}

#[test]
fn many_runs_are_fast() {
    let mut target = start("branches", &[], T);
    let began = Instant::now();
    for i in 0..500 {
        let input = if i % 2 == 0 { b"A" } else { b"B" };
        assert_eq!(target.run(input).unwrap(), Outcome::Ok);
    }
    let secs = began.elapsed().as_secs_f64();
    assert!(secs < 5.0, "500 runs took {secs:.2} s");
    eprintln!("forkserver: {:.0} runs/sec", 500.0 / secs);
}

#[test]
fn extra_asan_options_reach_the_target() {
    // symbolize=0: frames as (module+offset), no file:line.
    let command = vec![c_fixture("overflow_on_x").display().to_string()];
    let mut target = ForkserverTarget::start_with(command, T, "symbolize=0", None).unwrap();
    match target.run(b"X").unwrap() {
        Outcome::Crash { report } => {
            assert!(report.contains("overflow_on_x+0x"), "{report}");
            assert!(!report.contains(".c:"), "{report}");
        }
        other => panic!("expected Crash, got {other:?}"),
    }
}

/// The part of a report that is the same on every run: no process id, no
/// absolute addresses, and not the registers or the dump of nearby memory.
fn steady(report: &str) -> Vec<String> {
    report
        .lines()
        .take_while(|line| !line.starts_with("Shadow bytes"))
        .filter(|line| !line.starts_with("==") || line.contains("ERROR"))
        .filter(|line| !(line.starts_with('r') && line.contains(" = 0x")))
        .map(|line| {
            line.split(' ')
                .map(|word| match word.find("0x") {
                    _ if word.starts_with("==") => "==PID==ERROR:",
                    Some(0 | 1) => "ADDRESS",
                    _ => word,
                })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

/// The fuzzer looks up the names in a report itself, which is faster. The
/// report must still say everything ASan's own does (ISSUE-0010).
#[test]
fn reports_say_what_asans_own_do() {
    let command = vec![c_fixture("bugs").display().to_string()];
    let mut ours = ForkserverTarget::start(command.clone(), T, None).unwrap();
    let mut asans = ForkserverTarget::start_with(command, T, "symbolize=1", None).unwrap();
    for bug in ["g", "s", "u", "d", "m", "n", "r", "i"] {
        let report_of = |target: &mut ForkserverTarget| match target.run(bug.as_bytes()).unwrap() {
            Outcome::Crash { report } => report,
            other => panic!("{bug}: expected Crash, got {other:?}"),
        };
        let (ours, asans) = (report_of(&mut ours), report_of(&mut asans));
        assert!(asans.contains("bugs.c:"), "{bug}: ASan found no names: {asans}");
        assert_eq!(steady(&ours), steady(&asans), "{bug}");
    }
}

/// Looking up names takes ~0.2 s, so only the first crash at a place may pay
/// for it. If every crash did, this would take ~10 s.
#[test]
fn a_repeated_crash_is_cheap() {
    let mut target = start("overflow_on_x", &[], T);
    let began = Instant::now();
    for _ in 0..50 {
        match target.run(b"X").unwrap() {
            Outcome::Crash { report } => assert!(report.contains("in main ") && report.contains("overflow_on_x.c:"), "{report}"),
            other => panic!("expected Crash, got {other:?}"),
        }
    }
    let secs = began.elapsed().as_secs_f64();
    assert!(secs < 5.0, "50 crashes took {secs:.2} s");
}

#[test]
fn a_memory_hog_is_out_of_memory_and_the_server_still_works() {
    let mut target = start_capped("hog", Some(64 * MB));
    let began = Instant::now();
    assert_eq!(target.run(b"").unwrap(), Outcome::OutOfMemory);
    // The cap fires on memory, not the clock: well before the 5 s timeout.
    assert!(began.elapsed() < Duration::from_secs(2), "took {:?}", began.elapsed());
    // Killing the child left the forkserver able to run the next input.
    assert_eq!(target.run(b"").unwrap(), Outcome::OutOfMemory);
}

#[test]
fn the_limit_does_not_kill_a_small_program() {
    // branches reads one byte and prints a line: nowhere near 64 MB.
    assert_eq!(start_capped("branches", Some(64 * MB)).run(b"A").unwrap(), Outcome::Ok);
}
