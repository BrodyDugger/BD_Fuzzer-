<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Coverage-Guided Fuzzer Plan


**Goal:** `dumbfuzz --guided` uses coverage from the target to find the
toy's `FUZZ` use-after-free in under 5 minutes, stops by itself, and writes
`out/report.html` with a branch tree and a crash triage table.

**Why:** The November demo (last week of November 2026). The dumb fuzzer
never finds `FUZZ`; this one should, fast, and show how it got there.

**Spec:** [`2026-10-28-coverage-guided-fuzzer-design.md`](../specs/2026-10-28-coverage-guided-fuzzer-design.md)
covers behavior, decisions, and success criteria. This plan is the order of
work and the names and protocol the pieces must agree on.

## Constraints

- Rust on stable. New dependency: `libc` only. The C runtime is plain C,
  built by clang.
- Coverage is clang's SanitizerCoverage, `-fsanitize-coverage=trace-pc-guard,pc-table`.
  No hand-written LLVM pass.
- Dumb mode stays the default and every existing test keeps passing,
  including the seed-1 end-to-end test (first crash at run 626).
- The guided loop is tested with fake targets in memory, no processes.
- Same `--seed`, same inputs (given the same coverage). Tests pass a seed.
- `scripts/test` runs everything, in CI too (plain `ubuntu-latest`). Soft
  budget: guided end-to-end test under ~1 min, whole suite under ~2 min.

## Layout

```
targets/runtime/   cov_runtime.c (coverage map + forkserver)
targets/toy/       toy.c (rewritten), Makefile (toy and toy-cov), test.sh
fuzzer/src/        shm.rs, forkserver.rs, mutate.rs, guided.rs, triage.rs,
                   report.rs (+ changes to target.rs, cli.rs, main.rs,
                   summary.rs, process.rs)
fuzzer/tests/      coverage.rs, forkserver.rs, guided.rs, report.rs,
                   fixtures/c/*.c + fixtures/c/Makefile
```

## The runtime ↔ fuzzer protocol

Both sides must use exactly these values.

| | Value |
|---|---|
| Map | System V shared memory, `MAP_SIZE = 65536` bytes. Byte `g` is set to 1 when guard `g` runs. Guards are numbered `1..=N` (byte 0 unused). If `N >= MAP_SIZE` the runtime prints an error and aborts. |
| Map id | env `DUMBFUZZ_SHM_ID` (decimal). Unset → the runtime uses a private buffer. |
| Guard table | env `DUMBFUZZ_GUARDS` (a path). Written once at startup, one line per guard, in guard order: `<g> 0x<offset>`, offset = PC minus the module's load address (`dladdr`). Line count = N. |
| Pipes | Control: fd **198** (fuzzer → server). Status: fd **199** (server → fuzzer). All messages are 4-byte little-endian `i32`. |
| Handshake | Server writes `0` once ("hello"). No hello within the timeout, or EOF → `Err`. |
| Each run | Fuzzer writes `0` ("go"). Server forks; the child closes 198/199 and returns to run `main`. Server writes the child's pid, `waitpid`s, writes the raw wait status. |
| No pipes | fd 198 not open → the server does nothing and `main` runs once (so the target works by hand). |
| ASan | Fuzzer sets `ASAN_OPTIONS=log_path=<tmp>/asan:detect_leaks=0`. A child's report lands in `<tmp>/asan.<pid>`; the fuzzer reads and deletes it after each run. |
| Input | One file `<tmp>/input`. It is the server's stdin (the children inherit it); the fuzzer rewrites it and seeks back to 0 before each "go". `@@` is replaced by its path. |

---

### 1. Toy rewrite
- [x] Rewrite `targets/toy/toy.c` as in the spec: `B` then `if (len > 8)`
  around the overflowing `memcpy`; `F`, `U`, `Z`, `Z` as four nested `if`s,
  each with its own `len >= n` check, each on its own line, 4-space indents.
- [x] `test.sh` already pins the behavior. Add `FUZ` and `BBBBBBBB` (8 B)
  to its benign list if missing; it must pass before and after. Added near
  misses `B`, `F`, `FU`, `FUZY`, `FXZZ`, `UZZ`; passed on the old toy
  first, then on the rewrite.
- [x] Check: `scripts/test` passes, including the dumb end-to-end test
  (still first crash at run 626).

