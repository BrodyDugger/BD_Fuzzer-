// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

use crate::crash_store::fnv1a;
use crate::fuzz::{record_outcome, Config, Stats};
use crate::input::random_input;
use crate::mutate::{mutate, splice};
use crate::rng::Rng;
use crate::stop;
use crate::target::{CoverageTarget, Outcome};
use crate::triage::Triage;
use std::collections::HashSet;
use std::fs;
use std::io;
use std::time::Instant;


/// One run in this many tries a fresh random input instead of a mutation, so
/// inputs too long to build a few bytes at a time (the toy's overflow needs
/// 9) still get tried, as in dumb mode.
const RANDOM_EVERY: usize = 10;
/// On the `--dict` path, about one mutation run in this many splices two
/// corpus entries instead of mutating one. Off that path, never.
const SPLICE_EVERY: usize = 3;
/// What `on_run` sees of the run that just finished, besides the totals:
/// its input and the coverage map it produced (index = guard).
pub struct RunView<'a> {
    pub input: &'a [u8],
    pub coverage: &'a [u8],
}

/// How often one edge (coverage guard) was hit, and the run that first hit it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EdgeStat {
    pub hits: u64,
    pub first_run: Option<u64>,
}

/// What became of the samples.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SampleStats {
    pub run: u64,
    /// The ones that reached a new edge and joined the corpus.
    pub kept: u64,
}

#[derive(Debug, Clone, Default)]
pub struct GuidedStats {
    /// The same counters as dumb mode: runs, crashes, bug types, first crash.
    pub stats: Stats,
    pub edges_total: usize,
    pub edges_covered: usize,
    pub corpus_len: usize,
    /// Index = guard number; length `edges_total + 1`, index 0 unused.
    pub edge_stats: Vec<EdgeStat>,
    /// The crashes, grouped into distinct bugs.
    pub triage: Triage,
    /// One per distinct crashing input in this run, in the order found.
    pub crashes: Vec<CrashRecord>,
    pub samples: SampleStats,
}


/// A crashing input from this run, with its original report.
#[derive(Debug, Clone, PartialEq)]
pub struct CrashRecord {
    pub input: Vec<u8>,
    pub report: String,
    /// The edges (guards) it reached, in order.
    pub edges: Vec<usize>,
    /// True if this run wrote its crash file; false if an earlier run in the
    /// same `out/` had already saved it.
    pub wrote_file: bool,
}


