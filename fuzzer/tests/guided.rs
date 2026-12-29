// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The guided loop against fake coverage targets: in memory, no processes.

mod common;

use common::{file_names, scratch_dir};
use dumbfuzz::fuzz::Config;
use dumbfuzz::guided::{fuzz_guided, EdgeStat, GuidedStats, RunView};
use dumbfuzz::target::{CoverageTarget, Outcome, Target};
use std::io;
use std::path::Path;
use std::thread;
use std::time::Duration;

fn config(out: &Path, iterations: u64) -> Config {
    Config { seed: 1, iterations, duration: None, max_len: 16, out: out.to_path_buf(), samples: Vec::new(), dict: Vec::new() }
}

fn guided(target: &mut dyn CoverageTarget, cfg: &Config) -> GuidedStats {
    fuzz_guided(target, cfg, true, &mut |_, _| {}).unwrap()
}

#[test]
fn dict_run_still_finds_the_crash() {
    // With a dict the guided loop uses token ops and splicing; it must still
    // drive the Funnel to its crash (here a `FUZZ` token lands it fast).
    let dir = scratch_dir("dict-run");
    let cfg = Config { dict: vec![b"FUZZ".to_vec()], ..config(&dir, 5000) };
    let mut target = Funnel::new();
    let stats = guided(&mut target, &cfg);
    assert!(stats.stats.crashes > 0, "dict run never crashed");
}


/// The toy's FUZZ funnel in memory: edge 1 always, then one edge per
/// correct byte (F, U, Z, Z at positions 0-3). The last one crashes with a
/// use-after-free report.
struct Funnel {
    map: Vec<u8>,
}

impl Funnel {
    fn new() -> Funnel {
        Funnel { map: vec![0; 6] }
    }
}

impl Target for Funnel {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        self.map.fill(0);
        self.map[1] = 1;
        let depth = input.iter().zip(b"FUZZ").take_while(|(a, b)| a == b).count();
        for edge in 2..2 + depth {
            self.map[edge] = 1;
        }
        Ok(if depth == 4 {
            Outcome::Crash { report: "==1==ERROR: AddressSanitizer: heap-use-after-free on address 0x0\n".into() }
        } else {
            Outcome::Ok
        })
    }
}

impl CoverageTarget for Funnel {
    fn coverage(&self) -> &[u8] {
        &self.map
    }
    fn edges(&self) -> usize {
        5
    }
}

/// Coverage set by call number instead of input: `hits(call)` lists the
/// edges hit on that call (1-based). Optionally crashes on one call, and
/// records every input it is given.
struct Scripted {
    edges: usize,
    hits: fn(u64) -> Vec<usize>,
    crash_on: Option<u64>,
    calls: u64,
    map: Vec<u8>,
    inputs: Vec<Vec<u8>>,
    delay: Duration,
}

impl Scripted {
    fn new(edges: usize, hits: fn(u64) -> Vec<usize>) -> Scripted {
        Scripted { edges, hits, crash_on: None, calls: 0, map: vec![0; edges + 1], inputs: Vec::new(), delay: Duration::ZERO }
    }
}

impl Target for Scripted {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        self.calls += 1;
        self.inputs.push(input.to_vec());
        thread::sleep(self.delay);
        self.map.fill(0);
        for edge in (self.hits)(self.calls) {
            self.map[edge] = 1;
        }
        Ok(if self.crash_on == Some(self.calls) {
            Outcome::Crash { report: "killed by signal 6\n".into() }
        } else {
            Outcome::Ok
        })
    }
}

impl CoverageTarget for Scripted {
    fn coverage(&self) -> &[u8] {
        &self.map
    }
    fn edges(&self) -> usize {
        self.edges
    }
}

#[test]
fn finds_the_bottom_of_a_funnel() {
    let out = scratch_dir("guided-funnel");
    let stats = guided(&mut Funnel::new(), &config(&out, 200_000));
    assert_eq!(stats.edges_covered, 5);
    assert!(stats.stats.execs < 200_000, "never reached the bottom");
    assert_eq!(stats.stats.bug_types.get("heap-use-after-free"), Some(&1));
    // It stopped on the run that found the last edge.
    assert_eq!(stats.edge_stats[5].first_run, Some(stats.stats.execs));
}

