<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

# Per-run memory limit Implementation Plan


**Goal:** Stop and record a run that passes a per-run memory limit (default ~2 GB, set by a flag), as its own result distinct from a crash or a timeout, on both execution paths.

**Architecture:** Poll the running child's resident memory from `/proc/<pid>/statm` while waiting for each run; if it passes the limit, kill the child and return a new `Outcome::OutOfMemory`. `ProcessTarget` adds the check to its existing 1 ms wait loop; `ForkserverTarget`'s single blocking wait becomes a 1 ms-sliced poll that checks memory each slice. ASan-safe (measures RSS, not the ~20 TB virtual reservation) and target-agnostic.

**Tech Stack:** Rust (the fuzzer), C (the test fixture), `libc` for `kill`/`sysconf`, `/proc`.

**Spec:** [docs/specs/2026-12-24-memory-limit-design.md](../specs/2026-12-24-memory-limit-design.md)

## Global Constraints

- Every new file starts with the two-line SPDX header (`SPDX-FileCopyrightText: 2026 Brody Dugger`, `SPDX-License-Identifier: MIT`), in the comment syntax of its language.
- Tests live in `fuzzer/tests/<src name>.rs`, never inline in `src/`.
- `scripts/test` is the one test command and the gate for every verify step; it must stay truthful.
- No `setrlimit(RLIMIT_AS)` — ASan reserves ~20 TB of address space, so an address-space cap can't work. Measure RSS.
- The limit is in megabytes at the flag (`--rss-limit-mb`, default **2048**); `0` disables it. Constructors take the limit in **bytes** (`u64`, `0` = off); `main` converts `mb * 1024 * 1024`.
- The new result is never a crash: not fingerprinted, not stored, not triaged — handled like `Outcome::Timeout` at every match site.
- Linux-only is acceptable (the fuzzer already depends on `/proc`, `libc`, the forkserver).
- Git is Brody's: each task ends with a suggested commit message; Brody stages and commits.

## Review Focus

- **Limit disabled (`0`):** a target that allocates far past any cap runs to completion and is reported `Ok`, never `OutOfMemory`. → Task 3 (companion assertion).
- **False positive on a normal run:** an ordinary fast run with the limit *on* is never mis-reported as `OutOfMemory`, and a child that exits between polls (so `/proc/<pid>` is gone) is treated as "not over", not an error. → Task 3 (limit-on assertions over existing benign fixtures; `resident_bytes` returns `None` → not over).
- **Forkserver keeps serving:** after an `OutOfMemory` kill, the forkserver still answers the next run. → Task 4.
- **Memory caught before a run would otherwise finish or time out:** the RSS check runs before the deadline check, so a ballooning run is `OutOfMemory`, not `Ok`/`Timeout`. → Tasks 3 & 4 (the hog hits the cap mid-run, before it would return; ordering pinned in Task 4 Step 3).
- **Counting:** an `OutOfMemory` run increments its own counter and surfaces in `summary.json`, parallel to `timeouts`. → Task 1.

---

### Task 1: The `OutOfMemory` outcome and its plumbing

**Files:**
- Modify: `fuzzer/src/target.rs` (add the variant to `Outcome`)
- Modify: `fuzzer/src/fuzz.rs` (`Stats.out_of_memory`, arm in `record_outcome`)
- Modify: `fuzzer/src/minimize.rs:111-112` (add to the non-crash arm)
- Modify: `fuzzer/src/guided.rs` (any `match`/arm that must stay exhaustive; it is not a crash)
- Modify: `fuzzer/src/summary.rs` (emit `"out_of_memory"`)
- Test: `fuzzer/tests/fuzz.rs`, `fuzzer/tests/summary.rs`

**Interfaces:**
- Produces: `Outcome::OutOfMemory` (unit variant on `crate::target::Outcome`); `Stats.out_of_memory: u64`.

- [ ] **Step 1: Write the failing tests.**

In `fuzzer/tests/fuzz.rs`, mirroring `timeouts_are_counted`:

```rust
#[test]
fn out_of_memory_runs_are_counted() {
    let out = scratch_dir("fuzz-oom");
    let stats = fuzz(&mut Always(Outcome::OutOfMemory), &config(&out, 20)).unwrap();
    assert_eq!(stats.out_of_memory, 20);
    assert_eq!(stats.crashes, 0);
}
```

In `fuzzer/tests/summary.rs`, extend the existing JSON assertion so the built `Stats` sets `out_of_memory: 2` and the expected object contains `"out_of_memory": 2` beside `"timeouts"`.

- [ ] **Step 2: Run the gate to see them fail.** Run: `scripts/test`. Expected: build error — no `Outcome::OutOfMemory` / no field `out_of_memory`.

- [ ] **Step 3: Add the variant and plumbing.**
  - `Outcome::OutOfMemory` with a doc line ("Passed the per-run memory limit; it was killed."), parallel to `Timeout`.
  - `Stats.out_of_memory: u64` beside `timeouts`; in `record_outcome`, `Outcome::OutOfMemory => stats.out_of_memory += 1`.
  - `minimize.rs`: change the `Outcome::Ok | Outcome::Timeout => None` arm to include `Outcome::OutOfMemory`.
  - `guided.rs`: wherever the compiler now reports a non-exhaustive match, add an `OutOfMemory` arm that behaves exactly like `Timeout` (not crashed, no report).
  - `summary.rs`: add `"out_of_memory": stats.out_of_memory` to the `json!` object.

