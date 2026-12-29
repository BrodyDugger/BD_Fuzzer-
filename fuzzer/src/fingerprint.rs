// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! What makes two crashes "the same crash": the bug type and every stack in
//! the ASan report (crash, freed-by, allocated-by), frame for frame. Only
//! what differs on every run (process ids, addresses) is left out.

use crate::bug_type::bug_type;
use std::path::Path;

/// A crash from an unsymbolized report (`ASAN_OPTIONS=symbolize=0`): each
/// stack as the offsets of its frames inside the target binary. Fast to
/// get, and exact: offsets in the binary are the same on every run.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Fingerprint {
    pub bug_type: String,
    pub stacks: Vec<Vec<u64>>,
}

/// A crash from a symbolized report: each stack as (function, file, line)
/// of its frames in the target's own source.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CrashKey {
    pub bug_type: String,
    pub stacks: Vec<Vec<(String, String, u32)>>,
}

/// The fingerprint of an unsymbolized report. Frames in other modules
/// (libc) are left out; frames in `binary` are kept, ASan's own included,
/// since it is linked into the target.
pub fn fingerprint(report: &str, binary: &Path) -> Fingerprint {
    let name = binary.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let stacks = stacks(report)
        .iter()
        .map(|frames| {
            frames
                .iter()
                .filter_map(|frame| {
                    // "#1 0x630bdb94fc61  (/path/toy-cov+0x116c61) (BuildId: …)"
                    let inside = frame.split_once('(')?.1.split_once(')')?.0;
                    let (module, hex) = inside.rsplit_once("+0x")?;
                    let module_name = Path::new(module).file_name()?.to_str()?;
                    (module_name == name).then(|| u64::from_str_radix(hex, 16).ok()).flatten()
                })
                .collect()
        })
        .collect();
    Fingerprint { bug_type: bug_type(report), stacks }
}

/// The key of a symbolized report: frames whose place is `<file>.c:<line>`
/// (not the dumbfuzz runtime), as triage reads them.
pub fn crash_key(report: &str) -> CrashKey {
    let stacks = stacks(report)
        .iter()
        .map(|frames| {
            frames
                .iter()
                .filter_map(|frame| {
                    // "#1 0x58f866277c61 in parse /path/toy.c:25:13"
                    let mut words = frame.split_whitespace();
                    words.find(|&word| word == "in")?;
                    let function = words.next()?;
                    let mut parts = words.next()?.split(':');
                    let file = parts.next()?;
                    let line = parts.next()?.parse().ok()?;
                    (file.ends_with(".c") && !file.ends_with("cov_runtime.c"))
                        .then(|| (function.to_string(), file.to_string(), line))
                })
                .collect()
        })
        .collect();
    CrashKey { bug_type: bug_type(report), stacks }
}

/// The report's stack-frame lines, one list per stack; a stack starts at
/// each `#0` frame.
fn stacks(report: &str) -> Vec<Vec<&str>> {
    let mut stacks: Vec<Vec<&str>> = Vec::new();
    for line in report.lines() {
        let frame = line.trim_start();
        let Some(number) = frame.strip_prefix('#').and_then(|rest| rest.split_whitespace().next()) else {
            continue;
        };
        if number.parse::<u32>().is_err() {
            continue;
        }
        if number == "0" || stacks.is_empty() {
            stacks.push(Vec::new());
        }
        stacks.last_mut().expect("a stack was started").push(frame);
    }
    stacks
}