#[test]
fn stops_on_the_run_that_covers_the_last_edge() {
    let out = scratch_dir("guided-stop");
    let mut target = Scripted::new(3, |call| match call {
        50.. => vec![1, 2, 3],
        20.. => vec![1, 2],
        _ => vec![1],
    });
    let stats = guided(&mut target, &config(&out, 1000));
    assert_eq!(stats.stats.execs, 50);
    assert_eq!(stats.edges_covered, 3);
}

/// Edge 1 always; edge 2 once the input is at least 3 bytes long.
struct Length {
    map: Vec<u8>,
}

impl Target for Length {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        self.map = vec![0, 1, (input.len() >= 3) as u8];
        Ok(Outcome::Ok)
    }
}

impl CoverageTarget for Length {
    fn coverage(&self) -> &[u8] {
        &self.map
    }
    fn edges(&self) -> usize {
        2
    }
}

/// The inputs saved in out/corpus (none if the folder was never made).
fn corpus_files(out: &Path) -> Vec<Vec<u8>> {
    let dir = out.join("corpus");
    if !dir.exists() {
        return Vec::new();
    }
    file_names(&dir).iter().map(|name| std::fs::read(dir.join(name)).unwrap()).collect()
}

#[test]
fn input_with_a_new_edge_joins_the_corpus() {
    let out = scratch_dir("guided-joins");
    let stats = guided(&mut Length { map: vec![0; 3] }, &config(&out, 10_000));
    assert_eq!(stats.edges_covered, 2);
    let files = corpus_files(&out);
    assert!(files.iter().any(|input| input.len() >= 3), "{files:?}");
    assert_eq!(files.len(), stats.corpus_len - 1); // all but the starting empty input
}

#[test]
fn input_with_no_new_edge_does_not_join() {
    let out = scratch_dir("guided-no-join");
    // Only run 1 can find something new (edge 1); edge 2 is never hit.
    let stats = guided(&mut Scripted::new(2, |_| vec![1]), &config(&out, 50));
    assert!(stats.corpus_len <= 2, "corpus grew to {}", stats.corpus_len);
}

#[test]
fn corpus_never_holds_the_same_input_twice() {
    let out = scratch_dir("guided-dedup");
    // With seed 1, runs 1 and 7 both produce the empty input, the same as the
    // starting entry, and both find a new edge.
    let mut target = Scripted::new(3, |call| if call == 7 { vec![1, 2] } else { vec![1] });
    let stats = guided(&mut target, &config(&out, 20));
    assert_eq!(target.inputs[0], b"");
    assert_eq!(target.inputs[6], b"");
    assert_eq!(stats.edges_covered, 2);
    assert_eq!(stats.corpus_len, 1, "a copy of the empty input joined");
    assert!(corpus_files(&out).is_empty());
}

#[test]
fn crash_counts_coverage_but_does_not_join_the_corpus() {
    let out = scratch_dir("guided-crash");
    // With seed 1, run 6 is the first non-empty input (a fresh random one).
    let mut target = Scripted::new(3, |call| if call == 6 { vec![1, 2] } else { vec![1] });
    target.crash_on = Some(6);
    let stats = guided(&mut target, &config(&out, 20));
    let crashing = &target.inputs[5];
    assert!(!crashing.is_empty(), "test needs a non-empty crashing input");
    assert_eq!(stats.edges_covered, 2);
    assert!(!corpus_files(&out).contains(crashing), "the crashing input joined the corpus");
    assert_eq!(stats.stats.crashes, 1);
    assert_eq!(file_names(&out.join("crashes")).len(), 2); // input + report
}


#[test]
fn edge_stats_count_hits_and_first_run() {
    let out = scratch_dir("guided-edges");
    let mut target = Scripted::new(3, |call| if call == 7 { vec![1, 2] } else { vec![1] });
    let stats = guided(&mut target, &config(&out, 20));
    assert_eq!(stats.edges_total, 3);
    assert_eq!(stats.edges_covered, 2);
    assert_eq!(stats.edge_stats.len(), 4);
    assert_eq!(stats.edge_stats[1], EdgeStat { hits: 20, first_run: Some(1) });
    assert_eq!(stats.edge_stats[2], EdgeStat { hits: 1, first_run: Some(7) });
    assert_eq!(stats.edge_stats[3], EdgeStat { hits: 0, first_run: None });
}

