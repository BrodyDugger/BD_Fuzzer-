// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

use dumbfuzz::cli::{self, Options, USAGE};
use dumbfuzz::dict;
use dumbfuzz::forkserver::ForkserverTarget;
use dumbfuzz::fuzz::{fuzz, Config, Stats};
use dumbfuzz::guided::{fuzz_guided, GuidedStats, RunView};
use dumbfuzz::live::{LiveView, TerminalGuard, CLEAR};
use dumbfuzz::minimize::{describe, minimize_run, Stored};
use dumbfuzz::process::ProcessTarget;
use dumbfuzz::report::{write_report, Header};
use dumbfuzz::samples;
use dumbfuzz::stop;
use dumbfuzz::summary::{write_guided_summary, write_summary};
use dumbfuzz::target::{Outcome, Target};
use dumbfuzz::view::View;
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};



/// Dumb mode's run limit when `--iterations` is not given. Guided mode has
/// none: it stops by itself once every edge is covered.
const DEFAULT_ITERATIONS: u64 = 10000;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = match cli::parse(&args) {
        Ok(opts) => opts,
        Err(message) => {
            eprintln!("dumbfuzz: {message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let seed = opts.seed.unwrap_or_else(clock_seed);
    eprintln!("dumbfuzz: seed {seed}");

    // Fail now, not after a long run, if the results cannot be saved.
    if let Err(err) = std::fs::create_dir_all(&opts.out) {
        eprintln!("dumbfuzz: cannot create {}: {err}", opts.out.display());
        return ExitCode::from(1);
    }

    // Before the target starts: a bad folder is a mistake to fix, not a run.
    let samples = match &opts.samples {
        Some(dir) => match samples::load(dir, opts.max_len) {
            Ok(samples) => samples,
            Err(message) => {
                eprintln!("dumbfuzz: {message}");
                return ExitCode::from(1);
            }
        },
        None => Vec::new(),
    };
    let dict = match &opts.dict {
        Some(file) => match dict::load(file) {
            Ok(dict) => dict,
            Err(message) => {
                eprintln!("dumbfuzz: {message}");
                return ExitCode::from(1);
            }
        },
        None => Vec::new(),
    };

    let default_iterations = if opts.guided { u64::MAX } else { DEFAULT_ITERATIONS };
    let cfg = Config {
        seed,
        iterations: opts.iterations.unwrap_or(default_iterations),
        duration: opts.duration,
        max_len: opts.max_len,
        out: opts.out.clone(),
        samples,
        dict,
    };
    let result = if opts.guided { run_guided(&opts, &cfg) } else { run_dumb(&opts, &cfg) };
    match result {
        Ok(stats) => {
            eprintln!(
                "dumbfuzz: done: {} runs, {} crashes ({} unique), {} timeouts; see {}",
                stats.execs,
                stats.crashes,
                stats.unique_crash_inputs,
                stats.timeouts,
                opts.out.join("summary.json").display()
            );
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("dumbfuzz: {}: {err}", opts.command[0]);
            ExitCode::from(1)
        }
    }
}

/// The per-run memory cap in bytes, or `None` when `--rss-limit-mb` is 0.
fn rss_limit_bytes(opts: &Options) -> Option<u64> {
    (opts.rss_limit_mb != 0).then(|| opts.rss_limit_mb * 1024 * 1024)
}

/// Random inputs, a new process for each.
fn run_dumb(opts: &Options, cfg: &Config) -> io::Result<Stats> {
    let mut target =
        Progress::new(ProcessTarget::new(opts.command.clone(), opts.timeout, rss_limit_bytes(opts)));
    let stats = fuzz(&mut target, cfg)?;
    write_summary(&opts.out, cfg.seed, &opts.command, &stats)?;
    Ok(stats)
}

/// Coverage-guided, through the forkserver: with the live map when asked
/// for and stderr is a terminal, otherwise with the status line.
fn run_guided(opts: &Options, cfg: &Config) -> io::Result<Stats> {
    stop::install();
    let mut target = ForkserverTarget::start(opts.command.clone(), opts.timeout, rss_limit_bytes(opts))?;
    let live = opts.live && io::stderr().is_terminal();
    if opts.live && !live {
        eprintln!("dumbfuzz: --live needs a terminal; showing status lines");
    }
    let report_error = |err: io::Error| io::Error::new(err.kind(), format!("report: {err}"));
    // Drawing live needs the view before the first run; otherwise it is
    // worked out after the summary, as before.
    let view = if live {
        Some(View::load(Path::new(&opts.command[0]), target.guard_offsets()).map_err(report_error)?)
    } else {
        None
    };
    let mut guided = match &view {
        Some(view) => fuzz_live(&mut target, cfg, view)?,
        None => fuzz_with_status_line(&mut target, cfg)?,
    };
    // If minimizing fails, the run's results are still saved, with every
    // crash still stored; the error is returned at the end.
    let minimized = minimize_crashes(opts, &guided).map(|stored| guided.triage.use_stored(&stored));
    // The summary first: if the report fails, the run's results are saved.
    write_guided_summary(&opts.out, cfg.seed, &opts.command, &guided, opts.samples.as_deref())?;
    eprintln!("dumbfuzz: edges {}/{} covered, corpus {}", guided.edges_covered, guided.edges_total, guided.corpus_len);
    let header = Header {
        seed: cfg.seed,
        command: opts.command.clone(),
        runs: guided.stats.execs,
        secs: guided.stats.elapsed.as_secs_f64(),
        edges_covered: guided.edges_covered,
        edges_total: guided.edges_total,
    };
    match view {
        Some(view) => write_report(&opts.out, &header, &view, &guided),
        None => View::load(Path::new(&opts.command[0]), target.guard_offsets())
            .and_then(|view| write_report(&opts.out, &header, &view, &guided)),
    }
    .map_err(report_error)?;
    eprintln!("dumbfuzz: report: {}", opts.out.join("report.html").display());
    minimized.map_err(|err| io::Error::new(err.kind(), format!("minimizing: {err}")))?;
    Ok(guided.stats)
}

/// Shrinks this run's crashes and replaces their files in `out/crashes`. Uses
/// a forkserver of its own whose reports are not symbolized, which is much
/// faster. Ctrl-C ends it early, keeping what it has so far.
fn minimize_crashes(opts: &Options, guided: &GuidedStats) -> io::Result<Vec<Stored>> {
    if guided.crashes.is_empty() {
        return Ok(Vec::new());
    }
    // The run itself may have been ended by a Ctrl-C: the next one is for this.
    stop::rearm();
    let count = guided.crashes.len();
    eprintln!("dumbfuzz: minimizing {count} crashing input{}...", if count == 1 { "" } else { "s" });
    let mut target =
        ForkserverTarget::start_with(opts.command.clone(), opts.timeout, "symbolize=0", rss_limit_bytes(opts))?;
    minimize_run(
        &opts.out.join("crashes"),
        &guided.crashes,
        &mut target,
        Path::new(&opts.command[0]),
        &stop::requested,
        &mut |stored| eprintln!("dumbfuzz:   {}", describe(stored)),
    )
}

/// A guided run with the once-a-second status line.
fn fuzz_with_status_line(target: &mut ForkserverTarget, cfg: &Config) -> io::Result<GuidedStats> {
    let start = Instant::now();
    let mut last_print = start;
    let mut status_line = |guided: &GuidedStats, _: &RunView| {
        // Once, right after the last sample.
        let samples = &guided.samples;
        if samples.run > 0 && samples.run == cfg.samples.len() as u64 && guided.stats.execs == samples.run {
            eprintln!("dumbfuzz: samples: {} run, {} kept", samples.run, samples.kept);
        }
        if last_print.elapsed() >= Duration::from_secs(1) {
            last_print = Instant::now();
            let rate = guided.stats.execs as f64 / start.elapsed().as_secs_f64();
            eprintln!(
                "dumbfuzz: {} runs, {rate:.0}/sec, edges {}/{}, corpus {}, {} crashes",
                guided.stats.execs, guided.edges_covered, guided.edges_total, guided.corpus_len, guided.stats.crashes
            );
        }
    };
    fuzz_guided(target, cfg, true, &mut status_line)
}

/// A guided run drawing the live view on stderr. The guard restores the
/// terminal however this returns.
fn fuzz_live(target: &mut ForkserverTarget, cfg: &Config, view: &View) -> io::Result<GuidedStats> {
    let start = Instant::now();
    let mut live = LiveView::new(view, cfg.seed);
    let mut guard = TerminalGuard::new(io::stderr())?;
    let guided = {
        let mut draw = |guided: &GuidedStats, run: &RunView| {
            let now = Instant::now();
            live.update(guided, run, now);
            if live.should_draw(now) {
                // Ignored: a frame that fails to draw must not stop the run.
                let _ = write!(guard.out(), "{CLEAR}{}", live.frame(guided, now, start.elapsed()));
                let _ = guard.out().flush();
            }
        };
        fuzz_guided(target, cfg, true, &mut draw)?
    };
    let _ = write!(guard.out(), "{CLEAR}{}", live.frame(&guided, Instant::now(), start.elapsed()));
    drop(guard); // cursor back before the closing lines
    eprintln!();
    Ok(guided)
}



/// A seed for when none is given: different on every run, and printed so
/// the run can be replayed.
fn clock_seed() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    now.as_nanos() as u64
}

/// Wraps a target and prints a status line to stderr at most once a second.
/// Keeping it here leaves the fuzz loop free of printing.
struct Progress<T> {
    inner: T,
    start: Instant,
    last_print: Instant,
    runs: u64,
    crashes: u64,
    timeouts: u64,
    oom: u64,
}

impl<T: Target> Progress<T> {
    fn new(inner: T) -> Progress<T> {
        let now = Instant::now();
        Progress { inner, start: now, last_print: now, runs: 0, crashes: 0, timeouts: 0, oom: 0 }
    }
}

impl<T: Target> Target for Progress<T> {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        let outcome = self.inner.run(input)?;
        self.runs += 1;
        match outcome {
            Outcome::Crash { .. } => self.crashes += 1,
            Outcome::Timeout => self.timeouts += 1,
            Outcome::OutOfMemory => self.oom += 1,
            Outcome::Ok => {}
        }
        if self.last_print.elapsed() >= Duration::from_secs(1) {
            self.last_print = Instant::now();
            let rate = self.runs as f64 / self.start.elapsed().as_secs_f64();
            eprintln!(
                "dumbfuzz: {} runs, {rate:.0}/sec, {} crashes, {} timeouts, {} oom",
                self.runs, self.crashes, self.timeouts, self.oom
            );
        }
        Ok(outcome)
    }
}

