<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Sample Files Plan


**Goal:** `--samples DIR` starts a guided run from a folder of valid inputs.

**Architecture:** a new `samples.rs` reads and checks the folder. The guided
loop runs the samples as its first inputs, under the rules every input
follows, then mutates as before.

**Spec:** [`2026-12-20-sample-files-design.md`](../specs/2026-12-20-sample-files-design.md)

## Constraints

- A run without `--samples` is unchanged: same inputs, same output, same
  `summary.json` keys.
- `mutate.rs`, `targets/runtime/`, the harness and `vendor/` do not change.
- Nothing in `fuzzer/src/` names a target (`nothing_shared_mentions_a_target`).
- No sample has a backslash or a comment.
- Every test is in `fuzzer/tests/`.

---

### 1. Read the folder

**Files:** `fuzzer/src/{samples.rs (new),lib.rs,cli.rs}`,
`fuzzer/tests/{samples.rs (new),cli.rs}`.

**Gives:** `samples::load(dir: &Path, max_len: usize) -> Result<Vec<Vec<u8>>, String>`;
`Options::samples: Option<PathBuf>`.

- [x] Tests (`tests/samples.rs`):
  - `shortest_first_then_by_name`: files `b`=`22`, `a`=`33`, `z`=`1` load as
    `1`, `33`, `22`.
  - `subfolders_and_dot_files_are_skipped`.
  - `bytes_are_kept_as_they_are`: a final newline and bytes that are not
    UTF-8 come back unchanged.
  - `a_missing_folder_is_an_error` and `a_folder_without_samples_is_an_error`:
    the message names the folder.
  - `a_sample_longer_than_max_len_is_an_error`: 65 bytes at `max_len` 64; the
    message has the file's name and `--max-len 65`. With two too long, it
    gives the longest, so that one correction is enough. Exactly 64 is fine.
- [x] Tests (`tests/cli.rs`): `--samples DIR` is read; it is `None` in
  `defaults`; without `--guided` the error says `--samples needs --guided`.
- [x] `load`: lengths come from the file's metadata, checked before any file
  is read, so a huge file is refused and not loaded.
- [x] `cli.rs`: the option, the error, and a line in `USAGE`.
- [x] Check: `scripts/test`.

### 2. Run them first

**Files:** `fuzzer/src/{fuzz.rs,guided.rs}`, `fuzzer/tests/{guided.rs,fuzz.rs}`.

**Gives:** `Config::samples: Vec<Vec<u8>>` (dumb mode ignores it);
`GuidedStats::samples: SampleStats`, where
`SampleStats { run: u64, kept: u64 }`.

- [x] **Before changing the loop**, test `without_samples_nothing_changes`: a
  hash of the first 1,000 inputs of seed 1 on `Funnel` equals a constant
  taken from today's code. It must pass both before and after.
- [x] Tests (`tests/guided.rs`):
  - `samples_run_first_in_order`: the target's first inputs are the samples.
  - `a_sample_with_nothing_new_is_not_kept`: of two samples reaching the same
    edges, the first joins; `run` is 2, `kept` is 1. The same for two equal
    samples.
  - `a_crashing_sample_is_saved_but_not_kept`: it is in `out/crashes/` and
    `GuidedStats::crashes`, not in the corpus.
  - `a_sample_that_times_out_is_counted`: `timeouts` is 1 and the next sample
    still runs.
  - `iterations_can_stop_it_among_the_samples`: 5 samples, 3 iterations: 3
    runs, and `run` is 3.
  - `covering_every_edge_with_samples_ends_the_run`.
  - `entries_are_equally_likely_until_the_first_find`: two kept samples of
    16 `a`s and 16 `b`s, then 3,000 runs with no new edge. Told apart by
    their most common byte, each is changed in 25 to 35% of runs (half would
    go to the newest under today's rule).
  - `after_the_first_find_the_newest_gets_half`: a new edge on a later run;
    from there the new entry is changed in over 45% of runs.
- [x] `guided.rs`: run number `n` (from 0) uses `cfg.samples[n]` while there
  is one, and draws no random numbers for it. The parent is picked evenly
  while there are samples and no input made by the fuzzer has joined the
  corpus; after that, today's rule.
- [x] Check: `scripts/test`.

### 3. The option, end to end, and the cJSON samples

**Files:** `fuzzer/src/{main.rs,summary.rs}`, `targets/cjson/samples/` (8 new
files), `fuzzer/tests/{main.rs,summary.rs,cjson.rs}`, `README.md`,
`targets/cjson/README.md`.

**Uses:** everything Tasks 1 and 2 give.
**Gives:** `write_guided_summary(out, seed, command, guided, samples: Option<&Path>)`.

- [x] Samples, with no final newline: `empty-object` `0{}`, `key` `0{"a":1}`,
  `nested` `0{"a":{"b":2},"c":[]}`, `array` `0[1,"b",[2]]`, `words`
  `0[true,false,null]`, `string` `0"text"`, `number` `0-12.5e3`, `minify`
  `1{ "a" : [1, 2] }`.
- [x] Test (`tests/cjson.rs`) `the_samples_run_clean_and_reach_the_lookups`:
  loaded with `samples::load` at 64; there are 8; none crashes; none holds
  `\`, `//` or `/*`; together they reach `cJSON_GetObjectItem`,
  `cJSON_HasObjectItem` and `cJSON_strcasecmp`.
- [x] Tests (`tests/summary.rs`): `samples` is
  `{"dir": "...", "run": 8, "kept": 6}` when given; the key is absent when not.
- [x] Tests (`tests/main.rs`): a run with two samples prints
  `samples: 2 run, ` and has them in `summary.json`; a run without prints no
  `samples:`; a folder that is missing exits 1, names it, and leaves no
  `summary.json`.
- [x] `main.rs`: load after `--out` is created and before the target starts.
  The line is printed by the status-line run once the last sample has run,
  never with `--live`.
- [x] `README.md`: the option in the table, and a cJSON command with it.
  `targets/cjson/README.md`: what the samples are, and that known bugs found
  with them do not count.
- [x] Check: `scripts/test`.

### 4. The runs

- [x] By hand (Brody): the samples alone (`--samples targets/cjson/samples
  --iterations 8`), then `--guided --samples targets/cjson/samples
  --duration 99` with seeds 1 to 5, each into its own `--out`. **Each seed
  must cover more edges than the samples alone and more than it did without
  them (201, 229, 211, 222, 218), and reach the three key lookups.** If one
  does not: diagnose, improve the fuzzer in general, and run all five again.
- [x] Spec **Results**: edges, functions reached, speed and anything found,
  beside the numbers without samples.
- [x] `TODO.md` updated. Check: `scripts/test`.

## Review Focus

1. **A sample saved by an editor**, which ends in a newline: used as it is
   (Task 1, `bytes_are_kept_as_they_are`).
2. **A folder with other things in it**, such as `.DS_Store` or a subfolder:
   skipped (Task 1, `subfolders_and_dot_files_are_skipped`).
3. **A huge file in the folder**: refused without being read (Task 1,
   `a_sample_longer_than_max_len_is_an_error`).
4. **A sample that hangs or crashes the target**: counted, and the run goes on
   (Task 2, the two tests for it).
5. **The same sample twice**: kept once (Task 2,
   `a_sample_with_nothing_new_is_not_kept`).

## Done when

- [x] `scripts/test` passes locally and in CI (2026-12-21).
- [x] Seeds 1 to 5 meet the rule in Task 4.
- [x] **Results** are filled in.
