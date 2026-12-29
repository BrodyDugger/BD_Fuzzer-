<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Crash Minimization: Design

Date: 2026-11-30
Status: Approved 2026-11-30 (builder check done 2026-11-30)
Builds on: [`2026-10-28-coverage-guided-fuzzer-design.md`](2026-10-28-coverage-guided-fuzzer-design.md)
(crash triage, the forkserver) and [`2026-11-16-live-map-design.md`](2026-11-16-live-map-design.md).
First of the long-term goals after the November demo; not deadline-bound.

## Purpose

**Stored crashes should be in their smallest form (Brody).** Today
`out/crashes/` keeps every distinct crashing input exactly as the fuzzer
produced it, random filler included: the toy's use-after-free is stored as
`FUZZ\xb6` (5 bytes) and its overflow as 11 bytes of mostly noise. A crash
collection should hold, for each bug, the smallest input that still
triggers it, and nothing else.

## What changes **(Brody)**

- At the end of every guided run, before the summary and report are
  written, each **distinct crash** is minimized. Distinct means a different
  bug type **or a different call stack anywhere in the report** (see
  below): two crashes at the same line reached through different callers
  are kept apart **(Brody)**.
- `out/crashes/` then holds **one minimized input per distinct crash**.
  The run's original crash inputs are **replaced**, not kept alongside. For
  the toy demo run: 4 crash files become 2.
- Each minimized input keeps the **original** report: the ASan report from
  the crash as the fuzzer found it, saved as `crash-<hash>.txt` next to the
  minimized `crash-<hash>`.
- **Full integrity:** a smaller input counts only if it reproduces **the
  same crash**: the same bug type and the **same stacks through the
  target's own code**, frame for frame, for **every** stack the ASan report
  has: where it went wrong, and for memory bugs also where the memory was
  freed and where it was allocated **(Brody)**. Only what always differs
  between two runs (process ids, memory addresses) is ignored. If its crash
  differs in any other way, the smaller input is faulty and rejected.

## Scope

**In:** minimizing each distinct bug at the end of a guided run (with or
without `--live`, and when the run was stopped by `--duration`,
`--iterations` or Ctrl-C); replacing the run's crash files; the report's
example input becoming the minimized one; a short progress message.

**Out:**
- Dumb mode: it has no triage, so no "distinct bug". Its `out/crashes/` is
  unchanged.
- "Cleaning" the remaining bytes (replacing them with `0`, approach C
  below): a possible later addition; it changes content, not size.
- A separate `minimize` command for existing `out/` folders.
- Minimizing crashes left in `out/crashes/` by earlier runs.

**Anti-goals: it fails even if it works, if...**
- a stored input no longer reproduces the original crash exactly (the
  whole point is integrity);
- a bug is lost: at no moment, including Ctrl-C during minimization or a
  minimization error, may `out/crashes/` hold fewer distinct bugs than were
  found;
- the end of a run takes long enough to look hung: the toy must finish
  minimizing both bugs in a few seconds.

## Approaches

| | How | Trade-off |
|---|---|---|
| A | Delete one byte at a time; check each try with today's full, symbolized ASan reports. | Simplest; slow: ~400 ms per crashing try (ISSUE-0003), ~12 s per toy bug, hours for a large real input. |
| **B (chosen, Brody)** | Delete in shrinking blocks (halves, quarters, ... single bytes); check with fast **fingerprints** from ASan runs with symbolizing off (~45 ms per crash). | A few seconds per bug; scales to real inputs. More to build: a second way to start the target, and fingerprints. |
| C | B, then replace each remaining byte with `0` where the crash still reproduces (`B\xa4\x0e…` → `B00000000`). | More readable stored inputs; not smaller. Left for later. |

## Decisions

Brody's decisions are marked **(Brody)**; the rest are the designer's calls.

