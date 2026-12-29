---
id: ISSUE-0009
title: The report's edge totals disagree on real targets
status: closed        # open | in-progress | closed
opened: 2026-12-18
closed: 2026-12-18
related: fuzzer/src/functions.rs (from_places), fuzzer/src/report.rs (page, table_section)
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

The cJSON report (`--guided --seed 1 --duration 60`) gives two different
edge counts on one page: `edges 188/569` at the top, and `183 of 555 edges
(33%)` above the function table.

The top counts every guard. The table counts only guards that
`llvm-symbolizer` gives a source line; `FunctionTable::from_places` leaves
out the other 14, 5 of which were reached. So those edges are missing from
their functions' rows too, and their percentages are slightly off.

Not affected: the fuzzing itself, finding bugs, and the toy, whose 15 edges
all have a line.

Not yet known: why those 14 have no line. A guess is code the compiler made
itself, which gets line 0; `symbolize` treats line 0 as "no place" even
when the function name is known.

## Done when

- [x] The cause is known, not guessed
- [x] Both numbers on the page agree, or the page says what the difference is
- [x] A test covers a guard with a function but no line
- [x] `scripts/test` passes

## Resolution

Cause: 14 of cJSON's 569 edges are in code the compiler made itself. The
debug info gives such code a function and a file, but line 0. `symbolize`
dropped the whole place when the line was 0, so the table lost those edges.
Some rows were wrong too: `parse_hex4` read 100% with 4 of its edges missing.

Fix, in `fuzzer/src/report.rs`:

- `Place.line` is now optional, and `symbolize` keeps a place that has a
  function and a file but no line. The table (report and `--live`) now
  counts all 569 edges.
- If a target has edges with no debug info at all, the totals still differ,
  and the line above the table says so: "N edges in no known function".

Tests: `the_function_table_has_every_edge` (`tests/cjson.rs`; 555 against
569 before the fix), `table_says_when_edges_belong_to_no_known_function`
(`tests/report.rs`), and `a_guard_with_a_function_but_no_line_counts`
(`tests/functions.rs`).
