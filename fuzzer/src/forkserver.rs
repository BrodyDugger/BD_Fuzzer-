// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

use crate::process::{classify, resident_bytes};
use crate::shm::CoverageMap;
use crate::symbolize::Symbolizer;
use crate::target::{CoverageTarget, Outcome, Target};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};


// Must match targets/runtime/cov_runtime.c.
const CONTROL_FD: RawFd = 198;
const STATUS_FD: RawFd = 199;
/// The least time the target gets to start the forkserver, whatever the
/// per-run timeout. Startup (ASan, the guard table) is slower than a forked
/// run, and slower still on a busy machine.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(5);

/// Numbers working directories, so two targets in one fuzzer never share one.
static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

/// Runs a target built with the dumbfuzz runtime: started once, then forked
/// for each input, so ASan's startup is paid once instead of every run.
pub struct ForkserverTarget {
    server: Child,
    control: File,
    status: File,
    map: CoverageMap,
    input: File,
    dir: PathBuf,
    /// Each guard's offset in the binary, from the guard table; index g-1
    /// is guard g. Its length is the number of edges.
    guard_offsets: Vec<u64>,
    timeout: Duration,
    /// Per-run resident-memory limit in bytes; `None` means no limit.
    rss_limit: Option<u64>,
    /// Fills in the names in reports; `None` leaves them as ASan wrote them.
    symbolizer: Option<Symbolizer>,
}


impl ForkserverTarget {
    /// Starts `command` (`@@` = the input file) and waits for the forkserver's
    /// hello. `Err` if it cannot start, or never says hello within
    /// `STARTUP_TIMEOUT` (or `timeout`, if longer), for example because it was
    /// not built with the runtime. `timeout` is the limit for each run;
    /// `rss_limit` is the per-run resident-memory cap in bytes, or `None` for
    /// no cap. Crash reports have function names and lines, like ASan's own.
    pub fn start(command: Vec<String>, timeout: Duration, rss_limit: Option<u64>) -> io::Result<ForkserverTarget> {
        // ASan would look up the names again for every crash.
        let mut target = ForkserverTarget::start_with(command, timeout, "symbolize=0", rss_limit)?;
        target.symbolizer = Some(Symbolizer::default());
        Ok(target)
    }

