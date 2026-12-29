// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT


use crate::fuzz::Stats;
use crate::guided::GuidedStats;
use serde_json::{json, Value};
use std::fs;
use std::io;
use std::path::Path;

/// Writes `out/summary.json` describing a finished run, creating `out` if
/// needed. `command` is the target command line as given, `@@` included.
pub fn write_summary(out: &Path, seed: u64, command: &[String], stats: &Stats) -> io::Result<()> {
    write_json(out, &summary_json(seed, command, stats))
}

/// The same as `write_summary`, plus the guided fields: `edges_total`,
/// `edges_covered`, and `corpus_len`; and `samples`, only if the run had
/// `--samples`, as it cannot be repeated without them.
pub fn write_guided_summary(
    out: &Path,
    seed: u64,
    command: &[String],
    guided: &GuidedStats,
    samples: Option<&Path>,
) -> io::Result<()> {
    let mut summary = summary_json(seed, command, &guided.stats);
    summary["edges_total"] = json!(guided.edges_total);
    summary["edges_covered"] = json!(guided.edges_covered);
    summary["corpus_len"] = json!(guided.corpus_len);
    if let Some(dir) = samples {
        summary["samples"] = json!({"dir": dir, "run": guided.samples.run, "kept": guided.samples.kept});
    }
    write_json(out, &summary)
}

/// The fields every summary has, dumb or guided.
pub fn summary_json(seed: u64, command: &[String], stats: &Stats) -> Value {
    let elapsed_secs = stats.elapsed.as_secs_f64();
    // A run too short to measure would divide by zero, and JSON has no infinity.
    let execs_per_sec = if elapsed_secs > 0.0 { stats.execs as f64 / elapsed_secs } else { 0.0 };
    let first_crash = stats
        .first_crash
        .map(|first| json!({"execs": first.execs, "secs": first.secs}));

    json!({
        "seed": seed,
        "command": command,
        "execs": stats.execs,
        "elapsed_secs": elapsed_secs,
        "execs_per_sec": execs_per_sec,
        "crashes": stats.crashes,
        "unique_crash_inputs": stats.unique_crash_inputs,
        "timeouts": stats.timeouts,
        "out_of_memory": stats.out_of_memory,
        "first_crash": first_crash,
        "bug_types": stats.bug_types,
    })
}

fn write_json(out: &Path, summary: &Value) -> io::Result<()> {
    fs::create_dir_all(out)?;
    let mut text = serde_json::to_string_pretty(summary)?;
    text.push('\n');
    fs::write(out.join("summary.json"), text)
}
