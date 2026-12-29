<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# First Real Target: cJSON: Design

Date: 2026-12-18
Status: Approved
Builds on: [`2026-10-28-coverage-guided-fuzzer-design.md`](2026-10-28-coverage-guided-fuzzer-design.md),
[`2026-11-16-live-map-design.md`](2026-11-16-live-map-design.md),
[`2026-11-30-crash-minimization-design.md`](2026-11-30-crash-minimization-design.md).

Decisions marked **(Brody)** are Brody's; the rest are the designer's calls.

## Purpose

The fuzzer has only ever found bugs planted for it. It should work the way
a real fuzzer does: flood a real program with inputs of varying sizes until
buffer overflows and similar crashes appear **(Brody)**.

The road there goes from easy to hard **(Brody)**:

1. the toy (done);
2. **cJSON, an old version with a known overflow: this document**;
3. ngiflib, an old version with a known write overflow (its own design;
   needs sample files, block edits and larger inputs);
4. the current versions of both, hunting for unknown bugs.

A known bug comes first because it can be checked: if the fuzzer finds
nothing in step 4, steps 2 and 3 are what say whether that means "no bugs"
or "not good enough yet".

**Main principle (Brody): the software is for any target, not for one
case.** Nothing about a particular target belongs in the fuzzer or in the
shared driver. Adding a target means adding a folder under `targets/`.

## The target

- cJSON at commit `3a7bd6924a67c301b8811f521de6ed07c7cf0c3c` (2016-05-29),
  the parent of the fix `94df772` (2016-10-02). `cJSON.c` (754 lines) and
  `cJSON.h`, unmodified.
- The known bug is CVE-2016-10749. In `parse_string`, the loop that finds
  the end of a string skips the byte after every backslash. If the input
  ends in a backslash inside a string, it skips the terminating NUL and
  reads on past the buffer.
- Expected minimal input: `"\` (2 bytes). Worked out by reading the code;
  **not yet confirmed by running it**. Confirming it by hand is the first
  step of the build, before anything else depends on it.

## Goals

1. A guided run on cJSON finds the overflow in `parse_string` with no hint
   about the bug, and saves a minimized input that reproduces it.
2. Targets are written as one standard function, with everything else shared.
3. The report and the live view work for any C program, not only toys.

**Non-goals:** starting from sample files, block edits, a higher default
`--max-len` (all ngiflib's, unless cJSON turns out to need them); running
many inputs in one process; dictionaries; C++ targets; annotated source in
the report; building with libFuzzer or AFL++.

**Anti-goals: it fails even if it works, if...**
- the fuzzer or the driver contains anything specific to cJSON, or the run
  is steered toward the bug (a dictionary, a starting input, a narrowed
  alphabet);
- it finds the bug for one lucky seed only;
- the harness hides overflows from ASan (see "exact-size" below);
- real code is shown as a broken or misleading branch tree;
- the toy demo looks or behaves differently.

## Approaches

How an input reaches the target:

| | How | Trade-off |
|---|---|---|
| 1 | A `main` per target, as the toy has | Nothing new; but the reading code is copied into every target, and is easy to get subtly wrong: parsing straight from an oversized buffer hides overflows from ASan. |
| **2 (chosen, Brody)** | One shared `main` (the driver); each target supplies `LLVMFuzzerTestOneInput(data, size)` | One more shared C file. The function is the standard one: libFuzzer uses it and AFL++ supports it, so the same harness serves the planned comparison. |
| 3 | 2, running many inputs per process | Much faster, but state left by one input can affect the next, which breaks reproducing and so minimizing. Can be added on top later. |

How the report shows real code:

| | How | Trade-off |
|---|---|---|
| **A (chosen, Brody)** | A table of functions with how much of each was reached | One glance shows where the fuzzer is stuck; scales. Does not say which line. |
| B | The source, each line marked by whether it ran | Exact, but long to scroll and more to build. Later, if "which line?" keeps coming up. |

## Design

### Layout

```
targets/
  runtime/cov_runtime.c   as now
  runtime/driver.c        new: the shared main
  toy/                    as now (its own main)
  cjson/
    harness.c             LLVMFuzzerTestOneInput for cJSON
    vendor/               cJSON.c, cJSON.h, LICENSE: unmodified
    README.md             where it came from, the commit, the known bug
    Makefile              builds cjson-cov
    test.sh               checks the target without the fuzzer
```

The vendored files are committed, so CI downloads nothing. They are MIT,
Copyright Dave Gamble; `REUSE.toml` says so for them.

### The driver (`targets/runtime/driver.c`)

- Reads all of stdin, whatever its size, then calls
  `LLVMFuzzerTestOneInput` once with a heap copy of **exactly** `size`
  bytes, frees it, and exits 0. ASan can then catch an access one byte
  outside the input. Size 0 needs its own handling: ASan lets `malloc(0)`
  be read by one byte without a report (checked in the builder check), so
  the driver passes a pointer to the **end** of a 1-byte allocation instead.
- Knows nothing about the fuzzer: the forkserver stays in `cov_runtime.c`,
  which runs before `main`.

### The harness (`targets/cjson/harness.c`)

- Copies the input to a heap string of exactly `size + 1` bytes ending in
  NUL, since `cJSON_Parse` takes a C string; parses it; if that succeeds,
  prints it back with `cJSON_Print` and frees everything.
- Printing is included because it is half the library, and otherwise could
  never be reached.

### Building

- ASan, `-g`, the same coverage flags as the toy. **Only the target's own
  files are built with coverage**, not the harness, driver or runtime, so
  the edge counts describe cJSON alone.
- One binary, `cjson-cov`. It also works by hand and in dumb mode.

### Function table

- Each guard already maps to a file and line through `llvm-symbolizer`,
  which also gives its function; today that is ignored. A function is
  identified by file and name, so same-named `static` functions in two
  files stay apart.
- Report, replacing the tree for real targets:

```
Functions reached: 23 of 51 · 41% of edges          (numbers illustrative)

