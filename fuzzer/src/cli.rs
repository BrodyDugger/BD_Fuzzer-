// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

use std::path::PathBuf;
use std::time::Duration;

pub const USAGE: &str = "usage: dumbfuzz [options] -- <program> [args...]   (@@ in args = input file)
  --guided         coverage-guided: the program must be built with the
                   dumbfuzz runtime; stops once every edge is covered
  --live           with --guided, in a terminal: draw the branch tree as it
                   grows, with the latest input on each branch
  --iterations N   stop after N runs (default 10000; no limit with --guided)
  --duration SECS  also stop after SECS seconds
  --seed N         random seed (default: from the clock)
  --max-len N      longest input generated (default 64)
  --timeout-ms N   per-run time limit (default 3000)
  --rss-limit-mb N per-run memory limit in MB, 0 = off (default 2048)
  --out DIR        crashes and summary.json go here (default out)
  --samples DIR    with --guided: run each file in DIR first, and keep the
                   ones that reach new code
  --dict FILE      with --guided: a token dictionary (AFL format) to mutate
                   with; also turns on corpus splicing";

/// The command line, parsed. `seed` is `None` when not given; `main` then
/// takes one from the clock, so parsing stays deterministic.
#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    pub guided: bool,
    pub live: bool,
    /// `None` when not given: `main` picks the mode's default.
    pub iterations: Option<u64>,
    pub duration: Option<Duration>,
    pub seed: Option<u64>,
    pub max_len: usize,
    pub timeout: Duration,
    /// Per-run memory limit in MB; `0` turns it off (ISSUE-0012).
    pub rss_limit_mb: u64,
    pub out: PathBuf,
    /// `--samples DIR`: the folder of inputs a guided run starts from.
    pub samples: Option<PathBuf>,
    /// `--dict FILE`: the token dictionary that turns on structure-aware
    /// mutation (token ops + splicing). `None` leaves guided mode as today.
    pub dict: Option<PathBuf>,
    /// The target program and its arguments: everything after `--`.
    pub command: Vec<String>,
}


/// Parses the arguments after the program name. `Err` is a message for the user.
pub fn parse(args: &[String]) -> Result<Options, String> {
    let split = args
        .iter()
        .position(|arg| arg == "--")
        .ok_or("missing `--` before the target program")?;
    let (flags, command) = (&args[..split], &args[split + 1..]);
    if command.is_empty() {
        return Err("no target program after `--`".to_string());
    }

    let mut opts = Options {
        guided: false,
        live: false,
        iterations: None,
        duration: None,
        seed: None,
        max_len: 64,
        // Generous: an ASan crash report alone takes ~400 ms here, and a
        // crash that runs past the limit is counted as a timeout (ISSUE-0003).
        timeout: Duration::from_millis(3000),
        rss_limit_mb: 2048,
        out: PathBuf::from("out"),
        samples: None,
        dict: None,
        command: command.to_vec(),
    };
    let mut flags = flags.iter();
    while let Some(flag) = flags.next() {
        // The two flags without a value.
        if flag == "--guided" {
            opts.guided = true;
            continue;
        }
        if flag == "--live" {
            opts.live = true;
            continue;
        }
        let value = flags.next().ok_or(format!("{flag} needs a value"))?;
        match flag.as_str() {
            "--iterations" => opts.iterations = Some(number(flag, value)?),
            "--duration" => opts.duration = Some(Duration::from_secs(number(flag, value)?)),
            "--seed" => opts.seed = Some(number(flag, value)?),
            "--max-len" => opts.max_len = number(flag, value)?,
            "--timeout-ms" => opts.timeout = Duration::from_millis(number(flag, value)?),
            "--rss-limit-mb" => opts.rss_limit_mb = number(flag, value)?,
            "--out" => opts.out = PathBuf::from(value),
            "--samples" => opts.samples = Some(PathBuf::from(value)),
            "--dict" => opts.dict = Some(PathBuf::from(value)),
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    if opts.live && !opts.guided {
        return Err("--live needs --guided: only a guided run has coverage to draw".to_string());
    }
    if opts.samples.is_some() && !opts.guided {
        return Err("--samples needs --guided: samples start the corpus".to_string());
    }
    if opts.dict.is_some() && !opts.guided {
        return Err("--dict needs --guided: only guided mode mutates".to_string());
    }
    Ok(opts)
}




/// Parses a flag's value as a whole, non-negative number.
fn number<T: std::str::FromStr>(flag: &str, value: &str) -> Result<T, String> {
    value.parse().map_err(|_| format!("{flag}: `{value}` is not a whole number"))
}
