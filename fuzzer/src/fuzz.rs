// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

use crate::bug_type::bug_type;
use crate::crash_store::save_crash;
use crate::input::random_input;
use crate::rng::Rng;
use crate::target::{Outcome, Target};
use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};




/// What one fuzzing run does. The per-run timeout belongs to the target.
#[derive(Debug, Clone)]
pub struct Config {
    pub seed: u64,
    /// Stop after this many runs.
    pub iterations: u64,
    /// Also stop after this long, if set; whichever comes first.
    pub duration: Option<Duration>,
    /// Longest input generated.
    pub max_len: usize,
    /// Crashes are saved in `out/crashes/`.
    pub out: PathBuf,
    /// Guided only: inputs to run first (`--samples`). Dumb mode ignores them.
    pub samples: Vec<Vec<u8>>,
    /// Guided only: the token dictionary (`--dict`). Empty leaves mutation as
    /// today; non-empty turns on token ops and corpus splicing.
    pub dict: Vec<Vec<u8>>,
}

/// The run that first crashed: its number (1-based) and when.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FirstCrash {
    pub execs: u64,
    pub secs: f64,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Stats {
    pub execs: u64,
    pub crashes: u64,
    pub unique_crash_inputs: u64,
    pub timeouts: u64,
    pub out_of_memory: u64,
    pub elapsed: Duration,
    pub first_crash: Option<FirstCrash>,
    /// Crashes per bug type (see `bug_type`). Sorted, so the summary is stable.
    pub bug_types: BTreeMap<String, u64>,
}


/// Runs random inputs against `target` until `cfg` says stop. An `Err` from
/// the target, or from saving a crash, stops the run and is returned.
pub fn fuzz(target: &mut dyn Target, cfg: &Config) -> io::Result<Stats> {
    let crash_dir = cfg.out.join("crashes");
    let mut rng = Rng::new(cfg.seed);
    let mut stats = Stats::default();
    let mut crash_inputs = HashSet::new();
    let start = Instant::now();

    while stats.execs < cfg.iterations {
        if cfg.duration.is_some_and(|limit| start.elapsed() >= limit) {
            break;
        }
        let input = random_input(&mut rng, cfg.max_len);
        let outcome = target.run(&input)?;
        record_outcome(&mut stats, &mut crash_inputs, outcome, &input, &crash_dir, start)?;
    }

    stats.elapsed = start.elapsed();
    Ok(stats)
}

/// Counts one finished run in `stats`. For a crash, also counts its bug type,
/// records the first crash, and saves the input to `crash_dir`. Shared by the
/// dumb and guided loops so both count runs the same way. `crash_inputs`
/// holds this run's crashing inputs, so `unique_crash_inputs` counts distinct
/// inputs in this run, whatever an earlier run left in `crash_dir`.
/// Returns true if it wrote a new crash file.
pub(crate) fn record_outcome(
    stats: &mut Stats,
    crash_inputs: &mut HashSet<Vec<u8>>,
    outcome: Outcome,
    input: &[u8],
    crash_dir: &Path,
    start: Instant,
) -> io::Result<bool> {
    stats.execs += 1;
    match outcome {
        Outcome::Ok => {}
        Outcome::Timeout => stats.timeouts += 1,
        Outcome::OutOfMemory => stats.out_of_memory += 1,
        Outcome::Crash { report } => {
            stats.crashes += 1;
            *stats.bug_types.entry(bug_type(&report)).or_insert(0) += 1;
            if stats.first_crash.is_none() {
                let secs = start.elapsed().as_secs_f64();
                stats.first_crash = Some(FirstCrash { execs: stats.execs, secs });
            }
            if crash_inputs.insert(input.to_vec()) {
                stats.unique_crash_inputs += 1;
            }
            // Written once; a file left by an earlier run is kept as it is.
            return save_crash(crash_dir, input, &report);
        }
    }
    Ok(false)
}





