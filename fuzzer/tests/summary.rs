// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

mod common;

use common::scratch_dir;
use dumbfuzz::fuzz::{FirstCrash, Stats};
use dumbfuzz::guided::{GuidedStats, SampleStats};
use dumbfuzz::summary::{write_guided_summary, write_summary};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::Duration;


fn command() -> Vec<String> {
    vec!["./toy".to_string(), "@@".to_string()]
}

/// Writes a summary into `out` and parses it back.
fn written(out: &Path, stats: &Stats) -> Value {
    write_summary(out, 7, &command(), stats).unwrap();
    let text = fs::read_to_string(out.join("summary.json")).unwrap();
    serde_json::from_str(&text).unwrap()
}

#[test]
fn every_field_is_written() {
    let stats = Stats {
        execs: 1000,
        crashes: 3,
        unique_crash_inputs: 2,
        timeouts: 1,
        out_of_memory: 4,
        elapsed: Duration::from_secs(2),
        first_crash: Some(FirstCrash { execs: 212, secs: 0.27 }),
        bug_types: BTreeMap::from([
            ("heap-buffer-overflow".to_string(), 2),
            ("signal-11".to_string(), 1),
        ]),
    };
    let summary = written(&scratch_dir("summary-all"), &stats);
    assert_eq!(
        summary,
        json!({
            "seed": 7,
            "command": ["./toy", "@@"],
            "execs": 1000,
            "elapsed_secs": 2.0,
            "execs_per_sec": 500.0,
            "crashes": 3,
            "unique_crash_inputs": 2,
            "timeouts": 1,
            "out_of_memory": 4,
            "first_crash": {"execs": 212, "secs": 0.27},
            "bug_types": {"heap-buffer-overflow": 2, "signal-11": 1}
        })
    );
}

#[test]
fn no_crash_writes_null_first_crash() {
    let stats = Stats { execs: 10, elapsed: Duration::from_secs(1), ..Stats::default() };
    let summary = written(&scratch_dir("summary-null"), &stats);
    assert_eq!(summary["first_crash"], Value::Null);
    assert_eq!(summary["bug_types"], json!({}));
}


#[test]
fn zero_elapsed_gives_a_zero_rate_not_null() {
    // execs / 0.0 is infinity, which JSON cannot hold; serde_json would write null.
    let summary = written(&scratch_dir("summary-zero"), &Stats::default());
    assert_eq!(summary["execs_per_sec"], json!(0.0));
}

#[test]
fn creates_the_out_directory() {
    // With no crashes, nothing else has created out/ yet.
    let out = scratch_dir("summary-mkdir").join("not/there/yet");
    written(&out, &Stats::default());
    assert!(out.join("summary.json").is_file());
}

#[test]
fn guided_summary_adds_coverage_fields() {
    let out = scratch_dir("summary-guided");
        let guided = GuidedStats {
        stats: Stats { execs: 9282, elapsed: Duration::from_secs(2), ..Stats::default() },
        edges_total: 15,
        edges_covered: 15,
        corpus_len: 9,
        ..GuidedStats::default()
    };

    write_guided_summary(&out, 1, &command(), &guided, None).unwrap();
    let summary: Value = serde_json::from_str(&fs::read_to_string(out.join("summary.json")).unwrap()).unwrap();
    assert_eq!(summary["edges_total"], 15);
    assert_eq!(summary["edges_covered"], 15);
    assert_eq!(summary["corpus_len"], 9);
    // Every dumb-mode field is still there, unchanged.
    assert_eq!(summary["execs"], 9282);
    assert_eq!(summary["seed"], 1);
    assert_eq!(summary["execs_per_sec"], 4641.0);
    assert_eq!(summary["first_crash"], Value::Null);
    assert_eq!(summary.as_object().unwrap().len(), 14);
}

#[test]
fn guided_summary_records_the_samples() {
    let out = scratch_dir("summary-samples");
    let guided = GuidedStats { samples: SampleStats { run: 8, kept: 6 }, ..GuidedStats::default() };
    write_guided_summary(&out, 1, &command(), &guided, Some(Path::new("targets/cjson/samples"))).unwrap();
    let summary: Value = serde_json::from_str(&fs::read_to_string(out.join("summary.json")).unwrap()).unwrap();
    assert_eq!(summary["samples"], json!({"dir": "targets/cjson/samples", "run": 8, "kept": 6}));
}
