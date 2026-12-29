// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

use crate::target::{Outcome, Target};
use std::io::{self, Read, Write};
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};


pub(crate) const ASAN_MARKER: &str = "ERROR: AddressSanitizer";

/// Runs the target as a fresh process for each input, input on stdin.
/// Numbers input files, so two targets in one fuzzer never share one.
static NEXT_INPUT_FILE: AtomicUsize = AtomicUsize::new(0);

/// Runs the target as a fresh process for each input. The input goes on
/// stdin, or, if an argument is `@@`, into a file whose path replaces it.
pub struct ProcessTarget {
    command: Vec<String>,
    timeout: Duration,
    /// Per-run resident-memory limit in bytes; `None` means no limit.
    rss_limit: Option<u64>,
    /// Where each input is written when an argument is `@@`; `None` means stdin.
    input_file: Option<PathBuf>,
}




impl ProcessTarget {
    /// `command[0]` is the program; the rest are its arguments. `rss_limit`
    /// is the per-run resident-memory cap in bytes, or `None` for no cap.
    pub fn new(command: Vec<String>, timeout: Duration, rss_limit: Option<u64>) -> ProcessTarget {
        assert!(!command.is_empty(), "command must name a program");
        let input_file = command[1..].iter().any(|arg| arg == "@@").then(|| {
            let n = NEXT_INPUT_FILE.fetch_add(1, Ordering::Relaxed);
            std::env::temp_dir().join(format!("dumbfuzz-{}-{n}.input", std::process::id()))
        });
        ProcessTarget { command, timeout, rss_limit, input_file }
    }
}


impl Target for ProcessTarget {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        let mut command = Command::new(&self.command[0]);
        match &self.input_file {
            Some(path) => {
                // One file, rewritten every run; stdin gets nothing.
                fs::write(path, input)?;
                for arg in &self.command[1..] {
                    if arg == "@@" {
                        command.arg(path);
                    } else {
                        command.arg(arg);
                    }
                }
                command.stdin(Stdio::null());
            }
            None => {
                command.args(&self.command[1..]).stdin(Stdio::piped());
            }
        }
        let mut child = command.stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;

        // Write stdin and read stderr on their own threads. Either pipe can
        // fill (about 64 KiB) and block, and a blocked fuzzer cannot enforce
        // the timeout.
        let writer = child.stdin.take().map(|mut stdin| {
            let input = input.to_vec();
            thread::spawn(move || {
                // Ignored: a target may exit, or be killed, before reading it all.
                let _ = stdin.write_all(&input);
            })
        });
        let mut stderr = child.stderr.take().expect("stderr was piped");
        let reader = thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf);
            buf
        });

        let deadline = Instant::now() + self.timeout;
        let mut out_of_memory = false;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break Some(status);
            }
            // Memory before the clock: a run that is both over its cap and past
            // the deadline is reported as out of memory, the more specific cause.
            if let Some(limit) = self.rss_limit {
                if resident_bytes(child.id()).is_some_and(|rss| rss > limit) {
                    let _ = child.kill();
                    child.wait()?;
                    out_of_memory = true;
                    break None;
                }
            }
            if Instant::now() >= deadline {
                let _ = child.kill(); // may have exited just now; reap it either way
                child.wait()?;
                break None;
            }
            thread::sleep(Duration::from_millis(1));
        };
        if let Some(writer) = writer {
            let _ = writer.join();
        }
        let stderr = reader.join().expect("stderr reader panicked");
        let stderr = String::from_utf8_lossy(&stderr).into_owned();

        Ok(match status {
            None if out_of_memory => Outcome::OutOfMemory,
            None => Outcome::Timeout,
            Some(status) => classify(status.signal(), stderr),
        })
    }
}

/// The resident set size of process `pid` in bytes, read from
/// `/proc/<pid>/status` (`VmRSS`), or `None` if it cannot be read — the
/// process may have exited between the check and the read.
pub(crate) fn resident_bytes(pid: u32) -> Option<u64> {
    let status = fs::read_to_string(format!("/proc/{pid}/status")).ok()?;
    let line = status.lines().find_map(|line| line.strip_prefix("VmRSS:"))?;
    // "VmRSS:\t  1234 kB" -> the number, in kibibytes.
    let kib: u64 = line.split_whitespace().next()?.parse().ok()?;
    Some(kib * 1024)
}

/// The crash rule for a run that finished: an ASan report, or death by a
/// signal, is a Crash; any exit code otherwise is Ok. Shared with
/// `ForkserverTarget` so both targets judge runs the same way.
pub(crate) fn classify(signal: Option<i32>, report: String) -> Outcome {
    if report.contains(ASAN_MARKER) {
        Outcome::Crash { report }
    } else if let Some(sig) = signal {
        Outcome::Crash { report: format!("killed by signal {sig}\n{report}") }
    } else {
        Outcome::Ok
    }
}

impl Drop for ProcessTarget {
    fn drop(&mut self) {
        if let Some(path) = &self.input_file {
            // Ignored: the file does not exist if run() was never called.
            let _ = fs::remove_file(path);
        }
    }
}