- [ ] **Step 4: Run the gate.** Run: `scripts/test`. Expected: PASS.

- [ ] **Step 5: Commit.** Suggested message:

```
Memory limit, part 1: add the OutOfMemory outcome

A new Outcome variant counted and reported like a timeout, never as a
crash (not fingerprinted, stored, or triaged). No limit enforced yet.
ISSUE-0012.

```

---

### Task 2: The `--rss-limit-mb` flag

**Files:**
- Modify: `fuzzer/src/cli.rs` (usage line 16-area, `Options` field near `timeout`, default near line 61, parse arm near line 83)
- Test: `fuzzer/tests/cli.rs`

**Interfaces:**
- Produces: `Options.rss_limit_mb: u64` (default `2048`).

- [ ] **Step 1: Write the failing test.** In `fuzzer/tests/cli.rs`, beside the existing default/parse checks:

```rust
// default
assert_eq!(opts.rss_limit_mb, 2048);
// and in the parse case that passes flags, add "--rss-limit-mb", "512",
// then:
assert_eq!(opts.rss_limit_mb, 512);
```

- [ ] **Step 2: Run the gate to see it fail.** Run: `scripts/test`. Expected: build error — no field `rss_limit_mb`.

- [ ] **Step 3: Add the flag**, mirroring `--timeout-ms`: `rss_limit_mb: u64` on `Options`, default `2048`, parse arm `"--rss-limit-mb" => opts.rss_limit_mb = number(flag, value)?`, and a usage line (`--rss-limit-mb N  per-run memory limit in MB, 0 = off (default 2048)`).

- [ ] **Step 4: Run the gate.** Run: `scripts/test`. Expected: PASS.

- [ ] **Step 5: Commit.** Suggested message:

```
Memory limit, part 2: add the --rss-limit-mb flag

Parsed into Options.rss_limit_mb, default 2048, 0 = off. Not wired to a
target yet. ISSUE-0012.

```

---

### Task 3: `resident_bytes` and the `ProcessTarget` limit

**Files:**
- Create: `fuzzer/tests/fixtures/c/hog.c`
- Modify: `fuzzer/tests/fixtures/c/Makefile` (add `hog` to the built targets, like `overflow_on_x`)
- Modify: `fuzzer/src/process.rs` (`resident_bytes`, `rss_limit` field + `new` param, loop check)
- Modify: `fuzzer/src/main.rs:89` (pass `opts.rss_limit_mb as u64 * 1024 * 1024`)
- Modify: call sites of `ProcessTarget::new` in `fuzzer/tests/{process,report,toy,view,cjson}.rs` (pass `0`, or a cap where the test needs one)
- Test: `fuzzer/tests/process.rs`

**Interfaces:**
- Consumes: `Options.rss_limit_mb` (Task 2); `Outcome::OutOfMemory` (Task 1).
- Produces: `ProcessTarget::new(command: Vec<String>, timeout: Duration, rss_limit: u64) -> ProcessTarget` (`rss_limit` in bytes, `0` = off); `fn resident_bytes(pid: u32) -> Option<u64>` in `process.rs` (`pub(crate)`, reused by Task 4).

- [ ] **Step 1: Write the C fixture.** `hog.c` implements `int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size)`: for `size == 0` return 0 (empty input stays `Ok`); otherwise allocate ~300 MB in ~1 MB chunks, write a byte to each page of every chunk (so it becomes resident), with a short `usleep` between chunks so RSS climbs over tens of milliseconds; return 0. Keep the chunk pointers so they stay resident. Two-line SPDX header.

- [ ] **Step 2: Write the failing tests** in `fuzzer/tests/process.rs`, using `common::c_fixture("hog")`:

```rust
#[test]
fn over_the_memory_limit_is_out_of_memory() {
    // 64 MB cap, 5 s timeout: the fixture climbs past 64 MB in well under 5 s.
    let mut t = ProcessTarget::new(vec![c_fixture("hog").display().to_string()],
                                   Duration::from_secs(5), 64 << 20);
    assert_eq!(t.run(b"go").unwrap(), Outcome::OutOfMemory);
}

#[test]
fn the_memory_limit_off_lets_a_hog_finish() {
    let mut t = ProcessTarget::new(vec![c_fixture("hog").display().to_string()],
                                   Duration::from_secs(5), 0);
    assert_eq!(t.run(b"go").unwrap(), Outcome::Ok);
}
```

(`c_fixture` builds the fixture; `use common::c_fixture;` as `forkserver.rs` does. A runtime-built binary run as a plain process falls through its forkserver constructor to `main`, runs one input, and exits — so `ProcessTarget` can run it.)

