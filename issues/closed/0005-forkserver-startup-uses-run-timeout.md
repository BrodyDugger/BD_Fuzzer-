---
id: ISSUE-0005
title: Forkserver startup waits only the per-run timeout; a busy machine fails it
status: closed          # open | in-progress | closed
opened: 2026-10-29
closed: 2026-10-29
related: fuzzer/src/forkserver.rs; docs/plans/2026-10-28-coverage-guided-fuzzer.md (Task 3)
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

During the Task 5 test run, `hang_is_a_timeout_and_the_server_still_works`
failed in `ForkserverTarget::start`, before any run:

```
hang: no forkserver hello before the timeout; is it built with the dumbfuzz coverage runtime?
```

It had passed before. The test uses a 200 ms timeout, and `start` waited
for the forkserver's hello with that same per-run timeout. Idle, the
fixture starts in ~30 ms; with the 12 forkserver tests running in parallel
(one forking 500 children), startup went past 200 ms.

So the bug is real, not only a flaky test: startup (ASan init, writing the
guard table) is slower than a forked run, and `--timeout-ms 100` on a busy
machine would report a correctly built target as "not built with the
runtime".

## Done when

- [x] `start` waits at least `STARTUP_TIMEOUT` (5 s) for the hello, or the
      run timeout if longer
- [x] `a_short_run_timeout_does_not_cut_startup_short` (1 ms run timeout,
      start must succeed) fails before the fix and passes after
- [x] `program_that_never_says_hello_is_an_error` expects the 5 s allowance
- [x] `scripts/test` passes

## Resolution

`ForkserverTarget::start` now waits `timeout.max(STARTUP_TIMEOUT)` (5 s)
for the hello. `a_short_run_timeout_does_not_cut_startup_short` and the
updated `program_that_never_says_hello_is_an_error` both failed with the
old line and pass with the fix (checked in scratch, then 5 runs in a row
passed). A program that exits without the runtime still fails at once
(EOF); only one that hangs silently waits out the 5 s. `scripts/test`
passes: 13 forkserver tests.
