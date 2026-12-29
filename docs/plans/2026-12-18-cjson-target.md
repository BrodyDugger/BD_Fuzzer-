<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# First Real Target: cJSON Plan


**Goal:** a guided run finds the known overflow in an old cJSON with no
hint about it, and the report and live view show a real program's coverage
as a function table.

**Spec:** [`2026-12-18-cjson-target-design.md`](../specs/2026-12-18-cjson-target-design.md)
(behavior, decisions, success criteria). This plan is the order of work and
the names the pieces agree on.

## Constraints

- Every test is in `fuzzer/tests/`, in the file named after the source file
  it tests (`src/report.rs` → `tests/report.rs`); none inside `src/`
  (Brody, 2026-12-18).
- No new Rust dependencies. CI downloads nothing for the target.
- **Nothing under `fuzzer/src/` or `targets/runtime/` mentions cJSON.**
- cJSON is commit `3a7bd6924a67c301b8811f521de6ed07c7cf0c3c`, unmodified.
- Only the target's own files get coverage flags: not harness, driver or
  runtime.
- The toy's report, live map and line numbers do not change.
- No dictionary, starting input or narrowed alphabet to help the search.

## Layout

```
targets/runtime/ driver.c (new)
targets/cjson/   harness.c, Makefile, test.sh, README.md,
                 vendor/{cJSON.c,cJSON.h,LICENSE} (all new)
targets/toy/     toy.c (one comment reworded)
fuzzer/src/      functions.rs (new), view.rs (new), report.rs, triage.rs,
                 live.rs, main.rs, lib.rs
fuzzer/tests/    driver.rs, functions.rs, cjson.rs (all new), report.rs,
                 triage.rs, live.rs,
                 fixtures/c/{one_past_end,exact_read}.c (new), Makefile
other            scripts/test, .gitignore, REUSE.toml, README.md
```

---

### 1. The driver and the cJSON target

C only; the fuzzer is not touched. The known crash is confirmed here.

- [x] Vendor `cJSON.c`, `cJSON.h`, `LICENSE` from the pinned commit.
  `REUSE.toml`: `targets/cjson/vendor/**` is MIT, Dave Gamble.
  `README.md`: source, commit, CVE, how to build and fuzz it.
- [x] Tests: `targets/cjson/test.sh`, called from `scripts/test` as the
  toy's is. These exit 0: the empty input, `{"a":[1,true,null]}`, `"`, `\`,
  `"a"`, `"\""`. `"\` (2 bytes) gives `heap-buffer-overflow`, with
  `parse_string` in the report.
- [x] Tests (`tests/driver.rs`, fixtures built with the driver):
  `reading_one_past_the_end_crashes` (`one_past_end.c` reads `data[size]`;
  sizes 0, 1 and 100); `reading_exactly_the_input_is_fine`
  (`exact_read.c`; same sizes); `a_large_input_arrives_whole`
  (`exact_read.c` prints its size and byte sum; 3 MB).
- [x] `driver.c`: `main` reads stdin to the end into a growing buffer, then
  calls `int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size)` with
  a heap copy of exactly `size` bytes; for size 0, the end of a 1-byte
  allocation. Frees, returns 0.
- [x] `harness.c`: copy to `size + 1` bytes ending in NUL, `cJSON_Parse`,
  then if it parsed `cJSON_Print`, free, `cJSON_Delete`.
- [x] `Makefile`: `cjson-cov`, `-O0 -g` and ASan as the toy; coverage flags
  on `cJSON.c` alone. `.gitignore` the binary and objects.
- [x] Check: `scripts/test`. `"\` crashes in `parse_string`, as expected.

### 2. Coverage by function (`functions.rs`)

```rust
// report.rs: symbolize's answer, now with the function
pub struct Place { pub function: String, pub file: String, pub line: u32 }
pub fn symbolize(binary: &Path, offsets: &[u64]) -> io::Result<Vec<Option<Place>>>

// functions.rs
pub struct Function { pub name: String, pub file: String, pub guards: Vec<usize> }
pub struct FunctionTable { pub source_name: String, pub functions: Vec<Function> }
pub struct Row {
    pub function: usize,          // index into FunctionTable::functions
    pub reached: usize, pub total: usize,
    pub inputs: u64, pub first_run: Option<u64>,
    pub bugs: Vec<String>,        // bug types that crashed in it
}
impl FunctionTable {
    pub fn from_places(places: &[Option<Place>]) -> FunctionTable;  // places[0] is guard 1
    pub fn rows(&self, edge_stats: &[EdgeStat], bugs: &[Bug]) -> Vec<Row>;
}
```

`triage::Bug` gains `function: Option<String>`: the function of the frame
its `location` comes from. `rows` is sorted by reached share, highest
first, then name. `source_name` is the file most guards map to.

- [x] Tests (`tests/functions.rs`): `guards_are_grouped_by_function`;
  `same_name_in_two_files_is_two_functions`;
  `a_guard_with_no_place_is_left_out`;
  `row_counts_reached_edges_most_hits_and_first_run`;
  `rows_are_sorted_by_share_then_name`;
  `an_unreached_function_has_a_row_with_no_first_run`;
  `a_bug_is_on_the_function_it_crashed_in` (file **and** name match);
  `a_bug_outside_the_table_is_on_no_row`.
