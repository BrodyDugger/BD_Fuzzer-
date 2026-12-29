# Campaign automation Implementation Plan


**Goal:** One command, `scripts/campaign <target>`, that runs a multi-seed guided campaign for a target and prints the README Results table plus a factual summary line.

**Architecture:** A single bash script wrapping the existing `dumbfuzz` release binary. A pure formatter reads a directory of per-seed `summary.json` files and emits the Markdown table + summary line; the run path builds the target, loops `dumbfuzz` over seeds `1..=N`, then calls that same formatter. The formatter is exercised in `scripts/test` with committed fixtures; the slow run path is verified by a manual smoke, never in CI.

**Tech Stack:** Bash, `jq` 1.8.1, the existing `fuzzer/target/release/dumbfuzz`, GNU make.

**Spec:** `docs/specs/2026-12-27-campaign-automation-design.md`

## Global Constraints

- SPDX headers on the new script: `# SPDX-FileCopyrightText: 2026 Brody Dugger` / `# SPDX-License-Identifier: MIT`.
- Bash around `dumbfuzz`, in the style of `scripts/test` and the target `test.sh`s (`set -euo pipefail`). No change to `fuzzer/src`.
- Parse `summary.json` with `jq` (reading our own JSON — no untrusted-input handling needed).
- The printed table carries the seed column, so a run reproduces from it.
- The run path builds the target first: `make -s -C targets/<target>`.
- A real campaign (~25 min, machine-variable) is **never** run by `scripts/test`/CI; only the fast formatter is.
- Table columns and mapping, verbatim from the spec: `| seed | runs | runs/s | edges | corpus | crashes |`, where `runs`=`execs`, `runs/s`=`execs_per_sec` rounded to integer, `edges`=`edges_covered / edges_total`, `corpus`=`corpus_len`, `crashes`=`crashes`; integers over 999 shown with thousands separators (e.g. `174,609`).

## Review Focus

- **A seed that crashed:** the summary line must report the real crash/timeout/OOM totals and the script must point to the run dir — never print "0 crashes" when a seed crashed. → Task 1 `crashes` fixture.
- **Partial / non-contiguous run dir:** a dir missing a seed's `summary.json`, or with seeds `s1,s3` but no `s2`, must still produce a well-formed table of the seeds present (sorted), not crash or misalign. → Task 1 `partial` fixture.
- **Number formatting:** thousands separators in the table and an edge *range* (`min–max / total`) and `~`-rounded total inputs in the summary, matching the existing README style. → Task 1 formatter test assertions.
- **Bad target name / missing binary:** `scripts/campaign nope` or a target that did not build must fail with a clear message and non-zero exit, not a garbled `dumbfuzz` invocation. → Task 2 error-path check.
- **Missing `samples/` dir:** a target without `targets/<name>/samples/` must run guided *without* `--samples`, not fail. → Task 2 (path-derivation step).

---

### Task 1: The formatter (`scripts/campaign --format <dir>`)

**Files:**
- Create: `scripts/campaign` (executable; this task adds the arg dispatch + the `--format` path + the shared formatter)
- Create: `scripts/testdata/campaign/clean/s1/summary.json`, `.../clean/s2/summary.json` (fixtures, committed)
- Create: `scripts/testdata/campaign/crashes/s1/summary.json` (fixture with a non-zero `crashes`)
- Create: `scripts/testdata/campaign/partial/s1/summary.json`, `.../partial/s3/summary.json` (gap at s2)
- Create: `scripts/testdata/campaign/clean.expected` (the exact expected stdout for the `clean` fixture)
- Modify: `scripts/test` (append a fast formatter check)

**Interfaces:**
- Produces: `scripts/campaign --format <dir>` → prints to stdout the Markdown table (one row per `<dir>/s<N>/summary.json`, seeds ascending) followed by a blank line and one factual summary line. Exit 0 on success; exit non-zero with a message if `<dir>` has no `s*/summary.json`.
- Summary line format (exact): `N seeds, ~<sum execs rounded to nearest 1,000, grouped> inputs, <min edges_covered>–<max edges_covered> / <edges_total> edges, <sum crashes> crashes (<sum timeouts> timeouts, <sum out_of_memory> OOM).` When `N==1` the edge field is a single number, not a range.

- [ ] **Step 1: Write the fixtures.** Hand-write small `summary.json` files with the real field set (`execs`, `execs_per_sec`, `edges_covered`, `edges_total`, `corpus_len`, `crashes`, `timeouts`, `out_of_memory`, `seed`). `clean/s1` and `clean/s2` with 0 crashes and distinct edge counts; `crashes/s1` with `crashes: 2`; `partial/s1` and `partial/s3` (no `s2`). Write `clean.expected` as the exact table+summary those two produce.

