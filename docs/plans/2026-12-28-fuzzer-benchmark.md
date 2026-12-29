<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Fuzzer Benchmark Implementation Plan


**Goal:** Measure dumbfuzz against libFuzzer and AFL++ on the clean current targets, on even footing, by replaying each engine's corpus through one neutral llvm-cov yardstick.

**Architecture:** New Makefile rules build three engine binaries + one coverage-measure binary per target from the *same* harness and pinned source. A new `scripts/benchmark` (sibling of `scripts/campaign`) builds, runs each engine for N trials with the shared seeds + dictionary, replays corpora through the yardstick, and prints a comparison table. No changes to the Rust fuzzer.

**Tech Stack:** bash, clang/llvm-cov/llvm-profdata 21, AFL++ 5.04a, jq, Make.

**Spec:** [docs/specs/2026-12-28-fuzzer-benchmark-design.md](../specs/2026-12-28-fuzzer-benchmark-design.md)

## Global Constraints

- All engines drive the **same** `targets/<t>/harness.c` (`LLVMFuzzerTestOneInput`), the **same** pinned source via the existing vendor + checksum rules (never re-vendor or fork), the **same** seeds `targets/<t>/samples/`, and the **same** dictionary `targets/<t>/dict` (libFuzzer `-dict=`, AFL++ `-x`, dumbfuzz `--dict`).
- The coverage-measure binary instruments **only** the vendored library file (`vendor/cJSON.c` / `vendor/ngiflib.c`), mirroring the existing `*-cov` rule.
- Headline metric: llvm-cov **region** coverage of that vendored file; also report lines and functions; aggregate as **median + [min–max]** over N trials. Throughput (execs/sec) is context only; crashes expected 0, recorded if seen.
- A live benchmark is slow + machine-variable, so it is **never run by `scripts/test`** — only fast formatter / parser / dry-run checks against canned fixtures (the `scripts/campaign` pattern).
- Defaults, env-overridable like the campaign: `BENCH_TRIALS=3`, `BENCH_DURATION=300`, both current targets, all three engines. `BENCH_OUT`, `BENCH_DRY_RUN` as in the campaign.
- This project adds **no Rust code**, so no `fuzzer/tests/` changes; shell behavior is tested through `scripts/test`.
- The write-up reports whatever the runs show, including dumbfuzz losing.

## Review Focus

- **A corpus input that makes the coverage binary exit non-zero mid-replay** — `cov_row` must still merge whatever profile exists and return a row, not abort the whole benchmark. *(Task 2: guard + test with a stub binary that exits non-zero.)*
- **An engine that produces an empty corpus** (e.g. AFL fails to start) — the row/table must degrade to the seeds-only coverage or 0, never divide-by-zero or print a blank denominator. *(Task 3: fixture row with 0 covered; Task 2: seeds are always replayed.)*
- **A target with no `dict` or no `samples`** — the benchmark must error clearly and stop (even footing depends on both), not silently run degraded. *(Task 4: guard + dry-run test against a target lacking a dict.)*
- **A single or empty `.profraw` merge** — `llvm-profdata merge` of one input's profile must still yield usable profdata. *(Task 2: the basic `cov_row` test runs exactly one input.)*
- **AFL++ refusing to run non-interactively** (missing `core_pattern`/cpufreq handling) — `scripts/benchmark` must export the needed `AFL_*` env so a fresh-container run completes unattended. *(Task 4: the AFL smoke step runs AFL for real for a few seconds.)*

---

### Task 1: Per-target engine + coverage build rules

**Files:**
- Modify: `targets/cjson-current/Makefile`, `targets/ngiflib-current/Makefile`
- Test: via `make` + a one-shot execution (no new test file)

**Interfaces:**
- Produces: three new `make` targets per target, named `<t>-libfuzzer`, `<t>-afl`, `<t>-cov-measure` (e.g. `cjson-current-libfuzzer`), each a runnable binary built from the target's own `harness.c` + vendored source + existing vendor/checksum prerequisites. Not built by `all`.

- [ ] **Step 1 (RED): confirm the rule is absent.**
  Run: `make -C targets/cjson-current cjson-current-libfuzzer -n`
  Expected: `No rule to make target` (or "Nothing to be done" is a FAIL — the rule must not exist yet).

