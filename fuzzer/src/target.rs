// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

use std::io;

/// What one run of the target did.
///
/// Holds no process details (no exit status, no pid), so a later
/// in-process target can return it too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Finished with no sanitizer report and no fatal signal, whatever the exit code.
    Ok,
    /// A sanitizer reported an error, or the target died from a signal.
    Crash { report: String },
    /// Still running at the deadline; it was killed.
    Timeout,
    /// Passed the per-run memory limit; it was killed. Like a timeout, this
    /// is not a crash: it is not fingerprinted, stored, or triaged.
    OutOfMemory,
}

/// Something the fuzzer can run an input against.
///
/// `&mut self` so implementations can keep state between runs (a
/// forkserver, an in-process harness). `Err` means the target could not
/// be run at all, which stops the fuzzer.
pub trait Target {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome>;
}

/// A target that also reports which edges (coverage guards) the last run hit.
pub trait CoverageTarget: Target {
    /// The coverage map after the last `run`: index `g` is nonzero if guard
    /// `g` ran. Length `edges() + 1`; index 0 is unused.
    fn coverage(&self) -> &[u8];
    /// The number of guards in the target (N).
    fn edges(&self) -> usize;
    /// The guards the last run hit, in order.
    fn edges_hit(&self) -> Vec<usize> {
        self.coverage().iter().enumerate().skip(1).filter(|&(_, &hit)| hit > 0).map(|(guard, _)| guard).collect()
    }
}