function       reached            inputs   first reached
parse_string   ████████░░  78%     3,127   run 41         ✖ heap-buffer-overflow
parse_number   ██████░░░░  60%     2,004   run 12
print_object   ░░░░░░░░░░   0%         0   never
```

- "Reached" is the function's reached edges out of its total edges;
  "inputs" is the most hits on any one of its edges. Sorted by reached,
  highest first, then by name. Functions never reached are listed too: they
  show what the fuzzer is missing. A bug is marked on the function it
  crashed in; one that crashed outside the target's own files (in the
  harness) appears only in the crash table, which is otherwise unchanged.
- `--live` shows the same table growing: only functions reached so far,
  each with its latest input as the tree shows today, newly reached ones in
  green, bugs in red. It never draws more rows than the terminal has; a
  last line says how many are not shown. Functions with a bug and newly
  reached ones are always among those shown.

### Tree or table

- A target gets the branch tree only if its source asks for it with the
  marker comment `dumbfuzz: branch-tree`. Anything else gets the table. The
  source is the one found as today: the file most guards map to.
- `toy.c` and the fixtures whose reports are tested as trees get the marker
  **by rewording an existing comment line, without adding one**: tests and
  saved reports pin their line numbers.
- If the source file cannot be read, the table still works (it needs only
  the binary's debug info).

### Ending a run

A real target will rarely have every edge covered, so a run on one ends at
`--duration`, `--iterations` or Ctrl-C, as already supported. No change,
but the README says to give a limit for real targets.

## Testing

All in `scripts/test`.

| What | Test |
|---|---|
| Target | `targets/cjson/test.sh`: valid JSON, the empty input, and near misses (`"`, `\`, `"a"`, `"\""`) exit 0; `"\` gives a heap-buffer-overflow whose stack has `parse_string`. |
| Driver | A fixture that reads one byte past `data` crashes under ASan, also at size 0; one that reads exactly `size` bytes does not; an input larger than 1 MB arrives whole. |
| Table | From made-up guards: edges grouped by file and function; percentages, inputs and first run; sort order; an unreached function is listed; a bug lands on its function. |
| Tree or table | The toy still gets its tree; a source without the marker gets the table, in both the report and the live view. |
| Live table | Rows limited to the height given, with the "not shown" line; a bug's row is kept even when its function is the least reached. |
| End to end | Guided seed 1 on `cjson-cov`, with a run limit set from measurement: the overflow is found in `parse_string`, every stored input is minimized, the report has the function table and the bug. |

## Success criteria

1. With `--guided --duration 60`, each of the seeds 1 to 5 finds the
   overflow in `parse_string`. If any fails, the fuzzer is improved, not the
   rule loosened; block edits may then move up from ngiflib.
2. Every stored input is 1-minimal for its own crash and keeps its original
   report. `"\` is expected among them, but not required: see below.
3. Nothing under `fuzzer/src/` or `targets/runtime/` mentions cJSON.
4. The toy's report and live map are unchanged, and every existing test
   passes, locally and in CI.

**One bug, several files.** `parse_string` can be reached directly, inside
an array, or as an object key, at any depth, and each way has its own call
stack. Minimization keeps crashes with different stacks apart **(Brody, in
the minimization design)**, so one run may store `"\`, `["\`, `{"\` and so
on. That is intended. The report still shows one bug, with the smallest
stored input as its example. If the number of files becomes a nuisance,
that is recorded in **Results** and decided then.

Any *other* crash found is also a real result: it is looked up, and
recorded in **Results**.

## Left to the builder

- File and type names in the fuzzer, and how tree and table share code.
- How a bug is matched to its function (its crash frame names it).
- Optimization level for `cjson-cov`, as long as the known bug is still
  caught and the stack names `parse_string`.
- How the terminal's height is found, and what to use when it is unknown.

## Results

Measured 2026-12-18, `--guided --duration 60` on `cjson-cov`. **All five
seeds found CVE-2016-10749**, with no hint:

| Seed | First crash: run | Seconds | Runs/sec | Edges of 569 | Stored input |
|---|---|---|---|---|---|
| 1 | 8,797 | 16.2 | 523 | 188 | `"\` |
| 2 | 7,469 | 14.0 | 533 | 190 | `"\` |
| 3 | 1,950 | 3.8 | 468 | 155 | `"\` |
| 4 | 17,317 | 31.9 | 535 | 183 | `"\` |
| 5 | 412 | 1.0 | 476 | 174 | `"\` |

- Every run stored exactly one input, the 2-byte one worked out from the
  code, crashing in `parse_string`. The "several files" case never came up:
  no run crashed inside an array or an object.
- Nothing else was found.
- Time to the bug varies about 30-fold between seeds. The slowest used half
  the limit, so this target is a pass but not an effortless one.
- **What stopped it going deeper**, for ngiflib and the later goals:
  - Only 17 or 18 of 59 functions were reached. 40 cannot be, as the harness
    only parses and prints.
  - `print_object`, which needs a valid object such as `{}`, was reached by
    seeds 3, 4 and 5 only. `null`, `true` and `false` were never found by
    any seed: cJSON compares the whole word at once, so there is no partial
    progress to follow. Sample files should help with both.
- The report's two edge totals disagreed on these runs (ISSUE-0009, since
  fixed).
