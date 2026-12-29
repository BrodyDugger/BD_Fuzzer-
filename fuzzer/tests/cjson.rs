// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! End to end against a real program: an old cJSON with known overflows
//! (CVE-2016-10749 and two in cJSON_Minify; see targets/cjson/README.md).

mod common;

use common::{file_names, scratch_dir};
use dumbfuzz::forkserver::ForkserverTarget;
use dumbfuzz::guided::CrashRecord;
use dumbfuzz::minimize::minimize_run;
use dumbfuzz::samples::load;
use dumbfuzz::target::{CoverageTarget, Outcome, Target};
use dumbfuzz::view::View;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

fn targets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../targets")
}

/// targets/cjson/cjson-cov, built with make.
fn cjson_cov() -> PathBuf {
    let dir = targets().join("cjson");
    let ok = Command::new("make").arg("-s").arg("-C").arg(&dir)
        .status().expect("could not run make").success();
    assert!(ok, "building the cJSON target failed");
    dir.join("cjson-cov")
}

/// What the target prints to stderr for this input, without the fuzzer.
fn replay(binary: &Path, input: &[u8]) -> String {
    let mut child = Command::new(binary)
        .env("ASAN_OPTIONS", "detect_leaks=0")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    String::from_utf8_lossy(&child.wait_with_output().unwrap().stderr).into_owned()
}

/// The functions the known overflows are in.
const BUGGY: [&str; 2] = ["parse_string", "cJSON_Minify"];

/// With crash-lineage deprioritization on (as in production), seed 5 finds the
/// cJSON_Minify overflow on run 163 and the deeper parse_string one on run
/// 2,019; 10,000 runs leaves comfortable margin, since another clang may place
/// the edges differently. (The run is iteration-bound, so it is deterministic
/// across machines.)
#[test]
fn guided_finds_both_cjson_overflows() {
    let binary = cjson_cov();
    let out = scratch_dir("cjson-guided");
    let output = Command::new(env!("CARGO_BIN_EXE_dumbfuzz"))
        .args(["--guided", "--seed", "5", "--iterations", "10000"])
        .args(["--out", out.to_str().unwrap(), "--"])
        .arg(&binary)
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");

    // Every stored input still gives the crash on its own, in one of the two
    // functions (not, say, in the harness), and both functions have one.
    let crashes = out.join("crashes");
    let mut found = Vec::new();
    for name in file_names(&crashes).iter().filter(|name| !name.ends_with(".txt")) {
        let input = fs::read(crashes.join(name)).unwrap();
        let report = replay(&binary, &input);
        assert!(report.contains("heap-buffer-overflow"), "{input:?}: {report}");
        let top = report.lines().find(|line| line.trim_start().starts_with("#0 ")).unwrap_or_default();
        let function = BUGGY.into_iter().find(|function| top.contains(&format!(" in {function} ")));
        found.push(function.unwrap_or_else(|| panic!("{input:?}: {report}")));
    }
    let html = fs::read_to_string(out.join("report.html")).expect("no report.html");
    assert!(html.contains("Functions of cJSON.c"), "{html}");
    for function in BUGGY {
        assert!(found.contains(&function), "nothing stored for {function}: {found:?}");
        let cell = format!("<td><code>{function}</code>");
        let row = html.lines().find(|line| line.contains(&cell)).unwrap_or_else(|| panic!("no {function} row"));
        assert!(row.contains("&#10006; heap-buffer-overflow"), "{row}");
    }
}

/// An unclosed string and an unclosed comment crash cJSON_Minify with the same
/// stack, but are two bugs (ISSUE-0011). Longer inputs that hit the same bugs
/// add nothing.
#[test]
fn one_input_is_kept_per_cjson_bug() {
    let binary = cjson_cov();
    let command = vec![binary.display().to_string()];
    let limit = Duration::from_secs(5);
    let mut target = ForkserverTarget::start(command.clone(), limit, None).unwrap();
    let inputs = [
        "1 \"", "1\"bc", "1{\"b\": \"d", "1// b\n\"", // a string
        "1 /*", "1/* b * /", "1[2, /*\"", "1\"b\" /* d", // a comment
        "1\"bc\\", "1 {\"b\\", // a string that ends in a backslash
        "0\"bc\\", "0 \"\\n\\", // the same, parsed
    ];
    let crashes: Vec<CrashRecord> = inputs
        .iter()
        .map(|input| match target.run(input.as_bytes()).unwrap() {
            Outcome::Crash { report } => {
                CrashRecord { input: input.as_bytes().to_vec(), report, edges: target.edges_hit(), wrote_file: false }
            }
            other => panic!("{input}: expected Crash, got {other:?}"),
        })
        .collect();

    let mut raw = ForkserverTarget::start_with(command, limit, "symbolize=0", None).unwrap();
    let out = scratch_dir("cjson-per-bug");
    let stored = minimize_run(&out, &crashes, &mut raw, &binary, &|| false, &mut |_| {}).unwrap();
    let mut kept: Vec<String> = stored.iter().map(|s| String::from_utf8_lossy(&s.input).into_owned()).collect();
    kept.sort();
    assert_eq!(kept, ["0\"\\", "1\"", "1\"\\", "1/*"]);
}