#[test]
fn same_seed_same_inputs() {
    let out = scratch_dir("guided-seed");
    let hits: fn(u64) -> Vec<usize> = |call| if call % 10 == 0 { vec![1, 2] } else { vec![1] };
    let (mut a, mut b, mut c) = (Scripted::new(3, hits), Scripted::new(3, hits), Scripted::new(3, hits));
    guided(&mut a, &config(&out, 100));
    guided(&mut b, &config(&out, 100));
    let mut other_seed = config(&out, 100);
    other_seed.seed = 2;
    guided(&mut c, &other_seed);
    assert_eq!(a.inputs.len(), 100);
    assert_eq!(a.inputs, b.inputs);
    assert_ne!(a.inputs, c.inputs);
}

#[test]
fn iterations_and_duration_still_stop_it() {
    let out = scratch_dir("guided-limits");
    // Edge 2 is never hit, so coverage alone would never stop these.
    let stats = guided(&mut Scripted::new(2, |_| vec![1]), &config(&out, 30));
    assert_eq!(stats.stats.execs, 30);

    let mut slow = Scripted::new(2, |_| vec![1]);
    slow.delay = Duration::from_millis(10);
    let mut cfg = config(&out, u64::MAX);
    cfg.duration = Some(Duration::from_millis(100));
    let stats = guided(&mut slow, &cfg);
    assert!(stats.stats.execs >= 1 && stats.stats.execs < 50, "{} runs", stats.stats.execs);
}

#[test]
fn target_with_no_edges_runs_to_iterations() {
    let out = scratch_dir("guided-no-edges");
    let stats = guided(&mut Scripted::new(0, |_| vec![]), &config(&out, 10));
    assert_eq!(stats.stats.execs, 10);
}

#[test]
fn on_run_is_called_every_run() {
    let out = scratch_dir("guided-on-run");
    let mut seen = Vec::new();
    let mut target = Scripted::new(2, |_| vec![1]);
    let stats = fuzz_guided(&mut target, &config(&out, 25), true, &mut |s, _| seen.push(s.stats.execs)).unwrap();
    assert_eq!(seen, (1..=25).collect::<Vec<u64>>());
    assert_eq!(stats.stats.execs, 25);
}



/// Edge 1 always; edge 2 only for inputs of 9 bytes or more, like the toy's
/// overflow. Mutation adds at most 2 bytes to entries that stay short, so
/// only fresh random inputs can reach it.
struct LongOnly {
    map: Vec<u8>,
}

impl Target for LongOnly {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        self.map = vec![0, 1, (input.len() >= 9) as u8];
        Ok(Outcome::Ok)
    }
}

impl CoverageTarget for LongOnly {
    fn coverage(&self) -> &[u8] {
        &self.map
    }
    fn edges(&self) -> usize {
        2
    }
}

#[test]
fn inputs_too_long_to_build_by_mutation_still_get_tried() {
    let out = scratch_dir("guided-long");
    let stats = guided(&mut LongOnly { map: vec![0; 3] }, &config(&out, 5_000));
    assert_eq!(stats.edges_covered, 2, "never tried an input of 9+ bytes");
}

/// An 8-letter funnel: one edge per correct leading byte of "FUZZFUZZ".
struct DeepFunnel {
    map: Vec<u8>,
}

impl Target for DeepFunnel {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        self.map = vec![0; 10];
        self.map[1] = 1;
        let depth = input.iter().zip(b"FUZZFUZZ").take_while(|(a, b)| a == b).count();
        for edge in 2..2 + depth {
            self.map[edge] = 1;
        }
        Ok(Outcome::Ok)
    }
}

impl CoverageTarget for DeepFunnel {
    fn coverage(&self) -> &[u8] {
        &self.map
    }
    fn edges(&self) -> usize {
        9
    }
}