/// Coverage-guided fuzzing. The first runs are `cfg.samples`, in order.
/// After them, one run in `RANDOM_EVERY` tries a fresh random input; the
/// rest mutate a corpus entry, the newest one half the time and any one
/// otherwise. Until an input made here joins the corpus, the newest is only
/// the last sample kept, so every entry is equally likely.
///
/// An input that reaches an edge no earlier run reached joins the corpus
/// (unless it crashed, or is already there) and is saved to `out/corpus/`.
/// Stops by itself once every edge has been hit, or earlier at
/// `cfg.iterations`, `cfg.duration`, or Ctrl-C. `on_run` is called after
/// every run, for the status line or the live map.
pub fn fuzz_guided(
    target: &mut dyn CoverageTarget,
    cfg: &Config,
    deprioritize: bool,
    on_run: &mut dyn FnMut(&GuidedStats, &RunView),
) -> io::Result<GuidedStats> {
    let crash_dir = cfg.out.join("crashes");
    let corpus_dir = cfg.out.join("corpus");
    let mut rng = Rng::new(cfg.seed);
    let edges = target.edges();
    let mut corpus: Vec<Vec<u8>> = vec![Vec::new()];
    // Index-aligned with `corpus`: how often mutating an entry has re-found a
    // known crash. Higher means the entry is chosen to mutate less often.
    let mut demerits: Vec<u64> = vec![0; corpus.len()];
    let mut in_corpus: HashSet<Vec<u8>> = corpus.iter().cloned().collect();
    let mut crash_inputs = HashSet::new();
    let mut guided = GuidedStats {
        edges_total: edges,
        corpus_len: corpus.len(),
        edge_stats: vec![EdgeStat::default(); edges + 1],
        ..GuidedStats::default()
    };
    // Without samples, today's rule from the start.
    let mut found_one = cfg.samples.is_empty();
    let start = Instant::now();

    while guided.stats.execs < cfg.iterations {
        if edges > 0 && guided.edges_covered == edges {
            break; // every edge reached: nothing left to find
        }
        if cfg.duration.is_some_and(|limit| start.elapsed() >= limit) || stop::requested() {
            break; // out of time, or Ctrl-C: stop like a finished run
        }
        let sample = cfg.samples.get(guided.stats.execs as usize);
        let mut parent = None;
        let input = if let Some(sample) = sample {
            sample.clone() // no random numbers, so the rest is the same
        } else if rng.range_inclusive(1, RANDOM_EVERY) == 1 {
            random_input(&mut rng, cfg.max_len)
        } else {
            // The newest entry is the latest step deeper into the target, so
            // building on it is how a funnel like FUZZ gets climbed. For any
            // other entry the fallback, when deprioritizing, favors lineages
            // that have not kept re-finding a known crash (see `demerits`).
            let chosen = if found_one && rng.range_inclusive(0, 1) == 0 {
                corpus.len() - 1
            } else if deprioritize && demerits.iter().any(|&d| d > 0) {
                // Only a blamed lineage changes the pick. With every demerit
                // still 0 the weights are equal, so we draw exactly as the
                // uniform fallback does — the run diverges from today's
                // behavior only once a lineage has actually re-found a known
                // crash, never merely because the mechanism is on.
                let weights: Vec<f64> = demerits.iter().map(|&d| 1.0 / (1 + d) as f64).collect();
                rng.weighted_index(&weights)
            } else {
                rng.range_inclusive(0, corpus.len() - 1)
            };
            parent = Some(chosen);
            // The dict check comes first, so a no-dict run never draws the
            // splice die and its RNG stream is unchanged.
            if !cfg.dict.is_empty() && corpus.len() >= 2 && rng.range_inclusive(1, SPLICE_EVERY) == 1 {
                let other = rng.range_inclusive(0, corpus.len() - 1);
                splice(&mut rng, &corpus[chosen], &corpus[other], cfg.max_len)
            } else {
                mutate(&mut rng, &corpus[chosen], cfg.max_len, &cfg.dict)
            }
        };
        let outcome = target.run(&input)?;
        let run = guided.stats.execs + 1;

        let mut new_edge = false;
        for (guard, &hit) in target.coverage().iter().enumerate().skip(1) {
            if hit == 0 {
                continue;
            }
            let edge = &mut guided.edge_stats[guard];
            edge.hits += 1;
            if edge.first_run.is_none() {
                edge.first_run = Some(run);
                guided.edges_covered += 1;
                new_edge = true;
            }
        }
        // A crashing input would only crash again, so it does not join; nor
        // does a copy of an entry already there (mutation can undo itself).
        let crashed = matches!(outcome, Outcome::Crash { .. });
        if new_edge && !crashed && in_corpus.insert(input.clone()) {
            fs::create_dir_all(&corpus_dir)?;
            fs::write(corpus_dir.join(format!("input-{:016x}", fnv1a(&input))), &input)?;
            corpus.push(input.clone());
            demerits.push(0);
            guided.corpus_len = corpus.len();
            match sample {
                Some(_) => guided.samples.kept += 1,
                None => found_one = true,
            }
        }
        if sample.is_some() {
            guided.samples.run += 1;
        }

        let crash_report = match &outcome {
            Outcome::Crash { report } => Some(report.clone()),
            _ => None,
        };
        if let Some(report) = &crash_report {
            let new_bug = guided.triage.add(run, &input, report);
            // A lineage that keeps re-finding a crash we already have is
            // mutated less, so the search spends more of its budget elsewhere.
            if deprioritize && !new_bug {
                if let Some(i) = parent {
                    demerits[i] += 1;
                }
            }
        }
        // Checked before record_outcome adds it: first time this run?
        let new_this_run = crash_report.is_some() && !crash_inputs.contains(&input);
        let wrote_file = record_outcome(&mut guided.stats, &mut crash_inputs, outcome, &input, &crash_dir, start)?;
        if let (true, Some(report)) = (new_this_run, crash_report) {
            guided.crashes.push(CrashRecord { input: input.clone(), report, edges: target.edges_hit(), wrote_file });
        }
        on_run(&guided, &RunView { input: &input, coverage: target.coverage() });
    }

    guided.stats.elapsed = start.elapsed();
    Ok(guided)
}




