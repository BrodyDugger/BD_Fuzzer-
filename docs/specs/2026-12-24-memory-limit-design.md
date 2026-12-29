<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

# A per-run memory limit (ISSUE-0012)

## Intent and why

Each run is already stopped after `--timeout-ms`, but nothing limits how much
memory it uses. A target that sizes a buffer from its input can be driven to
allocate and fill gigabytes in a couple of byte edits — old ngiflib in true
colour allocates `4 × width × height` bytes, up to ~17 GB, and fills it. That
can get the run, or the whole 8 GB Codespace, killed for running out of memory
before the timeout fires, which loses the campaign rather than recording a
result.

ngiflib milestone 1 dodged this by capping the screen size inside the harness
(Brody, 2026-12-21), which left the fuzzer unchanged but means a bug that needs
a huge screen can't be found. Milestone 2 (the library's real GIFs) and the
current versions of the targets want a general limit that belongs to the
fuzzer, not to one target's harness.

## Goals

- A run whose memory use passes a limit (default ~2 GB, set by a flag) is
  stopped and recorded as **its own kind of result** — not a crash, not a
  timeout.
- The limit is target-agnostic: it works for any target, through either
  execution path (`ProcessTarget`, `ForkserverTarget`).
- A test with a target that allocates too much proves the limit fires, on both
  execution paths.

## Non-goals

- Limiting the fuzzer's own memory, or total memory across concurrent runs.
  This is a per-run cap on the target, like the per-run timeout.
- Precise accounting or reporting of how much a run used. The result records
  *that* the cap was passed, not a peak figure.
- Minimizing or storing an out-of-memory input as a bug. Like a timeout, it is
  not a crash and is not triaged.

## Anti-goals

- Anything that makes the normal (fast, small) run slower in a way that shows
  up in throughput. The check must stay off the hot path for runs that finish
  promptly.

## Constraints

- **ASan reserves ~20 TB of virtual address space.** This rules out
  `setrlimit(RLIMIT_AS)`: any cap small enough to be useful breaks ASan's
  startup, and a cap above the reservation never fires on real use. This is
  why libFuzzer measures RSS instead of setting an address-space rlimit.
- **Linux-only.** The fuzzer already depends on `/proc`, `libc`, and the
  forkserver, so reading `/proc/<pid>/statm` adds no new portability cost.
- **Two execution paths.** `ProcessTarget` spawns a fresh process per run and
  already polls `try_wait` every 1 ms. `ForkserverTarget` forks a child per run
  and blocks on the status pipe for the whole timeout; it must learn to check
  memory while it waits.

## Approaches

**A — Poll the child's RSS from `/proc` and kill it (chosen).** Both paths
already know the child's pid. Read `/proc/<pid>/statm` (resident pages ×
page size) while waiting for the run to finish; if it passes the limit, kill
the child and return the new out-of-memory outcome. ASan-safe (RSS is real
resident pages, not the virtual reservation), target-agnostic, and the fuzzer
classifies the result itself, so it stays cleanly distinct from a crash.
Trade-off: the forkserver's "block on the status pipe for the whole timeout"
wait becomes a poll in short slices, and detection is bounded by the poll
interval — acceptable because filling gigabytes takes seconds, far longer than
a slice, so a 2 GB cap is caught long before 8 GB.

**B — ASan's built-in `hard_rss_limit_mb`.** Pass it in `ASAN_OPTIONS`; ASan's
own thread aborts on overshoot. Rejected: ASan prints an error our `classify()`
reads as a **crash** unless we pattern-match its message (fragile and
ASan-version-specific), and the result must stay distinct from a crash. It also
only covers ASan builds, so it is not general.

**C — `setrlimit(RLIMIT_AS)`.** Rejected by the ASan virtual-memory constraint
above.

## The design (decided)

### The outcome

Add a variant to `Outcome` (`fuzzer/src/target.rs`), a unit variant parallel to
`Timeout`:

```
/// Passed the per-run memory limit; it was killed.
OutOfMemory,
```

It carries no figure, matching `Timeout`. Everywhere `Outcome` is matched, it
is treated like `Timeout` (not a crash):

- `fuzz.rs`: a new counter `out_of_memory: u64` beside `timeouts`, incremented
  in `record`.
