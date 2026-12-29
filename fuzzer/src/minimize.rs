// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Crash minimization: shrink a crashing input to the smallest one that
//! still gives exactly the same crash.

use crate::bug_type::bug_type;
use crate::crash_store::{crash_name, store_crash};
use crate::fingerprint::{crash_key, fingerprint, CrashKey, Fingerprint};
use crate::guided::CrashRecord;
use crate::target::{CoverageTarget, Outcome};
use std::fs;
use std::io;
use std::path::Path;




/// The result of shrinking.
#[derive(Debug, Clone, PartialEq)]
pub struct Shrunk {
    pub input: Vec<u8>,
    /// How many smaller candidates were tried.
    pub tries: usize,
    /// True if `should_stop` ended it early; `input` is then the smallest
    /// accepted so far, not necessarily 1-minimal.
    pub stopped: bool,
}

/// Shrinks `input` by deleting blocks of bytes, halving the block size down
/// to single bytes, and keeping each deletion `same` accepts. Deterministic,
/// and 1-minimal unless stopped: it ends only after a full pass of
/// single-byte deletions removes nothing. `same(candidate)` answers "does
/// this still give the same crash?"; `input` itself is assumed to.
pub fn shrink(
    input: &[u8],
    same: &mut dyn FnMut(&[u8]) -> io::Result<bool>,
    should_stop: &dyn Fn() -> bool,
) -> io::Result<Shrunk> {
    let mut current = input.to_vec();
    let mut tries = 0;
    let mut block = (current.len() / 2).max(1);
    loop {
        let mut at = 0;
        let mut removed_any = false;
        while at < current.len() {
            if should_stop() {
                return Ok(Shrunk { input: current, tries, stopped: true });
            }
            let end = (at + block).min(current.len());
            let candidate = [&current[..at], &current[end..]].concat();
            tries += 1;
            if same(&candidate)? {
                current = candidate; // stay at `at`: new bytes slid into place
                removed_any = true;
            } else {
                at += block;
            }
        }
        if block == 1 && !removed_any {
            return Ok(Shrunk { input: current, tries, stopped: false });
        }
        block = (block / 2).max(1);
    }
}


/// What minimizing one crash came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Minimization {
    Minimized(Shrunk),
    /// Re-running the original did not give the same crash twice, with the
    /// original's bug type: nothing to minimize against.
    NotReproducible,
}

/// Minimizes one crash on `target`, which must report with
/// `symbolize=0` so fingerprints can be taken. The original `input` is run
/// twice first: it must crash the same way both times, with the bug type of
/// `original_report`. Then every smaller candidate must give that exact
/// fingerprint; anything else (no crash, a timeout, another crash) is not
/// the same crash. Nor is one that reaches all the edges of an `earlier`
/// stored input: that is the earlier bug, with the same stack.
pub fn minimize_crash(
    target: &mut dyn CoverageTarget,
    input: &[u8],
    original_report: &str,
    binary: &Path,
    earlier: &[Vec<usize>],
    should_stop: &dyn Fn() -> bool,
) -> io::Result<Minimization> {
    let first = crash_fingerprint(target, input, binary)?;
    let second = crash_fingerprint(target, input, binary)?;
    let reference = match (first, second) {
        (Some(a), Some(b)) if a == b && a.bug_type == bug_type(original_report) => a,
        _ => return Ok(Minimization::NotReproducible),
    };
    let mut same = |candidate: &[u8]| {
        if crash_fingerprint(target, candidate, binary)?.as_ref() != Some(&reference) {
            return Ok(false);
        }
        let edges = target.edges_hit();
        Ok(!earlier.iter().any(|bug| reaches_all(&edges, bug)))
    };
    Ok(Minimization::Minimized(shrink(input, &mut same, should_stop)?))
}

/// The fingerprint of the crash `input` gives, or `None` if it does not
/// crash (it finishes, or times out).
fn crash_fingerprint(target: &mut dyn CoverageTarget, input: &[u8], binary: &Path) -> io::Result<Option<Fingerprint>> {
    Ok(match target.run(input)? {
        Outcome::Crash { report } => Some(fingerprint(&report, binary)),
        Outcome::Ok | Outcome::Timeout | Outcome::OutOfMemory => None,
    })
}

/// True if `edges` has every one of `bug`'s edges. Both are in order.
fn reaches_all(edges: &[usize], bug: &[usize]) -> bool {
    bug.iter().all(|edge| edges.binary_search(edge).is_ok())
}