#[test]
fn climbs_a_deep_funnel_in_far_fewer_runs() {
    // Measured with seed 1: ~418,000 runs picking parents uniformly with up
    // to 4 edits; ~26,000 favouring the newest entry with 1-2 edits.
    let out = scratch_dir("guided-deep");
    let mut cfg = config(&out, 150_000);
    cfg.max_len = 16;
    let stats = guided(&mut DeepFunnel { map: vec![0; 10] }, &cfg);
    assert_eq!(stats.edges_covered, 9, "still climbing after {} runs", stats.stats.execs);
}

/// Every run crashes by signal 6; edge 2 is never hit, so the run goes to
/// its iteration limit.
struct AlwaysCrashes {
    map: Vec<u8>,
}

impl Target for AlwaysCrashes {
    fn run(&mut self, _input: &[u8]) -> io::Result<Outcome> {
        self.map = vec![0, 1, 0];
        Ok(Outcome::Crash { report: "killed by signal 6\n".into() })
    }
}

impl CoverageTarget for AlwaysCrashes {
    fn coverage(&self) -> &[u8] {
        &self.map
    }
    fn edges(&self) -> usize {
        2
    }
}

#[test]
fn crashes_are_triaged() {
    let out = scratch_dir("guided-triage");
    let stats = guided(&mut AlwaysCrashes { map: vec![0; 3] }, &config(&out, 5));
    let bugs = stats.triage.bugs();
    assert_eq!(bugs.len(), 1);
    assert_eq!((bugs[0].bug_type.as_str(), bugs[0].count, bugs[0].first_run), ("signal-6", 5, 1));
}

#[test]
fn rerun_into_the_same_out_counts_the_same_unique_inputs() {
    // ISSUE-0007, guided: the same seed into the same out/ gives the same count.
    let out = scratch_dir("guided-rerun");
    let first = guided(&mut AlwaysCrashes { map: vec![0; 3] }, &config(&out, 20));
    let second = guided(&mut AlwaysCrashes { map: vec![0; 3] }, &config(&out, 20));
    assert!(first.stats.unique_crash_inputs > 1, "{:?}", first.stats);
    assert_eq!(second.stats.unique_crash_inputs, first.stats.unique_crash_inputs);
}

#[test]
fn on_run_sees_each_runs_input_and_coverage() {
    // The live map draws from these: each run's input, and the coverage map
    // that run produced (call 3 also hits edge 2; edge 3 is never hit, so the
    // run goes to its 5 iterations).
    let out = scratch_dir("guided-run-view");
    let mut target = Scripted::new(3, |call| if call == 3 { vec![1, 2] } else { vec![1] });
    let mut seen: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
    let mut record = |_: &GuidedStats, run: &RunView| seen.push((run.input.to_vec(), run.coverage.to_vec()));
    fuzz_guided(&mut target, &config(&out, 5), true, &mut record).unwrap();
    let inputs: Vec<Vec<u8>> = seen.iter().map(|(input, _)| input.clone()).collect();
    let maps: Vec<Vec<u8>> = seen.iter().map(|(_, map)| map.clone()).collect();
    assert_eq!(inputs, target.inputs);
    assert_eq!(maps, [vec![0, 1, 0, 0], vec![0, 1, 0, 0], vec![0, 1, 1, 0], vec![0, 1, 0, 0], vec![0, 1, 0, 0]]);
}


/// 64-bit FNV-1a, so the constant below does not depend on Rust's hasher.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| (hash ^ byte as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Edge 1 always, and one more for each length reached: 2, 4, 8 and 12
/// bytes. Edge 6 is never hit (`max_len` is 16), so only `iterations` stops
/// it. Records every input.
struct Lengths {
    map: Vec<u8>,
    inputs: Vec<Vec<u8>>,
}

impl Target for Lengths {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        self.inputs.push(input.to_vec());
        let len = input.len();
        self.map = vec![0, 1, (len >= 2) as u8, (len >= 4) as u8, (len >= 8) as u8, (len >= 12) as u8, 0];
        Ok(Outcome::Ok)
    }
}

impl CoverageTarget for Lengths {
    fn coverage(&self) -> &[u8] {
        &self.map
    }
    fn edges(&self) -> usize {
        6
    }
}