### 2. Coverage map (runtime half 1 + `shm.rs`)
**Interfaces produced:**
`shm::MAP_SIZE: usize = 65536`;
`CoverageMap::new() -> io::Result<CoverageMap>`, `.id() -> i32`,
`.as_slice() -> &[u8]`, `.clear()`; `Drop` detaches and removes the segment.
- [x] Tests (`tests/coverage.rs`), using a fixture `fixtures/c/branches.c`
  (one `if (data[0] == 'A')` branch), built with the runtime by
  `fixtures/c/Makefile`, run with plain `std::process::Command` (no
  forkserver):
  - `runs_normally_without_the_fuzzer`: no env vars → exit 0.
  - `guard_table_lists_every_guard`: lines are `1..=N` in order, N > 0,
    each offset parses as hex.
  - `different_branches_set_different_bytes`: map for input `A` ≠ map for
    `B`; both have byte 0 == 0 and only bytes `1..=N` set.
  - `map_is_cleared`: after `clear()`, every byte is 0.
- [x] `targets/runtime/cov_runtime.c`: `__sanitizer_cov_trace_pc_guard_init`
  (number guards, attach the map from `DUMBFUZZ_SHM_ID`),
  `__sanitizer_cov_trace_pc_guard` (`map[*guard] = 1`),
  `__sanitizer_cov_pcs_init` (write the guard table). The runtime itself is
  compiled **without** coverage flags.
- [x] `targets/toy/Makefile`: add `toy-cov` (ASan + coverage + runtime).
  `fixtures/c/Makefile` uses the same flags.
- [x] `fuzzer/src/shm.rs` with `shmget`/`shmat`/`shmctl(IPC_RMID)` via `libc`.
- [x] Check: `scripts/test`. If CI lacks `pc-table` support, add an
  install step to `.github/workflows/test.yml`. Not needed: green locally
  and in CI (13831d9). `test.sh` now checks both `toy` and `toy-cov`.

### 3. Forkserver (runtime half 2 + `ForkserverTarget`)
**Interfaces produced:** in `target.rs`,
`trait CoverageTarget: Target { fn coverage(&self) -> &[u8]; fn edges(&self) -> usize; }`
(`coverage()` is the map after the last run; `edges()` is N).
In `forkserver.rs`, `ForkserverTarget::start(command: Vec<String>, timeout: Duration) -> io::Result<ForkserverTarget>`,
implementing `Target` and `CoverageTarget`. `Drop` kills the server and
removes the temp dir and map. `process::ASAN_MARKER` becomes `pub(crate)`
and both targets use the same crash rule.
- [x] Tests (`tests/forkserver.rs`), fixtures in `fixtures/c/` built with
  the runtime, mirroring `ProcessTarget`'s:
  - `ok_input_is_ok` and `coverage_differs_by_input` (`branches.c`)
  - `asan_report_is_a_crash` (a heap overflow fixture; report contains
    `heap-buffer-overflow`)
  - `signal_is_a_crash` (`abort()` in `boom_file.c`: ASan catches SIGSEGV
    and writes its own report, so a bare segfault never reaches us as a
    signal; SIGABRT does)
  - `hang_is_a_timeout_and_the_server_still_works`: 200 ms timeout →
    `Timeout`, then the next run of an ok input → `Ok`
  - `reports_go_to_the_right_run`: crash, ok, crash → `Crash`, `Ok`, `Crash`
  - `at_at_input_works` (`@@` fixture reading a file)
  - `stdin_is_rewound_each_run`: two different inputs read back correctly
  - `program_without_runtime_is_an_error`: `noread_exit3.sh` → `Err` within
    the timeout, no hang
  - `program_that_never_says_hello_is_an_error`: `hang.sh` → `Err` at the
    timeout (added: a program that never answers, not just one that exits)
  - `drop_stops_the_server`: after drop, the server pid is gone
  - `many_runs_are_fast`: 500 ok runs of `branches.c` in under 5 s
- [x] Runtime: forkserver loop in a `__attribute__((constructor))`, per the
  protocol table.
- [x] `ForkserverTarget`: spawn with `pre_exec` + `dup2` onto 198/199; wait
  for the status with `poll` and the timeout; on timeout `kill(pid, SIGKILL)`
  and read the status anyway.