| Decision | Why |
|---|---|
| One minimized input per distinct bug, replacing the originals **(Brody)** | Duplicates of the same bug add nothing to a crash collection. |
| Automatically at the end of every guided run **(Brody)** | Minimal storage is the normal state, not an extra step that can be forgotten. |
| The stored report is the original run's **(Brody)** | The report describes the crash as found; the minimized input must reproduce exactly that crash. |
| Same crash = same bug type + same stacks through the target's code, including ASan's "freed by" and "allocated by" stacks **(Brody, from the builder check)** | "Any different" means faulty; if the memory was freed or allocated somewhere else, it is a different crash. Only run-to-run noise (pids, addresses) is ignored. |
| What is kept: one file per distinct **crash** (bug type + all stacks), not per triage bug **(Brody, from the builder check)** | Triage groups by bug type and crash line only; two paths to the same line are different crashes under the integrity rule, and deleting one would lose the only example of that path. Grouping the run's crash files uses their original, symbolized reports: bug type plus every target-code frame (function, file:line) of every stack. The report's triage table still groups by bug type and line; when one triage bug has several stored crashes, its example input is the smallest of them. |
| **Added 2026-12-20 (ISSUE-0011):** crashes with equal stacks are still two if one did not reach every edge the other's minimized input reaches; both are then stored | Two bugs in cJSON's Minify are caught by the same line. The stack cannot tell them apart, and one was lost. |
| Block-shrinking with fingerprints, approach B **(Brody)** | Fast enough to run every time; scales to real targets. |
| **Fingerprint** = the bug type plus, for each stack in the report in order (crash, then freed-by, then allocated-by, as present), every frame's offset inside the target binary (the `+0x...` in `(/path/to/target+0xd0651)` that ASan prints with `symbolize=0`); frames in other modules (libc) are left out. For a crash with no ASan report (a signal alone), the fingerprint is the signal number. | Offsets inside the binary are the same on every run of the same binary (unlike absolute addresses), and are at least as strict as file:line. No symbolizing, so each try is fast. |
| Minimization uses its own forkserver, started for this with `ASAN_OPTIONS` including `symbolize=0`; the fuzzing forkserver is left as it is | Fuzzing keeps its symbolized reports for triage and the report. |
| The original input is first re-run **twice** on the minimization forkserver. It reproduces if both runs give the same fingerprint and the same bug type as the original report. If not (it does not crash, or the crash is unstable), that bug is left unminimized and the message says so. (Designer's call, from the builder check.) | The original report is symbolized (file:line, no offsets), so its fingerprint cannot be compared directly; two identical unsymbolized runs plus the original's bug type is a direct, testable check. Nothing is minimized against a crash that cannot be reproduced. |
| Shrinking is deterministic (no random choices) | The same seed still gives the same stored files. |
| The result is **1-minimal**: no single byte can be removed and still reproduce the same crash | A clear, testable meaning of "smallest" (a global minimum is not computable in general). |
| Each distinct crash's starting input is the shortest of this run's inputs for it, and its stored report is that input's original report | Shortest found is the cheapest start. |
| **Replace safely:** write the minimized pair first, then delete that bug's other crash files from **this run** | A Ctrl-C or error mid-way can leave an extra file but never lose a bug. Files from earlier runs in the same `out/` are left alone. |
| "This run's" crash files are the ones this run **wrote** (the save reported a new file). A file an earlier run already wrote is the earlier run's, even if this run hit the same input. The minimized pair is always written, overwriting an earlier run's pair of the same name, so its report is this run's original. (Designer's call, from the builder check.) | A clear rule that never deletes earlier results and keeps "the stored report is this run's original" true. |
| **Ctrl-C during minimization** ends minimization early, cleanly: the bug being shrunk keeps the best verified smaller input found so far, bugs not reached yet stay as found, and the summary and report are still written. Only a Ctrl-C after that ends the process at once. If the run itself was ended by Ctrl-C, minimization still runs; it is the next Ctrl-C that ends it early. (Designer's call, from the builder check.) | Keeps Brody's "Ctrl-C is a clean stop" for the whole run, and never writes an input that was not verified. The stop mechanism gets a second stage for this. |
| No cap on tries: 1-minimal wins. Each bug prints its line when done, so a long minimization shows progress. Revisit if inputs grow far beyond `--max-len`'s 64-byte default. (Designer's call, from the builder check.) | With inputs capped by `--max-len`, block-shrinking stays in the tens of tries per bug; a cap would weaken the integrity Brody asked for. |
| Each minimization try uses the run's `--timeout-ms`; a try that times out counts as "not the same crash" | A hang is not the original crash. |
| Progress: `dumbfuzz: minimizing 2 bugs...`, then one line per bug, e.g. `dumbfuzz:   heap-use-after-free  5 -> 4 bytes (31 tries)` | So the pause at the end of a run does not look like a hang. |
| The report's example input is the minimized one, with the original size noted, e.g. `"FUZZ" (4 B, from 5)` | Shows what minimization did. |

