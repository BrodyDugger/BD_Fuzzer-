<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Crash Minimization Plan


**Goal:** at the end of every guided run, each distinct crash is shrunk to
a 1-minimal input that reproduces exactly the same crash, and replaces the
run's original crash files, keeping the original report.

**Spec:** [`2026-11-30-crash-minimization-design.md`](../specs/2026-11-30-crash-minimization-design.md)
(behavior, decisions, success criteria). This plan is the order of work and
the names the pieces agree on.

## Constraints

- No new dependencies.
- **Distinct crash** = bug type + every stack in the report, frame for
  frame (crash, freed-by, allocated-by). Grouping uses the original,
  symbolized reports (`CrashKey`); shrinking compares unsymbolized
  fingerprints (`Fingerprint`).
- Never lose a crash: write the minimized pair **before** deleting
  anything; delete only files **this run** wrote.
- Shrinking is deterministic and ends 1-minimal; no cap on tries.
- Dumb mode, plain `--guided` output up to the end of fuzzing, and every
  existing test are unchanged.

## The two report formats

Fuzzing reports (symbolized), one frame: `    #1 0x58f866277c61 in parse /path/toy.c:25:13`
Minimization reports (`symbolize=0`), one frame:
`    #1 0x630bdb94fc61  (/path/targets/toy/toy-cov+0x116c61) (BuildId: …)`
A stack starts at each `#0` line; the use-after-free has three stacks, the
overflow two.

## Layout

```
fuzzer/src/   fingerprint.rs (new), minimize.rs (new), crash_store.rs,
              forkserver.rs, fuzz.rs, guided.rs, triage.rs, report.rs,
              stop.rs, main.rs
fuzzer/tests/ minimize.rs (new), stop.rs (new), forkserver.rs, toy.rs,
              fixtures/reports/{overflow,use-after-free}-raw.txt (new)
```

---

### 1. Fingerprints and crash keys (`fingerprint.rs`)
**Interfaces produced:**
```rust
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Fingerprint { pub bug_type: String, pub stacks: Vec<Vec<u64>> }   // offsets in the target binary
pub fn fingerprint(report: &str, binary: &Path) -> Fingerprint;               // symbolize=0 reports
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct CrashKey { pub bug_type: String, pub stacks: Vec<Vec<(String, String, u32)>> } // (function, file, line)
pub fn crash_key(report: &str) -> CrashKey;                                   // symbolized reports
```
`fingerprint` keeps, per stack, the `+0x…` offset of every frame whose
module's file name equals `binary`'s file name. `crash_key` keeps, per
stack, every frame whose place is `<file>.c:<line>[:col]` and is not
`cov_runtime.c` (triage's rule). A signal-only report (`killed by signal N`,
no frames) gives `bug_type` `signal-N` and no stacks. Both use
`bug_type::bug_type`.
- [x] Fixtures: two unsymbolized reports from `toy-cov`, committed:
  `printf BBBBBBBBB | ASAN_OPTIONS=symbolize=0:detect_leaks=0 targets/toy/toy-cov 2> fuzzer/tests/fixtures/reports/overflow-raw.txt`,
  and the same with `FUZZ` into `use-after-free-raw.txt`.
- [x] Unit tests (`fingerprint::tests`):
  `same_bug_same_fingerprint_despite_addresses` (the raw overflow with
  its pid and every `0x…` address changed: equal);
  `overflow_and_uaf_differ`; `uaf_has_three_stacks` (lengths `[3, 4, 4]`:
  libc frames dropped; ASan's `free`/`malloc` frames and `_start` are in
  `toy-cov`, so they count);
  `freed_by_stack_counts` (the raw uaf with one freed-by offset changed:
  not equal); `signal_crash_fingerprint` (`signal-6`, no stacks);
  `crash_key_of_the_symbolized_overflow` (uses `overflow-1.txt`: bug type,
  and the first stack starts with `("parse", …toy.c, 25)`, skipping
  `__asan_memcpy`);
  `crash_key_same_line_different_caller_differs`.
- [x] Implement. Check: `scripts/test`.

