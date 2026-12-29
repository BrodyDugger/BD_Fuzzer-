---
id: ISSUE-0012
title: The fuzzer limits each run's time but not its memory
status: closed          # open | in-progress | closed
opened: 2026-12-21
closed: 2026-12-24
related: docs/specs/2026-12-24-memory-limit-design.md
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

Each run is stopped after `--timeout-ms` (3 s), but nothing limits how much
memory it uses. A target that sizes a buffer from its input can be made to
allocate and fill gigabytes in two byte edits: old ngiflib in true colour
allocates 4 × width × height bytes, up to about 17 GB, and fills it. That can
get the run, or the whole Codespace (8 GB), killed for running out of memory
before the timeout fires.

For ngiflib milestone 1 the harness caps the screen size instead (Brody,
2026-12-21), which keeps the fuzzer unchanged but means a bug that needs a
huge screen cannot be found. Milestone 2 (the library's real GIFs) and the
current versions of the targets will want a general limit.

libFuzzer's answer: `-malloc_limit_mb` and `-rss_limit_mb` (2048 by
default); going over is reported as "out of memory", not as a crash.

## Done when

- [x] A run that goes over a memory limit (default about 2 GB, set by a
      flag) is stopped and counted as its own kind of result, not as a
      crash or a timeout
- [x] A test with a target that allocates too much shows it, and fails
      before the change
- [x] Nothing in the limit is specific to one target
- [x] `scripts/test` passes

## Resolution

A new `Outcome::OutOfMemory`, counted and reported like a timeout (in
`summary.json` as `out_of_memory`), never fingerprinted, stored, or triaged.
A new `--rss-limit-mb` flag (default 2048, `0` = off) sets the per-run cap.

Both run paths enforce it by sampling the child's resident set size while the
run is in flight and killing it when it passes the cap, checked *before* the
deadline so memory is the reported cause when a run is over both.
`resident_bytes` (in `process.rs`) reads `VmRSS` from `/proc/<pid>/status`;
`ProcessTarget` checks it in its wait loop, and `ForkserverTarget`'s wait
became a 1 ms-sliced poll so it can check between reads of the status pipe.
The limit is target-agnostic: it acts on the child's RSS, with no knowledge
of what the target does.

Proven by `a_memory_hog_is_out_of_memory_not_a_timeout` (`tests/process.rs`)
and `a_memory_hog_is_out_of_memory_and_the_server_still_works`
(`tests/forkserver.rs`), both red before the change (the fixture ran to a
plain `Ok`); each has a companion test showing a small program under the same
cap is untouched. A shared `hog.c` fixture (its own `main`, built with the
runtime) serves both paths.