## Testing

All in `scripts/test`, as before.

| What | Test |
|---|---|
| Fingerprints | From real `toy-cov` reports with `symbolize=0`: two crashes of the same bug have equal fingerprints despite different pids and addresses; the overflow and the use-after-free differ; the use-after-free's freed-by and allocated-by stacks are part of it (a report differing only in its freed-by stack differs); frames outside the target binary are ignored; a signal-only crash gives its signal number. |
| Grouping | From symbolized reports: same bug type and line but a different caller in the stack are two crashes; same everything but pids and addresses are one. |
| Shrinking | Fake targets in memory: a target that crashes when the input contains `FUZZ` anywhere shrinks a 40-byte input to exactly `FUZZ`; one that crashes for `B` plus at least 8 more bytes ends at 9 bytes; the result is 1-minimal; a try that crashes with a different fingerprint is rejected (the result still has the original fingerprint); a timeout is rejected; an input that cannot shrink is returned unchanged; the same input always gives the same result. |
| Flaky original | A fake whose original no longer crashes: the bug is left unminimized and reported as such. |
| Replacing files | After a run: exactly one input + report per distinct bug from this run; the report text is the original's; a file from an earlier run is untouched. |
| End to end | Guided seed 1 on `toy-cov`: `out/crashes/` has exactly 2 inputs: `FUZZ` (4 bytes) and a 9-byte input starting with `B`, each with its original report; `report.html` shows them; minimizing adds no more than a few seconds. |

## Success criteria

1. After a guided run on the toy, `out/crashes/` holds exactly one
   minimized input per distinct bug: `FUZZ` and a 9-byte `B...` input.
2. Every stored input reproduces its original crash with the same
   fingerprint; its stored report is the original run's.
3. No run ever ends with fewer distinct bugs stored than it found.
4. Minimizing the toy's two bugs takes a few seconds at most.
5. Dumb mode and every existing test are unaffected; `scripts/test` passes
   locally and in CI.

## Left to the builder

- The exact block-shrinking schedule, as long as the result is 1-minimal
  and deterministic.
- How the minimization forkserver gets its different `ASAN_OPTIONS` (for
  example an extra-options argument to `ForkserverTarget::start`).
- Module and file names, and how the fingerprint is represented.
- How triage keeps each bug's original report.

## Results

Measured 2026-12-18, `--guided --seed 1` on `toy-cov` (9,282 runs, 4
crashing inputs, 2 distinct crashes):

| Crash | As found (shortest) | Stored | Tries |
|---|---|---|---|
| heap-buffer-overflow, `toy.c:25` | 11 bytes | 9 bytes, `B...` | 27 |
| heap-use-after-free, `toy.c:34` | 5 bytes, `FUZZ\xb6` | 4 bytes, `FUZZ` | 7 |

- `out/crashes/` goes from 4 inputs to 2, each with its original report.
- Minimizing adds about **0.08 s** to a ~15 s run (the same in three runs),
  including starting its own forkserver. The target was a few seconds.
- If minimizing fails, the summary and report are still written, every
  crash still has a stored file, and the run exits 1.