- [x] Tests: `tests/triage.rs` `bug_knows_its_function` (`parse` for the toy's
  overflow, `None` for a signal); `tests/report.rs`
  `symbolize_maps_toy_guards_to_toy_lines` also checks functions `parse`
  and `main`.
- [x] Implement. Check: `scripts/test`.

### 3. Tree or table in the report (`view.rs`)

```rust
pub const TREE_MARKER: &str = "dumbfuzz: branch-tree";
pub enum View { Tree(TreeModel), Table(FunctionTable) }
impl View { pub fn load(binary: &Path, guard_offsets: &[u64]) -> io::Result<View>; }
// report.rs
pub fn write_report(out: &Path, header: &Header, view: &View, guided: &GuidedStats) -> io::Result<()>
```

`load` symbolizes once. Marker in the most-guarded source file: `Tree`. No
marker, or the source cannot be read: `Table`. No source lines at all stays
an error, as now. Until Task 4, `--live` on a `Table` shows status lines.

- [x] Reword one existing comment line in `toy.c` and `branches.c` to hold
  the marker; no line added.
- [x] Tests (`tests/report.rs`): `table_shows_each_function` (name, bar,
  percent, inputs, `run 41`); `unreached_function_says_never`;
  `table_marks_the_bug_on_its_function`; `table_escapes_names`;
  `table_header_counts_functions_and_edges`; every existing tree test
  unchanged.
- [x] Tests (`tests/view.rs`): `a_marked_source_gets_the_tree`;
  `a_source_without_the_marker_gets_the_table` (fixture `never`);
  `a_missing_source_gets_the_table` (a copy built in a scratch folder, its
  source then deleted).
- [x] Implement. Check: `scripts/test`.
- [x] By hand (Brody, 2026-12-18): the toy's report (as before) and cJSON's.
  That first cJSON run, seed 1, already found the overflow at run 8,797
  (16.4 s) and stored `"\`.

### 4. The live table (`live.rs`)

```rust
pub struct LiveTable { /* as LiveMap, per function */ }
impl LiveTable {
    pub fn new(table: FunctionTable, seed: u64) -> LiveTable;
    pub fn update(&mut self, stats: &GuidedStats, run: &RunView, now: Instant);
    pub fn should_draw(&mut self, now: Instant) -> bool;
    pub fn frame(&self, stats: &GuidedStats, now: Instant, elapsed: Duration, rows: usize) -> String;
}
pub fn terminal_rows() -> usize;   // of stderr, asked on every frame; 24 if unknown
```

A frame has at most `rows - 1` lines, all included. Reached functions only,
in report order. When they do not all fit, those with a bug are kept first,
then green ones, then the rest, still in report order, and the last line is
`… N more not shown`. Long lines are cut at the edge, never wrapped.

- [x] Tests (`tests/live.rs`): `table_shows_only_reached_functions`;
  `table_shows_the_latest_input`; `new_function_is_green_for_one_second`;
  `table_crash_is_red_on_its_function`; `table_fits_the_rows_given` (40
  functions, 24 rows, the last line); `a_bug_and_a_new_function_are_kept_when_rows_run_out`;
  `a_wide_row_is_cut_not_wrapped`;
  `a_tiny_terminal_does_not_panic` (rows 0 to 8).
- [x] Implement; `main.rs` draws `LiveMap` or `LiveTable` by `View`.
  Check: `scripts/test`.
- [x] By hand (Brody, 2026-12-18): `--live` on the toy (as before) and on cJSON, also resizing
  the window.

### 5. End to end, and the pass rule

- [x] By hand (Brody, 2026-12-18): `--guided --duration 60` with seeds 1 to 5. **Each must find
  a heap-buffer-overflow in `parse_string`.** If one does not: diagnose,
  improve the fuzzer in general, and run all five again. **5 of 5 found it**,
  in 1 to 32 s.
- [x] `tests/cjson.rs`: `guided_finds_the_cjson_overflow`: seed 1, with
  `--iterations` at about twice the measured run. The summary has the bug
  type; every stored input replayed on `cjson-cov` crashes in
  `parse_string`; `report.html` has the table with the bug on that row.
- [x] `nothing_shared_mentions_a_target` (`tests/cjson.rs`): no file under
  `fuzzer/src/` or `targets/runtime/` contains the name of a folder in
  `targets/`, in any case (the toy excepted), so ngiflib is covered too.
- [x] `README.md`: the cJSON command, and to give real targets a limit.
- [x] Check: `scripts/test`.

## Review Focus

1. **An overflow ASan cannot see** because the input sat in a larger
   buffer, the empty input above all (Task 1, sizes 0, 1, 100).
2. **The toy's demo changing** through the marker or the view split (Task
   3, existing tests untouched; Task 4 by hand).
3. **Two `static` functions with one name** merged into one row, or a bug
   put on the wrong one (Task 2).
4. **A frame taller than the window**, which makes the terminal scroll and
   flicker (Task 4).
5. **A target built somewhere else**, so its source is missing: still a
   report, not an error (Task 3).

## Done when

- [x] `scripts/test` passes locally and in CI (2026-12-18).
- [x] Seeds 1 to 5 each find the overflow within 60 s.
- [x] Runs, time, speed, edges, stored inputs and anything else found
  recorded in the spec's **Results**.
- [x] `TODO.md` updated; the ngiflib design starts from what this showed.
