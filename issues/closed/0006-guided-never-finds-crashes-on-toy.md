---
id: ISSUE-0006
title: Guided mode finds no crashes on toy-cov in 5 minutes; never covers every edge
status: closed          # open | in-progress | closed
opened: 2026-11-03
closed: 2026-11-04
related: docs/plans/2026-10-28-coverage-guided-fuzzer.md (Tasks 4-6); spec success criterion 1
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

While choosing a seed for Task 6's end-to-end test, a prototype of
`dumbfuzz --guided -- targets/toy/toy-cov` (in scratch, not committed) ran:

| Seed | Runs | Time | Edges | Crashes |
|---|---|---|---|---|
| 1 | ~57,000 | ~5 min | 13/15 | 0 |
| 2 | ~34,000 | ~2.5 min | 11/15 | 0 |

Speed is as planned (~190-240 runs/sec). But it found no crash, not even
the easy overflow that dumb mode finds at run 626, and since it never
covers every edge it would never stop by itself.

Likely cause (not yet confirmed by experiment): the corpus only keeps
inputs that reach new code, and in the toy those are short (`F`, `FU`,
`B`, ...). `mutate` adds at most 4 bytes per run, so a 9-byte input
starting with `B` (the overflow) is almost never built. Dumb mode's
random inputs of up to 64 bytes hit it about 1 in 300. Climbing `FUZZ` one
byte at a time is also slow: stuck at 13/15 after 5 minutes.

Spec success criterion 1 (finds the use-after-free and stops by itself in
under 5 minutes) is not met as designed.

## Investigation (2026-11-03)

Diagnostic (2 min per seed, edge first-run by toy line): the overflow
edge (line 25) was never reached on either seed; the `FUZZ` climb reached
line 30 by ~2,000-3,900 runs and line 31 by ~6,500 on seed 1 only.
Corpus entries were at most 5 bytes. Two root causes:
1. The 9-byte overflow is unreachable: entries stay short and a mutation
   adds at most 4 bytes.
2. Each letter of `FUZZ` needs the one right parent out of the whole
   corpus (~1 in 9) and the exact byte at the exact place (~1 in 4,000).

Fixes measured one at a time (real `toy-cov`, 90 s, seeds 1 and 2):

| Fix | Overflow found | `FUZZ` found |
|---|---|---|
| A: 1 run in 10 a fresh random input | both seeds | neither |
| C: newest entry half the time | neither | seed 2 |
| A + C | both | seed 1 (stopped by itself) |

Simulated in memory on 100 seeds (runs to cover every edge):

| Variant | Finish | Median | 90% within |
|---|---|---|---|
| as built | 2 | - | - |
| A | 94 | 66,400 | 134,500 |
| A + C | 100 | 27,100 | 61,600 |
| A + C + D (1-2 edits) | 100 | 23,600 | 47,000 |

Brody chose A + C + D. With it, real `toy-cov`, seed 1: both bugs, all
15 edges, stopped by itself after 9,282 runs in 57.5 s (161 runs/sec).

## Done when

- [x] A fix is chosen and the spec/plan updated
- [x] A test shows guided mode finds both bugs on toy-cov and stops by itself
      (Task 6's end-to-end test; the fix's own tests pass: `LongOnly`,
      `DeepFunnel`, `at_most_two_edits`)
- [x] Measured: runs and time to stop with the end-to-end test's seed
      (seed 1: 9,282 runs, 57.5 s, in scratch; recheck in Task 6)

## Resolution

Fixed by A + C + D (commit 0efa94e): 1 run in 10 is a fresh random input,
the newest corpus entry is the parent half the time, and `mutate` stacks
1-2 edits. Tests: `inputs_too_long_to_build_by_mutation_still_get_tried`,
`climbs_a_deep_funnel_in_far_fewer_runs`, `at_most_two_edits`.

Confirmed end to end in Task 6: `guided_finds_fuzz_and_stops_by_itself`
passes in `scripts/test`. By hand, `dumbfuzz --guided --seed 1 --
targets/toy/toy-cov` found both bugs (3 heap-buffer-overflow, 1
heap-use-after-free), covered 15/15 edges, and stopped by itself after
9,282 runs in 29.7 s (312 runs/sec). Spec criterion 1 asked for under 5
minutes.
