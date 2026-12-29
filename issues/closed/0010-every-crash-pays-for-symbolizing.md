---
id: ISSUE-0010
title: Every crash pays ~0.2 s for symbolizing its report
status: closed          # open | in-progress | closed
opened: 2026-12-20
closed: 2026-12-20
related: docs/plans/2026-12-18-cjson-harness.md (Task 2)
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

On a crash, ASan starts `llvm-symbolizer` to turn addresses into function
names and lines. Run by hand on `cjson-cov`: 16 ms for an input that does not
crash, 224 ms for `1"`, and 14 ms for `1"` with `symbolize=0`. So the lookup
is all of the extra cost, and it is paid again for crashes already seen.

It matters since the cJSON harness reaches `cJSON_Minify`, where a crash is
easy to hit: seed 1 crashed 176 times in 18,000 runs, against 6 before.

Every crash must still get its own complete report: bugs are told apart by
the functions and lines in it, and it is what is saved for the user.

## Done when

- [x] The fuzzer looks up names itself, once per place in the binary
- [x] For each kind of bug, a report says what ASan's own does
      (`forkserver.rs: reports_say_what_asans_own_do`)
- [x] Repeated crashes are fast (`forkserver.rs: a_repeated_crash_is_cheap`)
- [x] `scripts/test` passes

## Resolution

The fuzzing forkserver now runs the target with `symbolize=0`, and the new
`fuzzer/src/symbolize.rs` fills the names into each report, remembering every
place it has looked up. Each crash keeps its own report; only the lookup is
shared. If `llvm-symbolizer` is missing, reports stay without names, as
before. Dumb mode still lets ASan do it.

Tests: the two above (50 crashes at one place took 10.55 s before), and
`main.rs: crashes_are_saved_without_a_symbolizer`.

`guided_finds_the_cjson_overflow` (seed 1, 18,000 runs, 176 crashes, other
tests running beside it) went from 73.2 s to 35.3 s, 246 to 510 runs/s. The
crash and corpus files and every count were the same, and the saved report
differed only in process id and addresses.
