// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
use crate::bug_type::bug_type;
use crate::fingerprint::{crash_key, CrashKey};
use crate::minimize::Stored;

/// One distinct bug: every crash with the same bug type and crash location.
#[derive(Debug, Clone, PartialEq)]
pub struct Bug {
    pub bug_type: String,
    /// Source file (as the report gives it) and line; `None` without an ASan
    /// stack trace, as for a crash by signal alone.
    pub location: Option<(String, u32)>,
    /// The function that location is in.
    pub function: Option<String>,
    pub count: u64,
    /// The run that first hit it (1-based).
    pub first_run: u64,
    /// The shortest input that hit it; the first one found on a tie.
    pub shortest: Vec<u8>,
    /// The length `shortest` was minimized from; `None` if it is as found.
    pub minimized_from: Option<usize>,
    /// The other inputs stored for it, shortest first: other ways to the same
    /// line, and perhaps bugs of their own.
    pub others: Vec<Vec<u8>>,
}

/// Groups crashes into distinct bugs.
#[derive(Debug, Clone, Default)]
pub struct Triage {
    bugs: Vec<Bug>,
}

impl Triage {
    /// Returns `true` the first time a bug (same type and crash location) is
    /// seen, `false` for every later crash of that same bug.
    pub fn add(&mut self, run: u64, input: &[u8], report: &str) -> bool {
        let bug_type = bug_type(report);
        let location = crash_location(report);
        match self.bugs.iter_mut().find(|bug| bug.bug_type == bug_type && bug.location == location) {
            Some(bug) => {
                bug.count += 1;
                if input.len() < bug.shortest.len() {
                    bug.shortest = input.to_vec();
                }
                false
            }
            None => {
                self.bugs.push(Bug {
                    bug_type,
                    location,
                    function: first_frame(&crash_key(report)).map(|(function, _, _)| function.clone()),
                    count: 1,
                    first_run: run,
                    shortest: input.to_vec(),
                    minimized_from: None,
                    others: Vec::new(),
                });
                true
            }
        }
    }

    /// Makes each bug's example input the smallest one stored for it, and
    /// lists the rest as `others`. One bug can have several stored crashes
    /// (the same line, by other stacks or edges); they are matched by bug
    /// type and crash location.
    pub fn use_stored(&mut self, stored: &[Stored]) {
        for bug in &mut self.bugs {
            let mut crashes: Vec<&Stored> = stored
                .iter()
                .filter(|crash| crash.key.bug_type == bug.bug_type && location_of(&crash.key) == bug.location)
                .collect();
            crashes.sort_by_key(|crash| crash.input.len());
            if let Some((smallest, others)) = crashes.split_first() {
                bug.shortest = smallest.input.clone();
                bug.minimized_from = (smallest.input.len() < smallest.original_len).then_some(smallest.original_len);
                bug.others = others.iter().map(|crash| crash.input.clone()).collect();
            }
        }
    }

    /// The distinct bugs, in the order they were first found.
    pub fn bugs(&self) -> &[Bug] {
        &self.bugs
    }
}

/// Where the crash happened in the target's own code: the file and line of
/// the first stack frame in a `.c` file other than the dumbfuzz runtime.
/// ASan's own frames (such as `__asan_memcpy`) name no `.c` file, so they
/// are skipped. A frame looks like:
/// `    #1 0x58f866277c61 in parse /path/to/toy.c:25:13`
pub fn crash_location(report: &str) -> Option<(String, u32)> {
    report
        .lines()
        .filter(|line| line.trim_start().starts_with('#'))
        .filter_map(|frame| frame.split_whitespace().last())
        .find_map(|place| {
            let mut parts = place.split(':');
            let file = parts.next()?;
            let line = parts.next()?.parse().ok()?;
            (file.ends_with(".c") && !file.ends_with("cov_runtime.c")).then(|| (file.to_string(), line))
        })
}

/// The same location as `crash_location`, from a crash's key.
fn location_of(key: &CrashKey) -> Option<(String, u32)> {
    first_frame(key).map(|(_, file, line)| (file.clone(), *line))
}

/// Where a crash happened: its first (function, file, line) in the target's
/// own code.
fn first_frame(key: &CrashKey) -> Option<&(String, String, u32)> {
    key.stacks.iter().flatten().next()
}