- `guided.rs`: `crashed` stays false; no report.
- `minimize.rs`: rejected like a timeout (`None`), never fingerprinted.
- `summary.rs`: reported as `"out_of_memory"` beside `"timeouts"`.

### The limit

- New flag `--rss-limit-mb` (CLI in `cli.rs`), default **2048** (2 GB).
- `0` disables the limit, so callers and tests can opt out and old behaviour is
  recoverable.
- Stored internally as bytes (`u64`), `0` = off.
- The constructors gain the limit beside `timeout`:
  `ProcessTarget::new(command, timeout, rss_limit)` and
  `ForkserverTarget::start`/`start_with(... , rss_limit)`. Call sites (including
  tests that don't care) pass `0`.

### Reading RSS

One shared helper in `process.rs`:

```
/// Resident bytes of `pid` from /proc/<pid>/statm, or None if it can't be read
/// (the process may have just exited).
fn resident_bytes(pid: u32) -> Option<u64>
```

`statm` field 2 is resident pages; multiply by `sysconf(_SC_PAGESIZE)`. A read
that fails (the process exited) is treated as "not over" — the exit is handled
by the normal path.

### `ProcessTarget`

In the existing wait loop: after `try_wait` (child still running) and before
the timeout-deadline check, if the limit is on and `resident_bytes(pid)` is over
it, `kill` + `wait` the child and return `OutOfMemory`. Checking only while the
child is still running keeps the check off the fast path (a run that finishes in
the first `try_wait` never reads `/proc`).

### `ForkserverTarget`

Replace the single `read_status(Some(self.timeout))` wait with a loop that polls
the status pipe in short slices (1 ms, as `ProcessTarget` already uses),
honouring the overall timeout deadline, and after each slice where the child is
still running checks `resident_bytes(pid)`. On overshoot, `SIGKILL` the child
(as the timeout branch already does), reap it via the status pipe, and return
`OutOfMemory`. Timeout and server-gone handling are unchanged.

### Tie-break

If a run is both over time and over memory in the same iteration, memory wins
(the RSS check runs before the deadline check), since the memory figure is the
more informative reason — a minor builder call either way.

## Tests (TDD)

Both are red before the change: the new `Outcome::OutOfMemory` doesn't exist, so
the assertions don't compile.

- **`ProcessTarget` path** (`fuzzer/tests/process.rs`): a fixture that allocates
  and fills a large buffer, run with a small `--rss-limit-mb`, asserts
  `Outcome::OutOfMemory`, and returns quickly (well under the timeout). A
  companion assertion with the limit off (`0`) shows the same fixture is *not*
  reported as OOM, so the result comes from the limit, not the fixture.
- **`ForkserverTarget` path** (`fuzzer/tests/forkserver.rs`): the same behaviour
  through a C fixture built by `fixtures/c/Makefile`, confirming the forkserver's
  new wait loop catches it and the server still serves the next run afterwards
  (mirroring `hang_is_a_timeout_and_the_server_still_works`).
- **Counting** (`fuzzer/tests/fuzz.rs`): `out_of_memory` is counted, mirroring
  `timeouts_are_counted`.

## Left to the builder — how it was settled

- **One fixture for both paths.** A single runtime-built C fixture does serve
  both: the forkserver constructor returns early when fd 198 is absent, so
  `hog.c` (its own `main`) runs one input and exits under `ProcessTarget`, and
  forks per input under `ForkserverTarget`. It grows RSS in 8 MB steps to
  ~256 MB, touching every page, with a 10 ms pause per step so the sampler has
  a window; the test cap is 64 MB.
- **Poll slice:** 1 ms for the forkserver, matching `ProcessTarget`.
- **Passing `rss_limit`:** a second argument on `ProcessTarget::new`,
  `ForkserverTarget::start`, and `start_with`, matching how `timeout` is passed.
  The MB→bytes conversion (and `0` → `None`) lives in one `rss_limit_bytes`
  helper in `main.rs`.
- **Reading RSS:** `resident_bytes` reads `VmRSS` from `/proc/<pid>/status`
  (kibibytes), avoiding page-size math and any new dependency; a failed read
  returns `None` and is treated as "under the cap this tick".