/// Taken from the loop before `--samples` existed: without samples, a run
/// must make exactly the same inputs. The corpus grows as longer inputs turn
/// up, so choosing a parent is part of what is checked. Pinned with
/// `deprioritize = false`, which must reproduce the pre-mechanism behavior
/// exactly (same rng draws, same inputs).
#[test]
fn without_samples_nothing_changes() {
    let out = scratch_dir("guided-unchanged");
    let mut target = Lengths { map: vec![0; 7], inputs: Vec::new() };
    let stats = fuzz_guided(&mut target, &config(&out, 1000), false, &mut |_, _| {}).unwrap();
    assert_eq!(stats.corpus_len, 3);
    let all: Vec<u8> = target.inputs.iter().flat_map(|input| [&input[..], b"|"].concat()).collect();
    assert_eq!(fnv1a(&all), 4822726290863993913, "the inputs changed");
}

fn with_samples(out: &Path, iterations: u64, samples: &[&[u8]]) -> Config {
    Config { samples: samples.iter().map(|sample| sample.to_vec()).collect(), ..config(out, iterations) }
}

#[test]
fn samples_run_first_in_order() {
    let out = scratch_dir("guided-samples-first");
    let mut target = Lengths { map: vec![0; 7], inputs: Vec::new() };
    guided(&mut target, &with_samples(&out, 10, &[b"bbbb", b"aa", b"c"]));
    assert_eq!(target.inputs[..3], [b"bbbb".to_vec(), b"aa".to_vec(), b"c".to_vec()]);
}

#[test]
fn a_sample_with_nothing_new_is_not_kept() {
    let out = scratch_dir("guided-samples-nothing-new");
    let mut target = Lengths { map: vec![0; 7], inputs: Vec::new() };
    let stats = guided(&mut target, &with_samples(&out, 3, &[b"xx", b"yy", b"xx"]));
    assert_eq!((stats.samples.run, stats.samples.kept), (3, 1));
    assert_eq!(corpus_files(&out), [b"xx".to_vec()]);
    assert_eq!(stats.corpus_len, 2, "the empty input and xx");
}

#[test]
fn a_crashing_sample_is_saved_but_not_kept() {
    let out = scratch_dir("guided-samples-crash");
    let stats = guided(&mut AlwaysCrashes { map: vec![0; 3] }, &with_samples(&out, 1, &[b"boom"]));
    assert_eq!((stats.samples.run, stats.samples.kept, stats.corpus_len), (1, 0, 1));
    assert_eq!(stats.crashes[0].input, b"boom");
    assert!(file_names(&out.join("crashes")).iter().any(|name| !name.ends_with(".txt")));
}

/// Edge 1 always, edge 2 for 2 bytes or more, edge 3 never (so covering
/// every edge cannot end the run); `hang` times out.
struct Hangs {
    map: Vec<u8>,
}

impl Target for Hangs {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        self.map = vec![0, 1, (input.len() >= 2) as u8, 0];
        Ok(if input == b"hang" { Outcome::Timeout } else { Outcome::Ok })
    }
}

impl CoverageTarget for Hangs {
    fn coverage(&self) -> &[u8] {
        &self.map
    }
    fn edges(&self) -> usize {
        3
    }
}

#[test]
fn a_sample_that_times_out_is_counted() {
    let out = scratch_dir("guided-samples-timeout");
    let stats = guided(&mut Hangs { map: vec![0; 4] }, &with_samples(&out, 2, &[b"hang", b"x"]));
    assert_eq!((stats.stats.timeouts, stats.samples.run), (1, 2));
}

#[test]
fn iterations_can_stop_it_among_the_samples() {
    let out = scratch_dir("guided-samples-iterations");
    let mut target = Lengths { map: vec![0; 7], inputs: Vec::new() };
    let stats = guided(&mut target, &with_samples(&out, 3, &[b"a", b"bb", b"ccc", b"dddd", b"eeeee"]));
    assert_eq!((stats.stats.execs, stats.samples.run), (3, 3));
}

#[test]
fn covering_every_edge_with_samples_ends_the_run() {
    let out = scratch_dir("guided-samples-every-edge");
    let stats = guided(&mut Length { map: vec![0; 3] }, &with_samples(&out, 1000, &[b"abc", b"d"]));
    assert_eq!((stats.stats.execs, stats.edges_covered), (1, 2));
}