/// What happened to one distinct crash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// Shrunk to a 1-minimal input.
    Minimized,
    /// Ctrl-C mid-way: the smallest verified input so far.
    StoppedEarly,
    /// The original did not reproduce; kept as found.
    NotReproducible,
    /// Ctrl-C before it was reached; kept as found.
    NotMinimized,
}

/// One distinct crash as it is now stored.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub key: CrashKey,
    pub input: Vec<u8>,
    /// The length of the input it started from.
    pub original_len: usize,
    pub tries: usize,
    pub how: How,
}

/// What happened to one crash, for the progress line:
/// `heap-use-after-free  5 -> 4 bytes (7 tries)`.
pub fn describe(stored: &Stored) -> String {
    let (from, to, tries) = (stored.original_len, stored.input.len(), stored.tries);
    let what = match stored.how {
        How::Minimized => format!("{from} -> {to} bytes ({tries} tries)"),
        How::StoppedEarly => format!("{from} -> {to} bytes ({tries} tries, stopped)"),
        How::NotReproducible => "kept as found (not reproducible)".to_string(),
        How::NotMinimized => "kept as found (stopped)".to_string(),
    };
    format!("{}  {what}", stored.key.bug_type)
}

/// Minimizes this run's crashes: groups them by `crash_key` (bug type and
/// every stack), and for each group stores one input, minimized where it
/// can be, with the **original** report; then deletes the group's other
/// files this run wrote, if they are the same bug. They are if they reached
/// every edge the stored input does. Any that did not took another way to
/// the same stack, so they may be another bug (ISSUE-0011): the shortest of
/// them is minimized and stored too, and so on until none are left.
///
/// The stored pair is written before anything is deleted, so an error or
/// Ctrl-C part-way never loses a crash. `on_done` is called after each
/// stored input, for the progress line.
pub fn minimize_run(
    crash_dir: &Path,
    crashes: &[CrashRecord],
    target: &mut dyn CoverageTarget,
    binary: &Path,
    should_stop: &dyn Fn() -> bool,
    on_done: &mut dyn FnMut(&Stored),
) -> io::Result<Vec<Stored>> {
    // Group by full crash key, keeping the order the crashes were found.
    let mut groups: Vec<(CrashKey, Vec<&CrashRecord>)> = Vec::new();
    for crash in crashes {
        let key = crash_key(&crash.report);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, members)) => members.push(crash),
            None => groups.push((key, vec![crash])),
        }
    }

    let mut stored = Vec::new();
    for (key, mut left) in groups {
        // The edges of each input stored for this group so far.
        let mut earlier: Vec<Vec<usize>> = Vec::new();
        // The shortest input found; the first one on a tie.
        while let Some(start) = left.iter().copied().min_by_key(|crash| crash.input.len()) {
            let stopped = should_stop();
            let (input, tries, how) = if stopped {
                (start.input.clone(), 0, How::NotMinimized)
            } else {
                match minimize_crash(target, &start.input, &start.report, binary, &earlier, should_stop)? {
                    Minimization::Minimized(shrunk) => {
                        let how = if shrunk.stopped { How::StoppedEarly } else { How::Minimized };
                        (shrunk.input, shrunk.tries, how)
                    }
                    Minimization::NotReproducible => (start.input.clone(), 0, How::NotReproducible),
                }
            };

            // Write first, then delete: a crash is never without a stored file.
            store_crash(crash_dir, &input, &start.report)?;
            let kept = crash_name(&input);
            let done = Stored { key: key.clone(), input, original_len: start.input.len(), tries, how };
            on_done(&done);
            stored.push(done);
            if stopped {
                break; // the others may be other bugs: they stay as found
            }

            // Without a crash to compare with, the others count as the same.
            let edges = match how {
                How::NotReproducible => Vec::new(),
                _ => {
                    target.run(&stored[stored.len() - 1].input)?;
                    target.edges_hit()
                }
            };
            let (same, others): (Vec<_>, Vec<_>) = left
                .into_iter()
                .partition(|crash| std::ptr::eq(*crash, start) || reaches_all(&crash.edges, &edges));
            for crash in same.iter().filter(|crash| crash.wrote_file) {
                let name = crash_name(&crash.input);
                if name != kept {
                    remove_if_there(&crash_dir.join(format!("{name}.txt")))?;
                    remove_if_there(&crash_dir.join(&name))?;
                }
            }
            left = others;
            earlier.push(edges);
        }
    }
    Ok(stored)
}

/// Deletes a file; one that is already gone is fine.
fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}