- [ ] **Step 2: add the three rules to `cjson-current/Makefile`.**
  - `cjson-current-libfuzzer`: `clang -O1 -g -fsanitize=fuzzer,address -I. harness.c vendor/cJSON.c -lm -o $@` (depends on `vendor/cJSON.c vendor/cJSON.h harness.c`).
  - `cjson-current-afl`: same inputs, compiler `afl-clang-fast -O1 -g -fsanitize=fuzzer -I. … -lm -o $@`, built with `AFL_USE_ASAN=1` in the recipe environment.
  - `cjson-current-cov-measure`: `clang -O0 -g -fsanitize=fuzzer -fprofile-instr-generate -fcoverage-mapping -I. harness.c vendor/cJSON.c -lm -o $@` (coverage mapping applies to the whole build; the report filters to `vendor/cJSON.c`).
  - Add all three to a `.PHONY`-free explicit list and to `clean`.

- [ ] **Step 3: mirror the rules in `ngiflib-current/Makefile`** with `vendor/ngiflib.c`/`vendor/ngiflib.h` and names `ngiflib-current-{libfuzzer,afl,cov-measure}`. Match that Makefile's existing flags/`-lm` usage.

- [ ] **Step 4 (GREEN): build and smoke-run each of the six binaries.**
  Run (per target): `make -C targets/cjson-current cjson-current-libfuzzer cjson-current-afl cjson-current-cov-measure`
  Expected: all build, exit 0.
  Then smoke each: run the libfuzzer/cov binaries on one sample (`./bin targets/.../samples/<one>` style, bounded by `-runs=1` for libfuzzer; the afl binary built OK is enough — it is exercised for real in Task 4).
  Expected: exits without a build/link error.

- [ ] **Step 5: commit.** `git add targets/*/Makefile` → `feat(bench): per-target libFuzzer/AFL++/coverage build rules`

---

### Task 2: Coverage measurement — `parse_cov_export` + `cov_row`

**Files:**
- Create: `scripts/benchmark` (new file; this task writes its header + these two functions)
- Create: `scripts/testdata/benchmark/export-sample.json` (canned llvm-cov export)
- Modify: `scripts/test` (one check)

**Interfaces:**
- Produces:
  - `parse_cov_export <export.json> <lib-basename>` → prints one TSV line `regions_cov<TAB>regions_tot<TAB>lines_cov<TAB>lines_tot<TAB>funcs_cov<TAB>funcs_tot`, reading the `files[]` entry whose filename ends in `<lib-basename>`. Pure (jq over a file).
  - `cov_row <cov-binary> <lib-basename> <profdata-path> <input...>` → replays the inputs through `<cov-binary>` (`LLVM_PROFILE_FILE`), merges to `<profdata-path>`, runs `llvm-cov export -summary-only`, pipes through `parse_cov_export`, prints the TSV row. Tolerates a non-zero replay exit (merges whatever profile exists).

- [ ] **Step 1 (RED): write the CI check and a fixture, watch it fail.**
  Add to `scripts/test` (near the campaign checks): source-free invocation is impossible for a function, so call the script in a parse-only mode — `scripts/benchmark --parse-cov <fixture> cJSON.c`.
  Fixture `export-sample.json`: minimal llvm-cov export with one `data[0].files[]` entry, filename `".../vendor/cJSON.c"`, `summary.regions={covered:900,count:1950}`, `lines={covered:1000,count:2263}`, `functions={covered:40,count:113}`.
  Check: `[ "$(scripts/benchmark --parse-cov scripts/testdata/benchmark/export-sample.json cJSON.c)" = $'900\t1950\t1000\t2263\t40\t113' ]`.
  Run: `scripts/test` (or just the new check lines).
  Expected: FAIL — `scripts/benchmark` does not exist / unknown flag.

- [ ] **Step 2 (GREEN): create `scripts/benchmark`** with the SPDX header, `set -uo pipefail`, `cd` to repo root, a `--parse-cov <json> <lib>` dispatch that calls `parse_cov_export`, and implement `parse_cov_export` (jq: `.data[0].files[] | select(.filename|endswith($lib)) | [.summary.regions.covered,.summary.regions.count,.summary.lines.covered,.summary.lines.count,.summary.functions.covered,.summary.functions.count] | @tsv`). Implement `cov_row` too (replay + `llvm-profdata merge -sparse` + `llvm-cov export … -summary-only` → `parse_cov_export /dev/stdin`), with the non-zero-exit guard.

- [ ] **Step 3 (GREEN): run the check.**
  Run: `scripts/test` (the parse check).
  Expected: PASS.