- [ ] **Step 2: Write the failing formatter check in `scripts/test`.** Append a block that:
  - runs `scripts/campaign --format scripts/testdata/campaign/clean` and asserts its stdout equals `scripts/testdata/campaign/clean.expected` (adds `scripts/test: campaign formatter` to `failed` on mismatch);
  - runs `--format .../crashes` and asserts the summary line contains `2 crashes`;
  - runs `--format .../partial` and asserts the table has exactly two data rows, for seeds 1 and 3.

- [ ] **Step 3: Run it to watch it fail.**
Run: `./scripts/test`
Expected: the campaign-formatter check fails (script missing / no output), the final line names it. (Nothing else regresses.)

- [ ] **Step 4: Implement `scripts/campaign`** with: SPDX header, `set -euo pipefail`; arg dispatch so `--format <dir>` calls a `format_run <dir>` function and exits. `format_run` globs `<dir>/s*/summary.json`, sorts by the numeric seed, emits the header rows and one row per seed via `jq -r` (one `jq` invocation per file is fine), formats integers >999 with thousands separators (`printf "%'d"` under `LC_ALL=C.UTF-8`/`en_US.UTF-8`, builder's choice of locale that groups), rounds `execs_per_sec` with `printf "%.0f"`, then prints the blank line and the summary line per the Interfaces format. Error + non-zero exit if no `summary.json` found.

- [ ] **Step 5: Run to green.**
Run: `./scripts/test`
Expected: `All tests pass` (campaign-formatter check included).

- [ ] **Step 6: Commit**
```bash
git add scripts/campaign scripts/testdata/campaign scripts/test
git commit -m "campaign: --format reads a run dir into the README Results table"
```

---

### Task 2: The run path (`scripts/campaign <target> [seeds] [duration]`)

**Files:**
- Modify: `scripts/campaign` (add the run path that builds, loops `dumbfuzz`, then calls `format_run`)

**Interfaces:**
- Consumes: `format_run <dir>` from Task 1.
- Produces: `scripts/campaign <target> [seeds] [duration]` — derives `BIN=targets/<target>/<target>-cov` and `SMP=targets/<target>/samples` (passed as `--samples` only if the dir exists); `seeds` (default 5) → runs seeds `1..=seeds`; `duration` (default 300) seconds each; out dir = `${CAMPAIGN_OUT:-$(mktemp -d)}`, each seed to `<out>/s<seed>/`. Builds `make -s -C targets/<target>` first, runs `dumbfuzz --guided [--samples SMP] --seed S --duration D --out <out>/sS -- BIN` per seed, then prints `format_run <out>` and, last, the `<out>` path (and a loud note if any seed crashed).

- [ ] **Step 1: Implement the run path** in `scripts/campaign` (the non-`--format` branch). Validate: a `<target>` argument is given and `targets/<target>/` exists, else error + exit 2; after `make`, the `<target>-cov` binary exists, else error + exit 1. Derive paths per Interfaces; add `--samples` only when `samples/` exists. Loop the seeds, then call `format_run "$out"`, then echo the out dir path.

- [ ] **Step 2: Error-path check (fast).**
Run: `./scripts/campaign nope-not-a-target; echo "exit=$?"`
Expected: a clear message naming the missing target and `exit=2`; no `dumbfuzz` invocation.

- [ ] **Step 3: Manual smoke (real run, tiny budget).**
Run: `./scripts/campaign cjson 1 2`
Expected: builds `cjson`, runs one 2-second guided seed, prints a one-row table with the right columns and a `1 seeds, …` summary line, then the out-dir path. (Not added to CI.)

- [ ] **Step 4: Commit**
```bash
git add scripts/campaign
git commit -m "campaign: run path — name a target, get the Results table"
```

---

### Task 3: Document it

**Files:**
- Modify: `TODO.md` (check off "Campaign automation", add a dated Done entry)
- Modify: `scripts/campaign` (a usage comment block at the top) — or confirm Task 1/2 already added it

- [ ] **Step 1: Add a top-of-file usage comment** to `scripts/campaign` if not already present: the two invocation forms, the defaults, the `CAMPAIGN_OUT` env var, and that a real campaign is slow and not run by CI.

- [ ] **Step 2: Update `TODO.md`:** change `- [ ] Campaign automation` to `- [x]`, and add a Done entry dated 2026-12-27 linking the spec, the plan, and `scripts/campaign`, noting the formatter is tested in `scripts/test` and a real campaign stays out of CI.

- [ ] **Step 3: Verify** `./scripts/test` → `All tests pass`.

- [ ] **Step 4: Commit**
```bash
git add scripts/campaign TODO.md
git commit -m "campaign: usage doc + TODO done entry"
```