### 2. Shrinking (`minimize::shrink`)
**Interfaces produced** (`minimize.rs`):
```rust
pub struct Shrunk { pub input: Vec<u8>, pub tries: usize, pub stopped: bool }
pub fn shrink(input: &[u8], same: &mut dyn FnMut(&[u8]) -> io::Result<bool>,
              should_stop: &dyn Fn() -> bool) -> io::Result<Shrunk>;
```
`same(candidate)` answers "does this still give the same crash?". Block
deletion, deterministic, ending only after a full pass of single-byte
deletions removes nothing:
```
block = max(len / 2, 1)
loop:
    i = 0; removed_any = false
    while i < len(current):
        if should_stop(): return current, stopped = true
        candidate = current without [i, i + block)
        if same(candidate): current = candidate; removed_any = true   // stay at i
        else: i += block
    if block == 1 and not removed_any: return current
    block = max(block / 2, 1)
```
- [x] Tests (`tests/minimize.rs`, closures as targets):
  `shrinks_to_fuzz` (40 bytes with `FUZZ` in the middle → exactly `FUZZ`);
  `keeps_what_the_crash_needs` (`B` + 8 more bytes → 9 bytes starting `B`);
  `result_is_one_minimal` (removing any single byte of the result fails
  `same`); `rejected_candidates_are_never_kept` (`same` only for inputs
  containing `FUZZ` **and** no `X`, from an input with `X` outside it: the
  result never contains a try `same` said no to);
  `already_minimal_is_unchanged`; `same_input_same_result`;
  `stops_early_keeping_the_last_good_input` (`should_stop` true after 3
  tries: `stopped`, and the result is the last input `same` accepted);
  `an_error_is_returned`.
- [x] Implement. Check: `scripts/test`.

### 3. Minimizing one crash against a target
**Interfaces produced:** `forkserver.rs`:
`ForkserverTarget::start_with(command, timeout, asan_options: &str)`;
`start` calls it with `""`; options are appended to
`log_path=…:detect_leaks=0`. `minimize.rs`:
```rust
pub enum Minimization { Minimized(Shrunk), NotReproducible }
pub fn minimize_crash(target: &mut dyn Target, input: &[u8], original_report: &str,
                      binary: &Path, should_stop: &dyn Fn() -> bool) -> io::Result<Minimization>;
```
Run `input` twice; it reproduces only if both are `Crash` with equal
fingerprints whose bug type equals `bug_type(original_report)`. Then
`shrink` with `same` = "is `Crash` and its fingerprint equals the
reference" (`Ok` and `Timeout` are not the same crash).
- [x] Tests (`tests/minimize.rs`, a fake `Target` that returns raw-format
  reports built from the input): `minimizes_a_reproducible_crash`;
  `not_reproducible_when_it_no_longer_crashes`;
  `not_reproducible_when_two_runs_differ`;
  `not_reproducible_when_the_bug_type_differs`;
  `a_different_stack_is_rejected_while_shrinking` (shorter inputs crash
  with another stack: kept long);
  `a_timeout_is_rejected`.
- [x] `tests/forkserver.rs`: `extra_asan_options_reach_the_target`
  (`start_with(.., "symbolize=0")` on `overflow_on_x`: the report has
  `+0x` frames and no `.c:` lines).
- [x] Implement. Check: `scripts/test`. On the real `toy-cov` (symbolize=0):
  `FUZZ\xb6` → `FUZZ` in 7 tries, the 13-byte overflow → 9 bytes in 16
  tries, about 0.1 s together.