- [ ] **Step 4: commit.** `git add scripts/benchmark scripts/testdata/benchmark/export-sample.json scripts/test` → `feat(bench): llvm-cov export parsing and corpus replay (cov_row)`

---

### Task 3: Aggregation + table formatter + `--format`

**Files:**
- Modify: `scripts/benchmark` (add `format_run` + `--format` dispatch)
- Create: `scripts/testdata/benchmark/run/cjson-current/rows.tsv`, `.../ngiflib-current/rows.tsv`, and `scripts/testdata/benchmark/run.expected`
- Modify: `scripts/test` (one check)

**Interfaces:**
- Consumes: a run dir laid out as `<dir>/<target>/rows.tsv`, each line `engine<TAB>trial<TAB>regions_cov<TAB>regions_tot<TAB>lines_cov<TAB>lines_tot<TAB>funcs_cov<TAB>funcs_tot` (written by Task 4; the TSV row shape is Task 2's `cov_row` output prefixed with `engine` and `trial`).
- Produces: `format_run <dir>` prints, per target, a markdown table with one row per engine — region coverage `median [min–max] / total`, plus line and function medians — then a factual summary line. `scripts/benchmark --format <dir>` calls it.

- [ ] **Step 1 (RED): fixtures + CI check, watch it fail.**
  `run/cjson-current/rows.tsv`: three engines × three trials with hand-chosen covered values (include one trial where an engine has `0` covered, to exercise the empty-corpus path). `run/ngiflib-current/rows.tsv`: a smaller set. `run.expected`: the exact table+summary text.
  Check: `diff -u scripts/testdata/benchmark/run.expected <(scripts/benchmark --format scripts/testdata/benchmark/run 2>/dev/null)`.
  Run: `scripts/test`.
  Expected: FAIL — `--format` unknown.

- [ ] **Step 2: implement `format_run`** — for each `<dir>/*/rows.tsv`: group by engine, compute median (sorted middle) and min/max of `regions_cov`, medians of lines/funcs; `regions_tot` is constant per target (take from any row). Print the table + a summary line naming the leading engine by median regions (factual, no pass/fail). Add the `--format` dispatch.

- [ ] **Step 3 (GREEN): run the check.**
  Run: `scripts/test`.
  Expected: PASS (table matches the fixture, including the engine whose trial had 0 covered).

- [ ] **Step 4: commit.** `git add scripts/benchmark scripts/testdata/benchmark/run scripts/testdata/benchmark/run.expected scripts/test` → `feat(bench): trial aggregation and comparison table (--format)`

---

### Task 4: Run orchestration + dry-run + guards

**Files:**
- Modify: `scripts/benchmark` (run path, `run_engine`, main loop, `BENCH_DRY_RUN`, guards)
- Modify: `scripts/test` (dry-run + guard checks)

**Interfaces:**
- Consumes: Task 1 build rules, Task 2 `cov_row`, Task 3 `format_run`.
- Produces: `scripts/benchmark [targets...]` (default both current targets). For each target × engine × trial: run the engine for `BENCH_DURATION` with the shared seeds + dict, collect the corpus, call `cov_row` over **seeds ∪ corpus**, append `engine trial <row>` to `<out>/<target>/rows.tsv`; then `format_run <out>`. `BENCH_DRY_RUN=1` prints the per-(target,engine,trial) command plan and exits before building/running.

- [ ] **Step 1 (RED): dry-run + guard checks, watch them fail.**
  Add to `scripts/test`:
  - `plan=$(BENCH_DRY_RUN=1 BENCH_TRIALS=2 BENCH_OUT=OUT scripts/benchmark cjson-current 2>/dev/null)` then assert it contains all three engine invocations, each naming `-dict`/`-x`/`--dict dict` and `--duration`/`-max_total_time`/`-V`, and the shared `samples`.
  - Guard: `BENCH_DRY_RUN=1 scripts/benchmark toy 2>&1` exits non-zero and says the target has no `dict` (toy ships none).
  Run: `scripts/test`.
  Expected: FAIL — run path / guards absent.

- [ ] **Step 2: implement the run path.**
  - Guards: unknown target → error; `targets/<t>/dict` or `targets/<t>/samples` missing → error and stop.
  - Export AFL env in the script: `AFL_SKIP_CPUFREQ=1 AFL_NO_AFFINITY=1 AFL_I_DONT_CARE_ABOUT_MISSING_CRASHES=1`, and `ASAN_OPTIONS=detect_leaks=0:abort_on_error=1:symbolize=0` for the ASan builds.
  - `run_engine dumbfuzz|libfuzzer|afl <target> <trial> <out>`: build the needed binary via `make` (idempotent), run it for the budget from `samples` + `dict`, return the corpus path (`<out>/corpus`, the libFuzzer corpus dir, or `<out>/default/queue`). libFuzzer/dumbfuzz take `-seed=`/`--seed <trial>`; AFL uses its own entropy.
  - Main loop: build `<t>-cov-measure` once; for each engine × trial run then `cov_row "<t>-cov-measure" <lib> <profdata> samples/* <corpus>/*` → append row. Then `format_run`.
  - `BENCH_DRY_RUN`: print the plan, exit 0 (before any build).

- [ ] **Step 3 (GREEN): checks pass + a real micro-smoke.**
  Run: `scripts/test` (dry-run + guard checks).
  Expected: PASS.
  Then a real unattended smoke (NOT in `scripts/test`): `BENCH_TRIALS=1 BENCH_DURATION=3 BENCH_OUT=<scratch> scripts/benchmark cjson-current`.
  Expected: all three engines run (AFL completes non-interactively — Review Focus #5), `rows.tsv` has 3 rows, a table prints. Read it; confirm no engine row is blank.

- [ ] **Step 4: commit.** `git add scripts/benchmark scripts/test` → `feat(bench): end-to-end run orchestration with shared dict/seeds`

---

### Task 5: Real benchmark run + honest write-up

**Files:**
- Modify: `targets/cjson-current/README.md`, `targets/ngiflib-current/README.md` (Benchmark section)
- Modify: `docs/specs/2026-12-28-fuzzer-benchmark-design.md` (Results section)
- Modify: `TODO.md`

**Interfaces:**
- Consumes: the finished `scripts/benchmark`.

- [ ] **Step 1: run the real benchmark at defaults.**
  Run: `BENCH_OUT=<durable scratch> scripts/benchmark` (3 trials × 300 s × 2 targets × 3 engines, ~1.5 h). Use `CAMPAIGN`/background as convenient; keep the run dir.
  Expected: two tables (one per target), each with three engine rows, medians + ranges.

- [ ] **Step 2: record the result verbatim and honestly.**
  - Each target README gets a **Benchmark** section: the table, the exact `scripts/benchmark` command, the target commit, and a one-paragraph reading of where dumbfuzz lands (including a loss, stated plainly).
  - The design doc gets a dated **Results (2026-12-28)** section with the same tables + the headline verdict.
  - `TODO.md`: check off "Compare libFuzzer and AFL++ on the same target"; reconcile the stale "smoke-test cargo-fuzz/AFL++" short-term item (this subsumes it); add a dated Done entry linking spec/plan/`scripts/benchmark`.

- [ ] **Step 3 (verification): the write-up matches the run.**
  Re-print from the kept run dir: `scripts/benchmark --format <run-dir>` and diff the numbers against what the READMEs/spec now claim.
  Expected: identical. (verification — the claim equals the measured output.)

- [ ] **Step 4: commit.** `git add targets/*/README.md docs/specs/2026-12-28-fuzzer-benchmark-design.md TODO.md` → `docs(bench): dumbfuzz vs libFuzzer vs AFL++ results`

---

## Self-Review

- **Spec coverage:** engines/builds (Task 1), neutral yardstick + replay (Task 2), aggregation/table (Task 3), fairness wiring + run (Task 4), honest write-up (Task 5). `scripts/benchmark`, Makefile rules, CI formatter tests, READMEs/Results all present. ✓
- **Type/name consistency:** `cov_row` TSV (6 fields) ← `parse_cov_export`; `rows.tsv` line = `engine trial` + those 6 fields; `format_run` reads exactly that. Binary names `<t>-{libfuzzer,afl,cov-measure}` consistent across Tasks 1 and 4. ✓
- **Review Focus:** non-zero replay exit (T2 guard+test), empty corpus (T3 fixture row + T2 seeds-always), missing dict/samples (T4 guard+test), single-profraw merge (T2 basic test), AFL non-interactive (T4 real smoke). ✓
- **Proportion:** no dumbfuzz code; the plan is mostly interface + commands + expected output, not transcribed bodies. Each step yields one checkable result. ✓
