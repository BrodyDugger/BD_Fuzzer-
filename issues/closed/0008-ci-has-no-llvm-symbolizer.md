---
id: ISSUE-0008
title: CI fails three report tests: no llvm-symbolizer on the ubuntu-latest runner
status: closed          # open | in-progress | closed
opened: 2026-11-09
closed: 2026-11-09
related: .github/workflows/test.yml; spec "Testing" (CI note); plan Task 8
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

After Task 8b, `scripts/test` passes in the dev container but CI fails:

- `tests/cli.rs: guided_writes_a_report`
- `tests/report.rs: symbolize_maps_toy_guards_to_toy_lines`
- `tests/toy.rs: guided_finds_fuzz_and_stops_by_itself`

All three end with
`report: cannot run llvm-symbolizer: No such file or directory (os error 2)`.
CI runs on a plain `ubuntu-latest` runner, not the dev container: it has
clang (the toy and fixtures build and fuzz fine; the guided end-to-end run
covered 15/15 edges at up to 486 runs/sec) but not `llvm-symbolizer`.
`report_failure_exits_1_but_keeps_the_summary`, which expects it missing,
passed.

The spec planned for this: "If `pc-table` coverage or `llvm-symbolizer` is
missing on the runner, add an install step to the workflow."

## Done when

- [x] `.github/workflows/test.yml` installs `llvm` (which provides
      `llvm-symbolizer`) before `scripts/test`
- [x] CI is green, including the three tests above

## Resolution

Added an "Install llvm-symbolizer" step (`sudo apt-get install -y llvm`)
before `scripts/test` in `.github/workflows/test.yml`, as the spec planned
for this case. CI is green, including the three tests above. No fuzzer code
changed; without the tool a run still exits 1 with a clear message
(`report_failure_exits_1_but_keeps_the_summary`).
