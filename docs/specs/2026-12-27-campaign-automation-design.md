<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Campaign automation — short design

## Intent / why

Running a baseline campaign today means typing the long `dumbfuzz` command once
per seed —

```
dumbfuzz --guided --samples targets/cjson-current/samples --seed S \
  --duration 300 --out <scratch>/sS -- targets/cjson-current/cjson-current-cov
```

— for seeds 1–5, then reading each `sS/summary.json` by hand and assembling the
per-seed Markdown table and a factual summary for the target's README. That
loop and tabulation were scripted ad-hoc in scratch and thrown away twice (the
current-ngiflib and current-cJSON baselines). This replaces that with one
committed command that fills in the long invocation from a target name and
prints the finished table, so writing up a baseline is `scripts/campaign
<target>`.

## Goals

- Turn the whole campaign into one short command: name a target, get the
  Results table.
- Emit the README `## Results` Markdown table (per-seed) plus one factual
  summary line aggregating the seeds — no hand tabulation.
- Fill in the long `dumbfuzz` invocation from the target-directory convention
  (`targets/<name>/<name>-cov`, `targets/<name>/samples/`).
- Be re-runnable to re-format an existing run's output without re-fuzzing.

## Non-goals

- No stored baseline, no regression detection, no pass/fail verdict. This is a
  convenience + write-up tool, not a watchdog. (A future regression harness is
  a separate TODO item, not this.)
- No interpretive prose. The tool never drafts the "holds up / found a
  weakness, tightly clustered…" paragraph — that read of the numbers stays
  something a human writes. The tool emits only mechanical facts.
- Not run by CI / `scripts/test` as a real campaign: a campaign is ~25 min and
  machine-variable. (Its fast *formatter* is testable and may be; the fuzzing
  is not.)

## Anti-goals (what would make this a failure even if it ran)

- A table whose numbers disagree with the `summary.json` files it read.
- A summary line that reports "0 crashes" when a seed crashed — the tool must
  surface crashes loudly, never bury them.
- Silent dependence on a target existing/building: a bad target name or a
  missing `samples/` must fail with a clear message, not a garbled run.

## Constraints

- SPDX headers (`#` style) on the new script.
- Bash around the existing `dumbfuzz` release binary, in the style of
  `scripts/test` and the target `test.sh`s. No change to `fuzzer/src`.
- Parse `summary.json` with `jq` (present, 1.8.1) — reading our own JSON, so no
  untrusted-input handling needed.
- Deterministic given the seeds: the printed table carries the seed column, so
  the run reproduces.
- Must build the target first (`make -s -C targets/<name>`), like `test.sh`.

## Approaches considered

- **(chosen) One project-level `scripts/campaign <target> [seeds] [duration]`.**
  Relies on the target convention so a single shared script serves every
  target. Defaults: seeds `1..=5`, duration `300`. Example:
  `scripts/campaign cjson-current` or `scripts/campaign cjson-current 3 60`.
- **Per-target `targets/<name>/campaign.sh`** (like `test.sh`): rejected — it
  copies the identical seed loop into every target; the naming convention makes
  one shared script strictly better.
- **A Rust `dumbfuzz --campaign` subcommand**: rejected — it tangles multi-run
  orchestration and Markdown formatting into the single-run fuzzer, far more
  code for what is a loop plus a table. Bash around `dumbfuzz` matches the
  project.

## The how (decided)

Interface:

```
scripts/campaign <target> [seeds] [duration]      # run then print the table
scripts/campaign --format <dir>                   # just re-print the table from an existing run dir
```

- `<target>`: directory name under `targets/` (e.g. `cjson-current`). The
  script derives binary `targets/<target>/<target>-cov` and, if it exists,
  `--samples targets/<target>/samples`.
- `seeds`: a count N → seeds `1..=N`. Default 5. (My call: a count, matching how
  every baseline so far used seeds 1–N; a seed *list* was never needed.)
- `duration`: seconds per seed. Default 300.
- Run output: each seed writes to `<out>/s<seed>/` where `<out>` defaults to a
  fresh `mktemp -d` (its path printed at the end so crashes stay inspectable),
  overridable with the `CAMPAIGN_OUT` env var when you want to keep it. (My
  call: ephemeral by default — the table is the durable artifact; `CAMPAIGN_OUT`
  is the escape hatch, so no `.gitignore` churn.)
- `--format <dir>`: skips fuzzing, reads `<dir>/s*/summary.json`, prints the
  table. This is the seam that makes the formatter testable with canned
  fixtures and lets you re-tabulate a finished run.

Output — the exact README Results table, columns matching the existing ones:

```
| seed | runs | runs/s | edges | corpus | crashes |
|---|---|---|---|---|---|
| 1 | 174,609 | 582 | 299 / 816 | 64 | 0 |
...
```

mapping `runs`=`execs`, `runs/s`=`execs_per_sec` (rounded to integer),
`edges`=`edges_covered / edges_total`, `corpus`=`corpus_len`,
`crashes`=`crashes`. Then one factual summary line, e.g.:

```
5 seeds, ~877,000 inputs, 282–311 / 816 edges, 0 crashes (0 timeouts, 0 OOM).
```

If any seed had crashes/timeouts/OOM, the summary line states the totals and the
script prints the run dir path prominently. Exit status is 0 regardless (a
reporting tool, not a gate) unless a run itself failed to execute.

Verification:

- A **fast formatter test** (seconds, no fuzzing): point `scripts/campaign
  --format` at a small fixture dir of hand-written `summary.json` files and
  assert the emitted table and summary line. This is fast and deterministic, so
  it belongs in `scripts/test`.
- The full run path is verified by a **manual smoke** — `scripts/campaign cjson
  1 2` (1 seed, 2 s) — recorded in the plan, not added to CI.

## Left to the builder

- Exact `jq` expressions and number formatting (thousands separators in the
  table like the existing README; the edge range in the summary).
- Fixture contents and the test's location/shape within `scripts/test`.
- Argument-parsing niceties (`--format` detection, defaults, error messages for
  a missing target or `dumbfuzz` binary).
- Whether `--format` and the live run share one formatter function in the
  script (preferred) or duplicate.