    /// Like `start`, with `asan_options` (for example `symbolize=0`) added to
    /// the target's `ASAN_OPTIONS` and reports left exactly as ASan wrote them.
    pub fn start_with(
        command: Vec<String>,
        timeout: Duration,
        asan_options: &str,
        rss_limit: Option<u64>,
    ) -> io::Result<ForkserverTarget> {
        assert!(!command.is_empty(), "command must name a program");
        let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("dumbfuzz-fs-{}-{n}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let input_path = dir.join("input");
        let input = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&input_path)?;
        let map = CoverageMap::new()?;

        let (control_read, control_write) = pipe()?;
        let (status_read, status_write) = pipe()?;
        let (control_fd, status_fd) = (control_read.as_raw_fd(), status_write.as_raw_fd());

        let args = command[1..].iter().map(|arg| {
            if arg == "@@" { input_path.as_os_str().to_owned() } else { arg.into() }
        });
        let mut cmd = Command::new(&command[0]);
        cmd.args(args)
            .env("DUMBFUZZ_SHM_ID", map.id().to_string())
            .env("DUMBFUZZ_GUARDS", dir.join("guards"))
            .env("ASAN_OPTIONS", asan_options_for(&dir, asan_options))
            .stdin(Stdio::from(input.try_clone()?))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            // Its own process group: a terminal's Ctrl-C goes to dumbfuzz,
            // which stops cleanly, not to the server and the run in progress.
            .process_group(0);
        // SAFETY: only dup2 between fork and exec, which is async-signal-safe.
        // dup2 clears close-on-exec on the new descriptors, so only these two
        // pipe ends reach the target.
        unsafe {
            cmd.pre_exec(move || {
                if libc::dup2(control_fd, CONTROL_FD) < 0 || libc::dup2(status_fd, STATUS_FD) < 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let server = cmd.spawn()?;
        // Our copies of the target's ends must close, or we would never see
        // EOF when the target exits.
        drop(control_read);
        drop(status_write);

        let mut target = ForkserverTarget {
            server,
            control: File::from(control_write),
            status: File::from(status_read),
            map,
            input,
            dir,
            guard_offsets: Vec::new(),
            timeout,
            rss_limit,
            symbolizer: None,
        };
        let not_a_forkserver = |why: &str| {
            io::Error::other(format!("{why}; is it built with the dumbfuzz coverage runtime?"))
        };
        match target.read_status(Some(timeout.max(STARTUP_TIMEOUT)))? {
            Some(Some(0)) => {}
            Some(Some(_)) => return Err(not_a_forkserver("unexpected hello")),
            Some(None) => return Err(not_a_forkserver("exited without starting the forkserver")),
            None => return Err(not_a_forkserver("no forkserver hello in time")),
        }
        let guards = fs::read_to_string(target.dir.join("guards"))
            .map_err(|_| not_a_forkserver("wrote no guard table"))?;
        target.guard_offsets = guards
            .lines()
            .map(|line| line.split_once(" 0x").and_then(|(_, hex)| u64::from_str_radix(hex, 16).ok()))
            .collect::<Option<_>>()
            .ok_or_else(|| not_a_forkserver("wrote a guard table that does not parse"))?;
        Ok(target)
    }

    /// Each guard's offset in the target binary (index g-1 is guard g), for
    /// mapping coverage back to source lines with `llvm-symbolizer`.
    pub fn guard_offsets(&self) -> &[u64] {
        &self.guard_offsets
    }


    /// The forkserver's process id, for tests.
    pub fn server_pid(&self) -> u32 {
        self.server.id()
    }

        /// Reads one int32 from the status pipe. `None` = timed out,
    /// `Some(None)` = the server closed the pipe.
    fn read_status(&mut self, timeout: Option<Duration>) -> io::Result<Option<Option<i32>>> {
        if let Some(timeout) = timeout {
            let deadline = Instant::now() + timeout;
            loop {
                let mut poll = libc::pollfd { fd: self.status.as_raw_fd(), events: libc::POLLIN, revents: 0 };
                let left = deadline.saturating_duration_since(Instant::now());
                let millis = left.as_millis().min(i32::MAX as u128) as i32;
                // SAFETY: one valid pollfd.
                let ready = unsafe { libc::poll(&mut poll, 1, millis) };
                if ready > 0 {
                    break;
                }
                if ready == 0 {
                    return Ok(None);
                }
                let err = io::Error::last_os_error();
                // A signal (Ctrl-C) cuts the wait short: wait out the rest.
                if err.kind() != io::ErrorKind::Interrupted {
                    return Err(err);
                }
            }
        }
        let mut buf = [0u8; 4];
        match self.status.read_exact(&mut buf) {
            Ok(()) => Ok(Some(Some(i32::from_le_bytes(buf)))),
            Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => Ok(Some(None)),
            Err(err) => Err(err),
        }
    }


    fn server_gone() -> io::Error {
        io::Error::other("the forkserver exited unexpectedly")
    }
}

impl Target for ForkserverTarget {
    fn run(&mut self, input: &[u8]) -> io::Result<Outcome> {
        self.map.clear();
        // The children share this file as stdin, offset included.
        self.input.set_len(0)?;
        self.input.seek(SeekFrom::Start(0))?;
        self.input.write_all(input)?;
        self.input.seek(SeekFrom::Start(0))?;

        self.control.write_all(&0i32.to_le_bytes())?;
        let pid = self.read_status(None)?.flatten().ok_or_else(Self::server_gone)?;

        // Poll in 1 ms slices so the memory cap is checked while the run is in
        // flight, not only after it ends. `killed` holds the reason when we
        // stop the child ourselves; `None` means it finished on its own.
        let deadline = Instant::now() + self.timeout;
        let mut killed = None;
        let status = loop {
            if let Some(status) = self.read_status(Some(Duration::from_millis(1)))? {
                break status.ok_or_else(Self::server_gone)?;
            }
            // Memory before the clock: a run that is both over its cap and past
            // the deadline is reported as out of memory, the more specific cause.
            let over_limit = self
                .rss_limit
                .is_some_and(|limit| resident_bytes(pid as u32).is_some_and(|rss| rss > limit));
            if over_limit || Instant::now() >= deadline {
                // SAFETY: plain system call. The server reaps the child.
                unsafe { libc::kill(pid, libc::SIGKILL) };
                killed = Some(if over_limit { Outcome::OutOfMemory } else { Outcome::Timeout });
                break self.read_status(None)?.flatten().ok_or_else(Self::server_gone)?;
            }
        };

        let log = self.dir.join(format!("asan.{pid}"));
        let report = fs::read_to_string(&log).unwrap_or_default();
        let _ = fs::remove_file(&log);

        if let Some(outcome) = killed {
            return Ok(outcome);
        }
        let report = match &mut self.symbolizer {
            Some(symbolizer) => symbolizer.fill_in(&report),
            None => report,
        };
        let signal = libc::WIFSIGNALED(status).then(|| libc::WTERMSIG(status));
        Ok(classify(signal, report))
    }
}

impl CoverageTarget for ForkserverTarget {
    fn coverage(&self) -> &[u8] {
        &self.map.as_slice()[..=self.edges()]
    }

    fn edges(&self) -> usize {
        self.guard_offsets.len()
    }
}


impl Drop for ForkserverTarget {
    fn drop(&mut self) {
        let _ = self.server.kill();
        let _ = self.server.wait();
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// The target's `ASAN_OPTIONS`: reports to per-pid files in `dir`, no leak
/// checks, then any `extra` options.
fn asan_options_for(dir: &Path, extra: &str) -> String {
    let base = format!("log_path={}:detect_leaks=0", dir.join("asan").display());
    if extra.is_empty() { base } else { format!("{base}:{extra}") }
}


/// A pipe whose ends close on exec, so they never leak into other children.
fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut fds = [0; 2];
    // SAFETY: fds has room for the two descriptors pipe2 writes.
    if unsafe { libc::pipe2(fds.as_mut_ptr(), libc::O_CLOEXEC) } < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: pipe2 succeeded, so both are fresh descriptors we now own.
    Ok(unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) })
}