### 4. This run's crashes, grouped and replaced
**Interfaces produced:** `fuzz::record_outcome` returns
`io::Result<bool>` (true when it wrote a new crash file; the dumb loop
ignores it). `guided.rs`: `GuidedStats.crashes: Vec<CrashRecord>`, one per
distinct crashing input this run:
`pub struct CrashRecord { pub input: Vec<u8>, pub report: String, pub wrote_file: bool }`.
`crash_store.rs`: `pub fn crash_name(input: &[u8]) -> String` and
`pub fn store_crash(dir, input, report) -> io::Result<()>` (always writes,
overwriting). `minimize.rs`:
```rust
pub struct Stored { pub key: CrashKey, pub input: Vec<u8>, pub original_len: usize, pub minimized: bool, pub tries: usize }
pub fn minimize_run(crash_dir: &Path, crashes: &[CrashRecord], target: &mut dyn Target, binary: &Path,
                    should_stop: &dyn Fn() -> bool, on_done: &mut dyn FnMut(&Stored)) -> io::Result<Vec<Stored>>;
```
Group `crashes` by `crash_key(report)`, in order first found. For each
group: start from its shortest input (and its report); `minimize_crash`;
`store_crash` the result (or the shortest input if not reproducible) with
the **original** report; **then** delete the group's other files this run
wrote (`wrote_file`, by `crash_name`), never the one just stored. Once
`should_stop()` is true, remaining groups are kept as their shortest input
without minimizing.
- [x] Tests (`tests/minimize.rs`, fake target + `scratch_dir`):
  `one_file_pair_per_distinct_crash`; `stored_report_is_the_original`;
  `files_from_an_earlier_run_are_untouched` (a `wrote_file: false` record's
  file survives); `same_line_different_stack_keeps_two_files`;
  `not_reproducible_keeps_the_shortest`;
  `an_error_midway_loses_no_crash` (the target fails on the second group:
  `Err`, and both groups still have at least one file);
  `stop_keeps_the_rest_as_found`.
- [x] Implement (guided loop pushes a `CrashRecord` when a crashing input is
  new this run). Check: `scripts/test`.

### 5. At the end of every guided run
- [x] `stop.rs`: `pub fn rearm()` clears the flag and reinstalls the
  handler. `tests/stop.rs` (own process): `install`, `raise(SIGINT)` →
  `requested()`; `rearm` → not requested; `raise` again → requested.
- [x] `triage.rs`: `Bug.minimized_from: Option<usize>`;
  `Triage::use_stored(&[Stored])` sets each triage bug's `shortest` to the
  smallest stored input among its crashes (matched by bug type + crash
  line) and `minimized_from` to that input's original length. `report.rs`:
  the example cell reads `"FUZZ" (4 B, from 5)` when `minimized_from` is
  set. Unit tests for both.
- [x] `main.rs`, after fuzzing (and the live map's final frame): if there
  are crashes, `stop::rearm()`, start `ForkserverTarget::start_with(..,
  "symbolize=0")`, print `dumbfuzz: minimizing N crashing inputs...`, run
  `minimize_run` with `stop::requested`, printing per crash
  `dumbfuzz:   heap-use-after-free  5 -> 4 bytes (31 tries)` (or
  `... kept as found (not reproducible)` / `(stopped)`); then
  `triage.use_stored`, then summary and report as now.
- [x] End to end (`tests/toy.rs`, extend
  `guided_finds_fuzz_and_stops_by_itself`): `out/crashes` has exactly 2
  inputs: `FUZZ`, and 9 bytes starting `B`; each `.txt` is that crash's
  original (symbolized, `toy.c:` lines) report; `report.html` contains
  `"FUZZ" (4 B, from`.
- [x] Check: `scripts/test`; note the time minimizing adds. All tests pass;
  minimizing adds ~0.08 s (27 + 7 tries).
- Settled while building: an input that did not shrink shows no "from"
  size; N counts crashing inputs, before grouping; if minimizing fails, the
  summary and report are still written and the run exits 1.

## Review Focus

1. **A crash lost** when minimizing fails or is stopped midway: write
   before delete (Task 4, `an_error_midway_loses_no_crash`).
2. **A shrink accepted with a different crash**, including a difference
   only in the freed-by stack (Tasks 1 and 3).
3. **A flaky crash minimized against a moving target** (Task 3, two runs).
4. **An earlier run's files deleted** (Task 4).
5. **Ctrl-C during minimization** losing the summary and report (Task 5,
   `rearm`; Task 2, `stopped`).

## Done when

- [x] `scripts/test` passes locally and in CI (2026-12-18).
- [x] By hand: seed 1 on `toy-cov` leaves `FUZZ` and a 9-byte `B…` input
  in `out/crashes/`, each with its original report. (2026-12-18)
- [x] Sizes, tries and time recorded in the spec's **Results**.
- [x] `TODO.md` updated.