- [x] Check: `scripts/test`. 12 forkserver tests pass; ~364 runs/sec on
  `branches`, ~256 runs/sec on `toy-cov` with seed-1 random inputs (vs ~24
  per process), and the first crash is still run 626. Also: `classify()`
  in `process.rs` is now the one crash rule for both targets, and
  `c_fixture` moved to `tests/common`.

### 4. Mutations
**Interface produced:** `mutate::mutate(rng: &mut Rng, input: &[u8], max_len: usize) -> Vec<u8>`:
1–2 stacked ops (was 1–4; changed for ISSUE-0006, test `at_most_two_edits`),
each one of flip a bit / set a random byte / insert a
random byte / delete a byte; ops that need a byte are skipped on an empty
input; insert is skipped at `max_len`.
- [x] Unit tests: `never_exceeds_max_len` (1000 runs, `max_len` 8);
  `empty_input_can_grow`; `same_seed_same_output`; `usually_changes_the_input`
  (≥ 90 of 100 differ); `can_reach_every_op` (over 1000 runs, lengths go
  up, down, and stay the same).
- [x] Implement. Check: `scripts/test`. Added `input_longer_than_max_len_is_cut`
  and `max_len_zero_stays_empty`.

### 5. Guided loop
**Interfaces produced** (`guided.rs`):
```rust
pub struct EdgeStat { pub hits: u64, pub first_run: Option<u64> }
pub struct GuidedStats {
    pub stats: Stats,            // existing counters, crash store, bug_types
    pub edges_total: usize,
    pub edges_covered: usize,
    pub corpus_len: usize,
    pub edge_stats: Vec<EdgeStat>, // index = guard, length edges_total + 1
}
pub fn fuzz_guided(
    target: &mut dyn CoverageTarget,
    cfg: &Config,
    on_run: &mut dyn FnMut(&GuidedStats),
) -> io::Result<GuidedStats>
```
`cfg.iterations` is a plain `u64`; `main` passes `u64::MAX` for "no
limit". Corpus starts as `[vec![]]`; each run mutates a random entry; an input with
a never-seen edge joins the corpus and is saved to `out/corpus/`. Stops when
`edges_covered == edges_total` (and `edges_total > 0`), or at `iterations` /
`duration`.
- [x] Tests (`tests/guided.rs`) with fake `CoverageTarget`s:
  - `finds_the_bottom_of_a_funnel`: a fake `FUZZ` funnel (edge per correct
    prefix byte, crash on `FUZZ`) is solved within 200,000 runs, and stops
    there by itself.
  - `stops_on_the_run_that_covers_the_last_edge` (N = 3 fake).
  - `new_edge_joins_the_corpus_old_does_not`.
  - `edge_stats_count_hits_and_first_run`.
  - `same_seed_same_inputs` (recording fake).
  - `iterations_and_duration_still_stop_it` (a fake with an edge that is
    never hit).
  - `on_run_is_called_every_run`.
- [x] Implement. Check: `scripts/test`. 11 guided tests pass.
  Found while building it, now rules with tests:
  - A crashing input does not join the corpus (it would only crash
    again); its edges still count as covered.
    `crash_counts_coverage_but_does_not_join_the_corpus`.
  - The corpus never holds the same input twice: mutation can leave an
    input unchanged (an empty input often stays empty), and the corpus
    filled with copies of it. `corpus_never_holds_the_same_input_twice`.
  - Zero edges never counts as "every edge covered".
    `target_with_no_edges_runs_to_iterations`.
  - The corpus tests became `input_with_a_new_edge_joins_the_corpus`
    (a `Length` fake) and `input_with_no_new_edge_does_not_join`.
  - Crash bookkeeping moved from `fuzz` into `fuzz::record_outcome`, used
    by both loops; `crash_store::fnv1a` names corpus files.
  - Also fixed ISSUE-0005 (forkserver startup now gets at least 5 s).

### 5b. Fix for ISSUE-0006: the guided loop could not finish the toy
Found while picking Task 6's seed: 0 crashes in 5 minutes on `toy-cov`.
Chosen fix (A + C + D, measured in the issue):
- [x] `guided.rs`: `RANDOM_EVERY = 10`, one run in 10 is `random_input`;
  otherwise the parent is the newest corpus entry half the time. Tests:
  `inputs_too_long_to_build_by_mutation_still_get_tried` (`LongOnly`
  fake, edge only at 9+ bytes) and `climbs_a_deep_funnel_in_far_fewer_runs`
  (8-letter funnel, seed 1, under 150,000 runs; was ~418,000).
