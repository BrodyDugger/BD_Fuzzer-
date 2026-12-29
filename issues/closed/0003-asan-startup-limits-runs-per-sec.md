---
id: ISSUE-0003
title: ASan process startup (~60 ms) limits the toy to ~27 runs/sec
status: closed          # open | in-progress | closed
opened: 2026-10-21
closed: 2026-10-28
related: docs/plans/2026-10-05-starting_plans.md (Task 6, Done when); spec Results
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

A trial run of the Task 6 prototype, `dumbfuzz --duration 3 --seed 1 --
targets/toy/toy`, did 80 runs in 3 s: about 27 runs/sec. The spec's example
assumed about 800.

The fuzzer is not the cause. From a plain shell loop, 50 runs of
`echo hello | targets/toy/toy` take 3.1 s (about 60 ms each). The same
`toy.c` built without `-fsanitize=address` takes 0.13 s (about 2.5 ms each).
The time goes to ASan's startup in every new process, which is slow on this
machine (WSL2). Process-per-input pays it on every run.

Effects:
- Seed 1 first generates an easy-bug input at run 626, about 23 s in.
  3000 runs take about 2 minutes, which is too slow for an end-to-end test
  in `scripts/test` (Task 6).
- The by-hand baseline in **Done when** will measure ASan startup, not
  the fuzzer.

A crash is slower still: ASan spends about 400 ms symbolizing the report
(45 ms with `ASAN_OPTIONS=symbolize=0`). The first end-to-end test run
used the default 1 s timeout and found **0 crashes and 1 timeout** in 700
runs. Rerun by hand with `--timeout-ms 5000`, run 626 crashed as predicted.
With other tests running in parallel, the crash report passed 1 s and the
crash was killed and counted as a Timeout. The 1 s default can hide
crashes on a loaded machine, so the default is now 3 s and the
end-to-end test uses it.

Not a fix for now: a forkserver (start once, fork per input) is the real
answer and is planned for after the dumb fuzzer.

## Done when

- [x] The end-to-end test runs in a reasonable time: seed 1, 700 runs
      (chosen 2026-10-21; about 35-48 s in `scripts/test`)
- [x] Default `--timeout-ms` raised from 1000 to 3000 (decided
      2026-10-21; 10000 was considered first); spec updated; `cli::tests::defaults` checks it
- [x] The spec's **Results** records the measured runs/sec with this cause (23.7/sec)
- [x] Compare against plain Linux to see whether it is WSL2-specific (GitHub
      Actions runner instead of Codespaces: the 700-run end-to-end test takes
      ~30 s there, the same as ~31 s here)

## Resolution

Not WSL2-specific: in CI on a plain Linux runner, the 700-run end-to-end
test takes about 30 s, the same as locally. The cost is ASan's startup in
every new process (~60 ms) plus ~400 ms to symbolize a crash report, and
process-per-input pays it on every run.

What changed: the end-to-end test uses seed 1 and 700 runs instead of 3000
(plan Task 6); the default `--timeout-ms` went from 1000 to 3000 so a slow
crash report is not counted as a timeout (`cli::tests::defaults`, and the
end-to-end test relies on it); the spec's **Results** records 23.7
runs/sec with this cause. The speed itself is left for the next goal: a
forkserver, or in-process fuzzing, is the fix.