/// Edge 1 always; 2 for over 8 `a`s, 3 for over 8 `b`s. With `find_c`, edge
/// 4 for an input with over 8 `a`s and a `c`, which mutation can make from a
/// sample of `a`s.
struct Majority {
    map: Vec<u8>,
    find_c: bool,
}

fn count(input: &[u8], byte: u8) -> usize {
    input.iter().filter(|&&b| b == byte).count()
}

impl Target for Majority {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        let (a, b) = (count(input, b'a') > 8, count(input, b'b') > 8);
        let c = self.find_c && a && input.contains(&b'c');
        self.map = vec![0, 1, a as u8, b as u8, c as u8, 0];
        Ok(Outcome::Ok)
    }
}

impl CoverageTarget for Majority {
    fn coverage(&self) -> &[u8] {
        &self.map
    }
    fn edges(&self) -> usize {
        5
    }
}

/// Each run's input, from a run of `Majority` on two samples: 16 `a`s and
/// 16 `b`s.
fn majority_inputs(name: &str, iterations: u64, find_c: bool) -> (GuidedStats, Vec<Vec<u8>>) {
    let out = scratch_dir(name);
    let cfg = with_samples(&out, iterations, &[&[b'a'; 16], &[b'b'; 16]]);
    let mut inputs = Vec::new();
    let mut target = Majority { map: vec![0; 6], find_c };
    let stats = fuzz_guided(&mut target, &cfg, true, &mut |_, run| inputs.push(run.input.to_vec())).unwrap();
    (stats, inputs)
}

/// The share of these inputs that pass `test`.
fn share(inputs: &[Vec<u8>], test: impl Fn(&[u8]) -> bool) -> f64 {
    inputs.iter().filter(|input| test(input)).count() as f64 / inputs.len() as f64
}

#[test]
fn entries_are_equally_likely_until_the_first_find() {
    // One run in ten is random, and a third of the rest goes to each of the
    // empty input and the two samples: 30% each. Today's rule would give
    // the newest sample 60%.
    let (stats, inputs) = majority_inputs("guided-samples-even", 3002, false);
    assert_eq!((stats.samples.kept, stats.corpus_len), (2, 3));
    let after = &inputs[2..];
    for byte in [b'a', b'b'] {
        let share = share(after, |input| count(input, byte) >= 12);
        assert!((0.25..0.35).contains(&share), "{}: {share:.3}", byte as char);
    }
}

#[test]
fn after_the_first_find_the_newest_gets_half() {
    // With four entries: 90% times (half + an eighth) is 56% of runs for
    // the newest, the one with a `c`.
    let (stats, inputs) = majority_inputs("guided-samples-newest", 30_000, true);
    let found = stats.edge_stats[4].first_run.expect("never found the c") as usize;
    let after = &inputs[found..(found + 3000).min(inputs.len())];
    assert!(after.len() >= 1000, "found too late: run {found}");
    let share = share(after, |input| count(input, b'a') >= 12 && input.contains(&b'c'));
    assert!(share > 0.45, "{share:.3}");
}

/// A crash-factory lineage beside a benign one, for proving the direct effect
/// of crash-lineage deprioritization (ISSUE-0013). Every run covers edge 1. A
/// one-byte `A` is a foothold (edge 2) whose every longer child re-finds one
/// known crash; a one-byte `B` is a foothold (edge 3) whose children never
/// crash. Edge 4 is unreachable, so the loop never stops early and spends the
/// whole budget, and no mutated input ever reaches a new edge, so selection
/// stays in the fallback the whole run — exactly the half the mechanism
/// reweights. Without deprioritization the fallback keeps picking the `A`
/// foothold and re-finding its crash; with it, `A`'s demerits suppress it.
struct Factory {
    map: [u8; 5],
}

const BOOM: &str = "ERROR: AddressSanitizer: heap-buffer-overflow\n    #0 0x1 in boom /x/factory.c:1:1\n";

