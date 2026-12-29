---
id: ISSUE-0007
title: "unique crash inputs" reads 0 when re-running into the same out/
status: closed          # open | in-progress | closed
opened: 2026-11-09
closed: 2026-11-16
related: fuzzer/src/crash_store.rs (save_crash), fuzzer/src/fuzz.rs (record_outcome), summary.json
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

The first `dumbfuzz --guided --seed 1 -- targets/toy/toy-cov` run into a
fresh `out/` ended with `4 crashes (4 unique)`, and its summary had
`"unique_crash_inputs": 4`. Running the same command again, into the same
`out/`, ended with:

```
dumbfuzz: done: 9282 runs, 4 crashes (0 unique), 0 timeouts; see out/summary.json
```

The same seed gives the same 4 crashing inputs, and their files from the
first run are still in `out/crashes/`. `save_crash` returns `true` only for
a file it newly wrote, and `record_outcome` counts `unique_crash_inputs`
from that, so it counts "new files in `out/crashes/`", not "distinct
crashing inputs in this run". The number in the summary and on the `done`
line then depends on what an earlier run left behind.

Not affected: the report's triage ("2 distinct bugs") is counted in memory
per run, so it is right either way.

## Done when

- [x] Decide which it should mean: distinct crashing inputs in this run
      (count in memory, as triage does), or keep "new files" and clear or
      refuse a non-empty `out/` at the start
- [x] A test runs twice into the same `out/` with the same seed and fake
      target, and the second run's count matches the first
- [x] `scripts/test` passes (commit 6d13539)

## Resolution

Brody chose "distinct crashing inputs in this run" (2026-11-16). Each loop
keeps a `HashSet` of this run's crashing inputs, passed to
`record_outcome`; `unique_crash_inputs` counts first sightings in it.
`save_crash` still writes each file once, but no longer drives the count.
Tests: `rerun_into_the_same_out_counts_the_same_unique_inputs` in
`tests/fuzz.rs` and `tests/guided.rs` (the second run read 0 before the
fix). By hand, two guided seed-1 runs into the same `out/` both ended
`4 crashes (4 unique)`.