/// The functions of cJSON that these inputs reach, together.
fn functions_reached(inputs: &[Vec<u8>]) -> Vec<String> {
    let binary = cjson_cov();
    let mut target = ForkserverTarget::start(vec![binary.display().to_string()], Duration::from_secs(5), None).unwrap();
    let View::Table(table) = View::load(&binary, target.guard_offsets()).unwrap() else { panic!("got a tree") };
    let mut hit = vec![false; target.edges() + 1];
    for input in inputs {
        let outcome = target.run(input).unwrap();
        assert_eq!(outcome, Outcome::Ok, "{}", String::from_utf8_lossy(input));
        for guard in target.edges_hit() {
            hit[guard] = true;
        }
    }
    table.functions.iter().filter(|f| f.guards.iter().any(|&guard| hit[guard])).map(|f| f.name.clone()).collect()
}

/// A call the harness never really makes would leave its function at 0, and
/// no bug in it could be found.
#[test]
fn the_input_reaches_each_function() {
    let reached = functions_reached(&[br#"0{"a":[1,"b"],"c":null}"#.to_vec(), b"1[1]".to_vec()]);
    let wanted = [
        "cJSON_PrintUnformatted", "cJSON_PrintBuffered", "ensure", "update", "pow2gt",
        "cJSON_Duplicate", "cJSON_GetArraySize", "cJSON_GetArrayItem",
        "cJSON_GetObjectItem", "cJSON_HasObjectItem", "cJSON_strcasecmp", "cJSON_Minify",
    ];
    let missed: Vec<&str> = wanted.into_iter().filter(|name| !reached.iter().any(|r| r == name)).collect();
    assert!(missed.is_empty(), "never reached: {missed:?}");
}

/// The samples are ordinary JSON: none crashes, and none is near a known bug.
/// Together they reach the key lookups, which no seed reached without them.
#[test]
fn the_samples_run_clean_and_reach_the_lookups() {
    let samples = load(&targets().join("cjson/samples"), 64).unwrap();
    assert_eq!(samples.len(), 8);
    for sample in &samples {
        let text = String::from_utf8_lossy(sample);
        assert!(!text.contains('\\') && !text.contains("//") && !text.contains("/*"), "{text}");
    }
    let reached = functions_reached(&samples); // also checks that none crashes
    for name in ["cJSON_GetObjectItem", "cJSON_HasObjectItem", "cJSON_strcasecmp"] {
        assert!(reached.iter().any(|r| r == name), "{name} not reached: {reached:?}");
    }
}

/// cJSON has edges in code the compiler made itself, with a function but no
/// line. The table must count them all (ISSUE-0009).
#[test]
fn the_function_table_has_every_edge() {
    let binary = cjson_cov();
    let target = ForkserverTarget::start(vec![binary.display().to_string()], Duration::from_secs(5), None).unwrap();
    let View::Table(table) = View::load(&binary, target.guard_offsets()).unwrap() else { panic!("got a tree") };
    let in_table: usize = table.functions.iter().map(|function| function.guards.len()).sum();
    assert_eq!(in_table, target.guard_offsets().len());
}

/// The fuzzer and the shared C code work for any target, so they name none.
/// (The toy is an exception: it is what their comments use as the example.)
#[test]
fn nothing_shared_mentions_a_target() {
    let names: Vec<String> = file_names(&targets()).into_iter().filter(|name| name != "runtime" && name != "toy").collect();
    assert!(names.contains(&"cjson".to_string()), "{names:?}");
    for dir in [Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), targets().join("runtime")] {
        for file in file_names(&dir) {
            let text = fs::read_to_string(dir.join(&file)).unwrap().to_lowercase();
            for name in &names {
                assert!(!text.contains(&name.to_lowercase()), "{file} mentions {name}");
            }
        }
    }
}