impl Target for Factory {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        self.map = [0; 5];
        self.map[1] = 1; // every run covers edge 1
        match input.first() {
            Some(b'A') => {
                self.map[2] = 1; // the crash-factory foothold
                if input.len() >= 2 {
                    return Ok(Outcome::Crash { report: BOOM.into() });
                }
            }
            Some(b'B') => self.map[3] = 1, // the benign foothold, never crashes
            _ => {}
        }
        Ok(Outcome::Ok)
    }
}

impl CoverageTarget for Factory {
    fn coverage(&self) -> &[u8] {
        &self.map
    }
    fn edges(&self) -> usize {
        4 // edge 4 is never reached, so the loop runs the whole budget
    }
}

/// Total crash runs over `iters`, seeding the `A` (factory) and `B` (benign)
/// footholds so both are in the corpus from the start.
fn factory_crashes(seed: u64, iters: u64, deprioritize: bool) -> u64 {
    let out = scratch_dir(&format!("guided-factory-{deprioritize}-{seed}"));
    let samples = vec![vec![b'A'], vec![b'B']];
    let cfg = Config { seed, iterations: iters, duration: None, max_len: 16, out, samples, dict: Vec::new() };
    let mut target = Factory { map: [0; 5] };
    let guided = fuzz_guided(&mut target, &cfg, deprioritize, &mut |_, _| {}).unwrap();
    guided.stats.crashes
}

/// The direct effect of crash-lineage deprioritization (ISSUE-0013): a lineage
/// that keeps re-finding a known crash is mutated less, so the search wastes far
/// less of its budget re-finding that crash. The `Factory` model isolates the
/// mechanism (the crash factory is reached only through the demerit-weighted
/// fallback), so the effect is large and holds for every seed: the known crash
/// is re-found strictly fewer times with the mechanism on. It is never zero —
/// the weight floor and the random-input path keep the lineage reachable.
#[test]
fn deprioritizing_a_known_crash_wastes_less_budget_refinding_it() {
    const ITERS: u64 = 2000;
    for seed in 1..=5 {
        let off = factory_crashes(seed, ITERS, false);
        let on = factory_crashes(seed, ITERS, true);
        assert!(on < off, "seed {seed}: known-crash re-finds on={on} off={off}");
    }
}

/// A target that crashes on every input and reaches no edge, so the corpus
/// never grows past the initial empty entry: crashes arrive from the random and
/// sample paths (no parent) as well as the fallback.
struct AlwaysCrash {
    map: [u8; 1],
}

impl Target for AlwaysCrash {
    fn run(&mut self, _input: &[u8]) -> io::Result<Outcome> {
        Ok(Outcome::Crash { report: BOOM.into() })
    }
}

impl CoverageTarget for AlwaysCrash {
    fn coverage(&self) -> &[u8] {
        &self.map // all zero: no edge is ever covered
    }
    fn edges(&self) -> usize {
        1 // never covered, so the loop runs the whole budget
    }
}

// A random- or sample-sourced known crash has no parent, so no demerit is
// recorded: the run must complete without panicking or underflowing and still
// count its crashes. (Guards against blaming a nonexistent parent.)
#[test]
fn a_parentless_known_crash_blames_nobody() {
    let out = scratch_dir("guided-parentless");
    let cfg = Config { seed: 1, iterations: 500, duration: None, max_len: 16, out, samples: Vec::new(), dict: Vec::new() };
    let mut target = AlwaysCrash { map: [0] };
    let guided = fuzz_guided(&mut target, &cfg, true, &mut |_, _| {}).unwrap();
    assert!(guided.stats.crashes > 0, "expected crashes, got {}", guided.stats.crashes);
}

// The mechanism must not introduce nondeterminism: the same seed yields the
// identical result run to run.
#[test]
fn a_guided_run_is_deterministic_with_deprioritize_on() {
    let go = || {
        let out = scratch_dir("guided-determinism");
        let samples = vec![vec![b'A'], vec![b'B']];
        let cfg = Config { seed: 7, iterations: 1500, duration: None, max_len: 16, out, samples, dict: Vec::new() };
        let mut target = Factory { map: [0; 5] };
        let guided = fuzz_guided(&mut target, &cfg, true, &mut |_, _| {}).unwrap();
        (guided.stats.execs, guided.stats.crashes)
    };
    assert_eq!(go(), go(), "same seed with deprioritize on must be deterministic");
}