- [ ] **Step 3: Run the gate to see them fail.** Run: `scripts/test`. Expected: build error first (arity of `ProcessTarget::new`), then, once call sites compile, `over_the_memory_limit_is_out_of_memory` fails (returns `Ok`).

- [ ] **Step 4: Implement.**
  - `resident_bytes(pid)`: read `/proc/<pid>/statm`, take field 2 (resident pages), multiply by `sysconf(_SC_PAGESIZE)`; any read/parse failure → `None`.
  - `ProcessTarget`: store `rss_limit: u64`; add the `new` parameter. In the wait loop, after `try_wait` returns "still running" and before the deadline check: if `rss_limit != 0` and `resident_bytes(child.id())` is `Some(n)` with `n > rss_limit`, `child.kill()` + `child.wait()` and break with `Outcome::OutOfMemory`.
  - Update `main.rs:89` and the test call sites.

- [ ] **Step 5: Run the gate.** Run: `scripts/test`. Expected: PASS (including existing `ProcessTarget` tests, now passing `0`).

- [ ] **Step 6: Commit.** Suggested message:

```
Memory limit, part 3: enforce it for ProcessTarget

resident_bytes() reads /proc/<pid>/statm; ProcessTarget kills a run over
the cap in its wait loop and returns OutOfMemory. New C fixture hog.c
allocates past a small cap; a companion test shows the cap off lets it
finish. ISSUE-0012.

```

---

### Task 4: The `ForkserverTarget` limit

**Files:**
- Modify: `fuzzer/src/forkserver.rs` (`rss_limit` field + params on `start`/`start_with`, sliced wait with RSS check)
- Modify: `fuzzer/src/main.rs:99,152`; `fuzzer/src/forkserver.rs:55` (`start` → `start_with` pass-through)
- Modify: call sites of `ForkserverTarget::start`/`start_with` in `fuzzer/tests/forkserver.rs` (and its `start` helper near line 15; pass `0`, or a cap where the test needs one)
- Test: `fuzzer/tests/forkserver.rs`

**Interfaces:**
- Consumes: `resident_bytes` (Task 3); `Outcome::OutOfMemory` (Task 1); the `hog` fixture (Task 3).
- Produces: `ForkserverTarget::start(command, timeout, rss_limit)` and `start_with(command, timeout, asan_options, rss_limit)` (`rss_limit` bytes, `0` = off).

- [ ] **Step 1: Write the failing tests** in `fuzzer/tests/forkserver.rs`, mirroring `hang_is_a_timeout_and_the_server_still_works`:

```rust
#[test]
fn over_the_memory_limit_is_out_of_memory_and_the_server_still_works() {
    let command = vec![c_fixture("hog").display().to_string()];
    let mut target = ForkserverTarget::start(command, Duration::from_secs(5), 64 << 20).unwrap();
    assert_eq!(target.run(b"go").unwrap(), Outcome::OutOfMemory);
    assert_eq!(target.run(b"").unwrap(), Outcome::Ok); // empty input: the server survived
}
```

- [ ] **Step 2: Run the gate to see it fail.** Run: `scripts/test`. Expected: build error (arity of `start`/`start_with`), then the new test fails (`Timeout` or the run blocks) until the wait loop checks RSS.

- [ ] **Step 3: Implement.** Add `rss_limit: u64` params (threaded `start` → `start_with` → the struct). Replace the single `read_status(Some(self.timeout))` in `run` with a loop: poll the status pipe in 1 ms slices against the overall timeout deadline; on each slice where the child has not reported, if `rss_limit != 0` and `resident_bytes(pid) > rss_limit`, `SIGKILL` the child (as the timeout branch does), reap via `read_status`, and return `Outcome::OutOfMemory`. Timeout and server-gone handling unchanged; the RSS check precedes the deadline check so a run over both is `OutOfMemory`.

- [ ] **Step 4: Run the gate.** Run: `scripts/test`. Expected: PASS.

- [ ] **Step 5: Commit.** Suggested message:

```
Memory limit, part 4: enforce it for ForkserverTarget

The forkserver's blocking wait becomes a 1 ms-sliced poll that checks the
child's RSS each slice and SIGKILLs an over-limit run, returning
OutOfMemory; the server still serves the next run. The limit is now wired
through main for both paths. ISSUE-0012.

```

---

### Task 5: Close out

**Files:**
- Modify: `issues/open/0012-no-memory-limit-per-run.md` → move to `issues/closed/`, fill Resolution, set `status: closed` and `closed:` date
- Modify: `issues/README.md` (move the row to closed)
- Modify: `TODO.md` (record the limit under Done)

- [ ] **Step 1: Verify the done-when.** Run: `scripts/test`. Confirm the limit fires on both paths (Tasks 3, 4) and is target-agnostic. Optionally note in the issue that ngiflib's harness screen cap can now be revisited (its own task, not this one).
- [ ] **Step 2: Fill the issue Resolution** with what changed, the commits, and the tests that prove it (`over_the_memory_limit_is_out_of_memory`, the forkserver twin, `out_of_memory_runs_are_counted`). Move the file and update both indexes.
- [ ] **Step 3: Commit.** Suggested message:

```
Close ISSUE-0012: per-run memory limit

```