- [x] `mutate.rs`: 1–2 edits. Test: `at_most_two_edits`; `empty_input_can_grow`
  now expects at most 2 bytes.
- [x] `crash_counts_coverage_but_does_not_join_the_corpus` moves its crash to
  run 6 (seed 1's first non-empty input under the new loop).
- [x] Check: `scripts/test`.

### 6. `--guided` on the command line, status line, summary, end to end
- [x] `cli.rs`: `--guided` takes no value; `Options.guided: bool`;
  `Options.iterations` becomes `Option<u64>` (dumb mode fills 10000,
  guided mode no limit). Update `defaults`; add `guided_flag` and
  `guided_flag_takes_no_value` (`--guided -- ./t` parses).
- [x] `summary.rs`: split out `summary_json(seed, command, stats) -> Value`;
  add `write_guided_summary(out, seed, command, &GuidedStats)` with
  `edges_total`, `edges_covered`, `corpus_len`. Test: every field, as in
  `every_field_is_written`.
- [x] `main.rs`: `--guided` → `ForkserverTarget` + `fuzz_guided`; the
  `on_run` callback prints once a second:
  `dumbfuzz: <runs> runs, <rate>/sec, edges <c>/<n>, corpus <k>, <crashes> crashes`.
  Ends with the existing "done" line, exit codes unchanged.
- [x] `tests/cli.rs`: `guided_without_runtime_exits_1` (`--guided` on
  `noread_exit3.sh` exits 1 quickly).
- [x] End to end (`tests/toy.rs`): `guided_finds_fuzz_and_stops_by_itself`:
  `--guided --seed 1 --duration 120 -- toy-cov` exits 0 in well
  under 120 s; summary has `edges_covered == edges_total` and `bug_types`
  contains `heap-use-after-free`. Seed 1 measured in scratch: 9,282 runs,
  57.5 s, 161 runs/sec, both bugs, stopped by itself.
- [x] Check: `scripts/test`; note runs/sec. All green. By hand, seed 1:
  9,282 runs, 29.7 s, 312 runs/sec, 15/15 edges, 3 overflows + 1
  use-after-free, stopped by itself. Also: `summary_json` is shared by
  both summaries; the forkserver's error no longer repeats the program
  path (`main` prints it); `tests/toy.rs` builds both toys (`toy_build`).

### 7. Crash triage
**Interfaces produced** (`triage.rs`):
`crash_location(report: &str) -> Option<(String, u32)>`: file and line of
the first stack frame whose path ends in `.c` and is not `cov_runtime.c`
(ASan's own frames are `.cpp`, so frame `#0 __asan_memcpy` is skipped).
`Bug { bug_type: String, location: Option<(String, u32)>, count: u64, first_run: u64, shortest: Vec<u8> }`;
`Triage::default()`, `.add(run: u64, input: &[u8], report: &str)`,
`.bugs() -> &[Bug]` (in order first found). Same bug = same `bug_type()`
and same `location`. `GuidedStats` gains `triage: Triage`, filled by
`fuzz_guided`.
- [x] Unit tests with real toy reports (copy two from `out/crashes/*.txt`
  of each kind into `fixtures/reports/`): `overflow_location_is_the_memcpy` (`toy.c`, the `memcpy` line);
  `uaf_location_is_the_write` (`toy.c`, the `p[0] = 'X'` line); `same_type_and_line_is_one_bug`;
  `different_type_is_two_bugs`; `signal_crash_groups_by_type_alone`;
  `shortest_input_wins`; `first_run_is_kept`.
- [x] Implement. Check: `scripts/test`. 9 triage unit tests plus
  `crashes_are_triaged` in `tests/guided.rs`. Fixtures are the three
  `toy-cov` reports (two overflows, one use-after-free; October's
  pre-rewrite reports were left out, their lines no longer match). Added
  `signal_crash_has_no_location` and `runtime_frames_are_skipped`.

### 8. The report
**Interfaces produced** (`report.rs`):
`Node { line: u32, depth: usize, label: String }`;
`parse_tree(source: &str) -> Vec<Node>`: one node per line that is an `if`,
depth = leading spaces / 4 minus the shallowest `if`'s, label = the
condition without a leading `len >= <n> && ` / `len > <n> && `;
`symbolize(binary: &Path, offsets: &[u64]) -> io::Result<Vec<Option<(String, u32)>>>`
(runs `llvm-symbolizer --obj=<binary>`, returns file and line per guard);
the source file for the tree is the file most guards map to;
`Header { seed: u64, command: Vec<String>, runs: u64, secs: f64, edges_covered: usize, edges_total: usize }`
(runs/sec is computed from `runs` and `secs`);
`render(header: &Header, source_name: &str, nodes: &[Node], counts: &[(u64, Option<u64>)], bugs: &[Bug]) -> String`,
where `counts[i]` belongs to `nodes[i]`. The tree's root is
`<source_name>` with the total runs.
A node's count and first run = the max hits and min first run of the
guards on the first line after `node.line` that has any guard (found in
Task 2: the `B` branch's first guard is on line 24, not 23). A bug is drawn on the node with the largest
`line <=` its crash line.
- [x] Unit tests: `parse_tree_of_the_toy` (6 nodes: `B`→`len > 8`;
  `F`→`U`→`Z`→`Z`, with those depths and labels);
  `symbolize_maps_toy_guards_to_toy_lines` (every node has a guarded line
  after it, inside its block); `render_marks_unreached_nodes` (count 0 → a greyed class);
  `render_puts_bugs_on_their_nodes`; `render_with_one_bug_only` (`FUZZ` not
  found: table has 1 row, no panic); `render_is_self_contained` (no `http`
  or `<script src`).
- [x] `main.rs` writes the summary **first**, then the report; a report
  error (for example no `llvm-symbolizer`) prints a message and exits 1,
  but the summary and crashes are already saved. Test in `tests/cli.rs`
  if it can be forced with `PATH`.
- [x] Extend the end-to-end test: `out/report.html` exists and mentions
  `heap-use-after-free` and `heap-buffer-overflow`.
- [x] Check: `scripts/test`. All tests pass. By hand, seed 1 wrote
  `out/report.html`: 15/15 edges, the full B and FUZZ funnels, 2 distinct
  bugs at `toy.c:25` and `toy.c:34`. Re-running into the same `out/`
  showed "0 unique": ISSUE-0007.

  - Done in two parts. 8a (7bb61ce): `parse_tree`, `node_counts` (the
    counting rule as its own tested function), `render`. 8b: guard offsets
    kept by `ForkserverTarget`, `symbolize`, `write_report`, `main`.
    Added beyond the plan: `parse_tree_ignores_lines_that_are_not_ifs`,
    `render_nests_lists_like_the_source`, the HTML-escaping test, and
    inputs shown as text with `\x..` escapes (`FUZZ\xb6`) instead of hex.

### 9. (Stretch) Live map
- [x] Only if Tasks 1–8 are done with time to spare. Brainstorm it first.
  Brainstormed 2026-11-16: [spec](../specs/2026-11-16-live-map-design.md),
  [plan](2026-11-16-live-map.md) (5 tasks). Done 2026-11-30: all five tasks
  green in CI; `--guided --live` draws the growing tree at no measurable
  cost, and Ctrl-C stops guided runs cleanly.

## Review Focus

Failure modes the spec implies that are easy to miss (each has a test above):

1. A target built without the runtime, or a typo'd path → must exit 1
   fast, never hang (Tasks 3, 6).
2. A hang in one run must not break the next run or leave the server stuck
   (Task 3).
3. ASan reports attributed to the wrong run when runs are fast (Task 3).
4. Leftover server processes or shared-memory segments after a run or an
   error (Task 3 `drop_stops_the_server`; `CoverageMap` `Drop`).
5. A run that ends before `FUZZ` is found (`--duration`): the report must
   still render, with unreached nodes greyed and one bug (Task 8).

## Done when

- [x] `scripts/test` passes locally and in CI.
- [x] By hand: `dumbfuzz --guided --seed <fixed> -- targets/toy/toy-cov`
  finds `heap-use-after-free` and stops by itself in under 5 minutes.
  Record runs/sec, the run and time `FUZZ` was found, and edges covered in
  the spec's **Results**.
- [x] Open `out/report.html` and walk the tree from `parse` down to `FUZZ`.
  Walked 2026-11-16. Changed from it: the root explains the tree, and
  "first at run" reads "first reached at run" (69d3c92).
- [x] Check this plan off in `TODO.md`.
