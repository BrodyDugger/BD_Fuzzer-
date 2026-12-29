---
id: ISSUE-0011
title: Different bugs that crash at the same place count as one
status: closed          # open | in-progress | closed
opened: 2026-12-20
closed: 2026-12-20
related: docs/specs/2026-12-18-cjson-harness-design.md (Results)
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

Crashes are told apart by bug type and stack. In `cJSON_Minify`, an unclosed
string and an unclosed comment both step past the end and are then caught by
the same `while (*json)`, so the stacks are equal:

    printf '1"'  | targets/cjson/cjson-cov    # cJSON_Minify, cJSON.c:742
    printf '1/*' | targets/cjson/cjson-cov    # cJSON_Minify, cJSON.c:742

They need different fixes (CVE-2019-11834 and CVE-2019-11835, it seems), but
the report shows one bug, and only the shortest input is kept, so the second
is lost without a word.

One idea: also compare which edges the minimized inputs reach. It must not
split one bug into many.

## Done when

- [x] A test exists that fails before the change and passes after it: both
      inputs above are stored
- [x] The toy's bugs and the other cJSON bugs are not split up
- [x] `scripts/test` passes

## Resolution

Each crash now also records the edges it reached. `minimize_run` still groups
by stack, but after storing a group's minimized input it drops only the
crashes that reached all of that input's edges. The shortest of the rest is
minimized too, and so on. While shrinking, a candidate that turns into a bug
already stored is refused: `/*"` must not become `"`. The report lists a
bug's other stored inputs in its row.

Tests: `cjson.rs: one_input_is_kept_per_cjson_bug` (12 crashes on the real
`cjson-cov` become `"`, `/*` and `"\` in Minify and `"\` in the parser),
`minimize.rs: same_stack_other_edges_keeps_two_files` and
`stopped_between_two_bugs_loses_neither`. The toy still stores two inputs, and
the guided cJSON test's 193 Minify crashes still become one.

Limits: it leans toward keeping too much. One bug that can be reached in two
ways, neither using all of the other's edges, is stored twice. In the other
direction, a second bug is still missed if every input that hits it also
reaches all the edges of the first, as `"a" /*` does.
