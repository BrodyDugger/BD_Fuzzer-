<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Coverage-Guided Fuzzer: Design

Date: 2026-10-28
Status: Approved 2026-10-28 (builder check done 2026-10-28); implemented 2026-11-09 (plan Tasks 1-8; Task 9, the live map, not started)
Builds on: [`2026-10-05-dumb-fuzzer-design.md`](2026-10-05-dumb-fuzzer-design.md)
(done 2026-10-28)

## Purpose

Step 2 of the semester's fuzzer. The dumb fuzzer finds the toy's easy bug
but can never find the hard one: an input starting with `FUZZ` is about
1 in 4 billion by chance. This step makes the fuzzer **learn from coverage**,
so it finds the `FUZZ` use-after-free in minutes, and adds a **report**
that shows how the inputs made their way through the target and where they
crashed it.

It is built for a **demo in the last week of November 2026**, in front of
classmates. The demo is: run the fuzzer on the toy, watch coverage grow on
the status line, see it find the use-after-free within a few minutes and
**stop by itself**, then open the report and walk through the branch tree
down to `FUZZ` and the two distinct bugs.

## Scope

**In:**
1. Rewriting the toy's hard bug as nested byte checks, so coverage can see
   progress toward `FUZZ`.
2. A small C runtime linked into the target that (a) supplies clang's
   coverage callbacks and writes a shared-memory coverage map, and (b) runs
   a forkserver.
3. A forkserver `Target` in the fuzzer.
4. Coverage feedback: a corpus of inputs that reached new code, and
   mutation of corpus entries.
5. Crash triage: crashes grouped into distinct bugs.
6. An HTML report written after the run: a branch tree of the toy and the
   triage table.
7. Coverage growth on the status line while it runs.
8. Guided mode stops by itself once every edge in the target is covered.

**Stretch, only if time allows:** a live map that updates while the fuzzer
runs.

**Out (and why):**
- **Writing our own LLVM instrumentation pass.** Clang's built-in coverage
  is used now; a hand-written pass may be a later goal.
- **Real crash minimization.** The report shows the shortest saved input
  for each bug instead. Minimization is a later goal.
- **Targets other than toys.** The branch tree only has to work for small,
  single-file C toys written as nested `if`s (see the toy below). Real
  programs would need control-flow analysis.
- **A side-by-side demo of the dumb and guided fuzzers.** Too much for the
  time available. The dumb mode keeps working and keeps its tests.
- Hit-count buckets (AFL's "this edge ran 4-7 times" classes), dictionaries,
  comparison tracing, splicing. Not needed to find `FUZZ` in the toy.

**Anti-goals: it fails the demo even if it technically works if...**
- classmates have to wait more than a few minutes for the use-after-free;
- the report is a wall of numbers instead of a picture of paths through
  the code;
- the dumb fuzzer's existing tests break;
- the presenter has to press Ctrl-C to end the run, which looks unfinished
  (Brody).

## Decisions

Decisions Brody made in the brainstorm are marked **(Brody)**. The rest are
the designer's calls, open to change at review.

| Decision | Why |
|---|---|
| Coverage from clang's built-in SanitizerCoverage, not a hand-written pass **(Brody)** | Spend the four weeks on the fuzzer and the report. A pass can come later. |
| The coverage also steers the fuzzer, not just the display **(Brody)** | Without feedback, `FUZZ` is never found and there is nothing new to show. |
| The toy's hard bug becomes four nested byte checks **(Brody agreed)** | `memcmp(data, "FUZZ", 4)` is one call: `FUZ` and `XYZ` reach the same code, so coverage cannot reward progress. Nested checks give each correct byte its own new code. |
| Include a forkserver **(Brody)** | Process-per-input with ASan runs ~24/sec (ISSUE-0003). A measured fork of an ASan process ran 432/sec. Finding `FUZZ` is estimated at 10,000-30,000 runs: ~14 minutes now, ~1 minute with a forkserver. |
| The report is a file opened after the run; a live map is a stretch **(Brody)** | Lower risk for the deadline. |
| The report's main view is a branch tree (option B in the brainstorm), not annotated source **(Brody)** | It shows the funnel down to `FUZZ`, which is the story the demo tells. |
| The branch tree only has to work on toy targets **(Brody)** | Real programs need control-flow analysis; out of scope. |
| "Example input" for each bug is the shortest saved input **(Brody)** | Real minimization is a later goal. |
| One C runtime does both coverage and the forkserver | Clang's coverage callbacks have to be supplied by us anyway, to write into shared memory. Putting the forkserver in the same file means the toy needs one extra object file, not two. |
| SanitizerCoverage mode: `trace-pc-guard` plus `pc-table` | `trace-pc-guard` gives each edge a guard we can number 1..N, so the map is a plain array indexed by guard with no hashing. `pc-table` gives each guard's address, which the report needs to map edges back to source lines. |
| New coverage = an edge (guard) never hit before; no hit-count buckets | Enough to reward each correct byte of `FUZZ`. Keeps the first version simple. |
| Revised 2026-11-03 **(Brody chose A+C+D)**: 1 run in 10 is a fresh random input; half the time mutate the newest corpus entry; 1-2 stacked edits, not 1-4 | ISSUE-0006. As first built, the corpus held only short inputs (at most 5 bytes) and a mutation adds at most a few bytes, so the 9-byte overflow was unreachable; and `FUZZ` was climbed by picking from the whole corpus, slowing at every letter. Real runs: 0 crashes in 5 minutes. Simulated on 100 seeds, this mix covers every edge for all 100 (median ~23,600 runs, 90% within ~47,000); the real `toy-cov` with seed 1 found both bugs and stopped by itself in 9,282 runs (57.5 s). |
| A guided run stops by itself; no Ctrl-C to end the demo **(Brody)** | Ending with Ctrl-C looks sloppy and unfinished. |
| The stop rule is "every edge covered", not "first new bug" | The overflow is always found first, within a few hundred runs; stopping at the first bug would end before `FUZZ`. In the toy, the last edge reached is the use-after-free, so full coverage ends the run right after the bug the demo is about. |
| Guided mode is a flag on the same `dumbfuzz` binary (`--guided`); dumb mode stays the default | Reuses the command line, crash store, summary, and tests. |
| Add the `libc` crate | Shared memory, `fork`-server pipes on fixed file descriptors, and `waitpid` status need system calls that Rust's standard library does not expose. |
| `llvm-symbolizer` (installed with clang) maps guard addresses to `file:line` | Already in the container; no new dependency. |

## Components

```
 dumbfuzz --guided -- targets/toy/toy-cov
 ┌───────────────────────────── fuzzer (Rust) ─────────────────────────────┐
 │ corpus ──► mutate ──► ForkserverTarget::run ──► Outcome + coverage map  │
 │   ▲                                                  │                  │
 │   └──── new edge? keep the input ◄───────────────────┤                  │
 │                                     crash ──► triage ─┴─► report.html   │
 └──────────────┬──────────────────────────────────────▲───────────────────┘
          control pipe                            status pipe
 ┌──────────────▼──────── target process ─────────────┴───────────────────┐
 │ cov_runtime.c: forkserver loop ──fork──► child runs main() on the input │
 │ SanitizerCoverage callbacks ──► shared-memory map (one byte per edge)   │
 └─────────────────────────────────────────────────────────────────────────┘
```

### 1. The toy

Both bugs are rewritten so every branch is an `if` on its own line, which
the branch tree needs (designer's call: the easy bug had no `if` for its
`len > 8` condition, so the tree could not show it). The easy bug:

```c
if (len >= 1 && data[0] == 'B') {
    char *buf = malloc(8);
    if (len > 8)
        memcpy(buf, data, len); /* BUG: overflows the 8-byte buffer */
    free(buf);
}
```

The hard bug:

```c
if (len >= 1 && data[0] == 'F')
    if (len >= 2 && data[1] == 'U')
        if (len >= 3 && data[2] == 'Z')
            if (len >= 4 && data[3] == 'Z') {
                char *p = malloc(4);
                free(p);
                p[0] = 'X'; /* BUG: use after free */
            }
```

Which inputs crash, and with which report, is the same as before (first
byte `B` and more than 8 bytes; an input starting `FUZZ`),
so `targets/toy/test.sh` and the dumb fuzzer's end-to-end test (seed 1,
first crash at run 626) still hold. The Makefile builds two binaries:

- `toy`: as now, ASan only. Used by dumb mode and its tests.
- `toy-cov`: ASan, `-fsanitize-coverage=trace-pc-guard,pc-table`, linked
  with the C runtime. Used by guided mode.

**Toy-source rule** (what makes a target a "toy" the branch tree can draw):
one `.c` file; each branch condition is an `if` on its own line; nesting is
shown by indentation. The rewritten toy follows it.

### 2. The C runtime (`cov_runtime.c`)

Linked into `toy-cov`. Two jobs:

- **Coverage map.**
  - `__sanitizer_cov_trace_pc_guard_init` numbers the guards 1..N.
  - `__sanitizer_cov_trace_pc_guard` marks the guard's byte in the map.
  - The map is shared memory the fuzzer creates; the runtime finds it
    through an environment variable. Without the variable (run by hand),
    coverage goes to a private buffer and the target behaves normally.
  - `__sanitizer_cov_pcs_init` receives each guard's address. The runtime
    writes guard number → address to a file the fuzzer names (once, at
    startup), so the fuzzer can symbolize them for the report.
- **Forkserver.**
  - Runs in a constructor, before `main`, after ASan has started.
  - AFL-style: the fuzzer sends "go" on a control pipe; the server forks;
    the child returns from the constructor and runs `main` on the input;
    the parent sends the child's pid, waits for it, and sends its exit
    status on a status pipe.
  - Without the pipes (run by hand), it does nothing and `main` runs once.

### 3. `ForkserverTarget`

A new `Target` next to `ProcessTarget`; the fuzz loop's `&mut dyn Target`
stays.

- Starts the target once, with the shared map, the pipes, and the guard
  table path. A target that never says hello is an `Err` (exit code 1).
- Each run: clear the map, deliver the input (stdin or `@@`, as in
  `ProcessTarget`), send "go", wait for the status with the timeout
  (default 3 s), kill the child on timeout.
- **Crash detection** keeps `ProcessTarget`'s rule: an ASan report or a
  fatal signal is a Crash. Because all children share the server's stderr,
  each child's ASan report is captured per child (for example with
  ASan's `log_path`, which writes one file per pid). Exact mechanism:
  builder's choice, but a report must never be attributed to the wrong run.
- After a run, the coverage map is readable by the fuzz loop. How it gets
  there (a method on the target, or a second trait) is the builder's
  choice, with one constraint: **the guided loop must be testable with a
  fake target in memory, no processes**, as the dumb loop is.
- `Outcome` stays free of process details.

### 4. Guided fuzz loop

- **Corpus:** starts with one empty input. An input whose run hits any
  edge never hit before is added to the corpus and saved to `out/corpus/`,
  unless it crashed or is already in the corpus.
- **Each run** (revised 2026-11-03, ISSUE-0006): one run in 10 tries a
  fresh random input (dumb mode's `random_input`). Otherwise pick a corpus
  entry, the newest one half the time and any one otherwise, apply 1-2
  stacked mutations, and run it.
- **Mutations:** flip a bit, set a byte to a random value, insert a random
  byte, delete a byte. Inputs stay within `--max-len`.
- **Deterministic:** the same seed gives the same sequence of inputs, as in
  dumb mode, as long as coverage results are the same.
- **Per-edge stats for the report:** for each edge, how many runs hit it
  and the run number that first hit it.
- Crashes go through the existing crash store and `bug_types` counting.
- **Stopping:** a guided run stops by itself when every edge in the target
  (all N guards) has been hit. `--iterations` and `--duration` still stop
  it earlier if given; in guided mode `--iterations` has no default limit
  (the dumb default of 10,000 would often stop before `FUZZ`). Exit codes
  are unchanged; full coverage is a normal finish (exit 0) and writes the
  summary and report as any finish does.
- Every edge in the toy must be reachable, or a guided run would never stop
  on its own. If an edge turns out unreachable (for example one the
  compiler adds), the toy is adjusted; the end-to-end test catches it.
- Ctrl-C handling is not added.

### 5. Crash triage

- Two crashes are the **same bug** if they have the same bug type
  (`bug_type()`, from the dumb fuzzer) and the same crash line: the first
  stack frame in the ASan report that is in the target's own source file.
- A crash with no ASan report (`signal-N`) has no crash line; it groups by
  bug type alone.
- For each bug: type, `file:line`, number of crashes, run first found, and
  the shortest saved input (shown as text where printable, hex otherwise,
  with its length).

### 6. The report (`out/report.html`)

Written at the end of a guided run. One self-contained HTML file: no
network, no external scripts or styles, opens from disk.

- **Header:** seed, command, runs, time, runs/sec, edges covered of total.
- **Branch tree** (the main view):

  ```
  parse(data)                                     6031 inputs
   ├── data[0] == 'B'                               29
   │     └── len > 8  ✖ heap-buffer-overflow        27   first at run 512
   └── data[0] == 'F'                              201
         └── data[1] == 'U'                         14
               └── data[2] == 'Z'                    3
                     └── data[3] == 'Z'  ✖ heap-use-after-free  3   first at run 5,880
  ```

  - Each node is an `if` line from the toy source; its label is the
    condition text.
  - Nesting comes from the source's indentation (the toy-source rule).
  - Counts and "first at run" come from the per-edge stats, with each edge
    mapped to its source line through the guard table and
    `llvm-symbolizer`.
  - A crash is shown on the node whose line it crashed on (or the nearest
    enclosing node).
  - Branches never reached are shown greyed out, so the audience sees what
    the fuzzer has not found yet.
  - Only the taken side of each `if` is a node; there are no synthetic
    "not taken" arms (designer's call: `trace-pc-guard` does not give a
    clean false-side edge for an `if` with no `else`). A parent's count
    minus its child's count is what went the other way.
  - Exact visual design (colors, layout) is the builder's choice; the
    content above is fixed. Tree shape is what matters, the numbers in the
    sketch are made up.
- **Triage table** under the tree:

  ```
  # │ bug                  │ where     │ count │ first found │ example input
  1 │ heap-buffer-overflow │ toy.c:21  │  27   │ run 512     │ "BAAAAAAAA" (9 B)
  2 │ heap-use-after-free  │ toy.c:29  │   3   │ run 5,880   │ "FUZZ" (4 B)
  ```

### 7. Status line and summary

- The once-a-second status line in guided mode adds edges covered of total
  and corpus size, for example
  `dumbfuzz: 41203 runs, 412/sec, edges 21/23, corpus 9, 3 crashes`.
- `summary.json` keeps every existing field and, in guided mode, adds the
  edges covered and total and the corpus size. Exact field names: builder's
  choice.

## Testing

All tests run from `scripts/test`, locally and in CI. Time budget
(designer's call, soft): the guided end-to-end test under about a minute,
the whole suite under about two minutes, since the dumb end-to-end test
already takes ~30 s.

**CI** runs on a plain `ubuntu-latest` runner, not the dev container
(`.github/workflows/test.yml`). The toy already builds there with clang and
ASan. If `pc-table` coverage or `llvm-symbolizer` is missing on the runner,
add an install step to the workflow (designer's call; the workflow is not
one of the course's environment invariants). Every test runs in CI; none
is skipped there.

| Layer | Test |
|---|---|
| Toy | `test.sh` still passes: benign inputs exit 0; `BBBBBBBBB` and `FUZZ` give their reports; `FUZ` does not crash. |
| C runtime | Small C fixture targets built with coverage. Run by hand (no fuzzer) they behave normally. Two inputs that take different branches set different map bytes. The guard table lists every guard. |
| `ForkserverTarget` | Fixture targets built with the runtime, one per behavior, mirroring `ProcessTarget`'s fixtures: ok, ASan report, fatal signal, hang (killed at the timeout, server still usable after), `@@` input, a program that never says hello (`Err`). Reports are attributed to the right run. |
| Mutations and corpus | Unit tests: lengths stay within `--max-len`; same seed gives the same mutations; an input with a new edge is kept, one without is not. |
| Guided loop | Fake targets in memory that return coverage: for example, a fake `FUZZ` funnel where each correct byte opens a new edge. The loop finds the bottom within a bounded number of runs. |
| Triage | Real ASan reports from the toy: two overflows at the same line group as one bug; overflow and use-after-free are two. |
| Report | Generated from fixed stats for the toy: the tree has the toy's six nodes (`B` → `len > 8`; `F` → `U` → `Z` → `Z`) in the right nesting, counts on the right nodes, unreached nodes greyed, both bugs in the table. |
| End to end | `dumbfuzz --guided` on `toy-cov` with a fixed seed and no `--iterations`/`--duration` stops by itself with exit 0, having found `heap-use-after-free`, with every edge covered and `report.html` written. A generous `--duration` is passed only as a safety net so a broken stop rule fails the test instead of hanging it, and the run stays under about a minute. |
| Stop rule | Fake target in memory with N edges: the loop stops on the run that covers the last one, not before. |
| Dumb mode | All existing tests keep passing unchanged, including the seed-1 end-to-end test. |

## Success criteria

1. With a fixed seed, `dumbfuzz --guided` finds the toy's
   `heap-use-after-free` and **stops by itself** in **under 5 minutes** on
   the dev container, with no flags beyond `--guided` and the seed.
2. Guided mode runs at a few hundred runs/sec on the toy (measured; the
   432/sec fork measurement suggests ~400).
3. `out/report.html` opens from disk and shows the branch tree with counts
   down to `FUZZ`, and the triage table with exactly 2 distinct bugs.
4. The status line shows edges covered growing during the run.
5. Every dumb-fuzzer test still passes, and `scripts/test` passes in CI.
6. The same seed gives the same inputs and the same first-crash run.

## Order of work

Each step is testable on its own and leaves something working:

1. Rewrite the toy; add the C runtime with the forkserver;
   `ForkserverTarget`. Dumb-style random inputs through the forkserver
   already show the speedup.
2. Coverage map, corpus, mutations, `--guided`: finds `FUZZ`.
3. Crash triage.
4. The report.
5. Stretch: the live map.

Deadline: the last week of November 2026. If time runs short, the report
can drop to the triage table plus a simpler tree; the guided search and
finding `FUZZ` are not negotiable.

## Left to the builder

- File and module names, exact CLI spelling beyond `--guided`, JSON field
  names.
- How the coverage map reaches the fuzz loop (subject to the fake-target
  constraint).
- How per-child ASan reports are captured (subject to never mixing runs).
- Shared memory mechanism (System V or POSIX) and the forkserver's file
  descriptor numbers.
- The report's visual design.
- The fixed seed and run bound for the end-to-end test.

## Future steps

- A hand-written LLVM instrumentation pass to replace SanitizerCoverage.
- Real crash minimization.
- The live map, if it did not make this step.
- Hit-count buckets, dictionaries, or comparison tracing for harder
  targets.

## Results

Measured 2026-11-09 in the dev container (WSL2), with
`dumbfuzz --guided --seed 1 -- targets/toy/toy-cov`:

| | |
|---|---|
| Stopped | by itself, every edge covered: **15/15** |
| Runs | **9,282** (the same on every run with seed 1) |
| Time | **29.7 s** and **36.4 s** on two runs (the machine's load varies) |
| Runs/sec | **255-312**; CI's runner reached ~486 |
| First crash | run 5,684 (heap-buffer-overflow), ~17-22 s in |
| `FUZZ` found | **run 9,282**, the last run: the use-after-free covers the last edge |
| Bugs | 4 crashes, **2 distinct**: `heap-buffer-overflow` at `toy.c:25` (3), `heap-use-after-free` at `toy.c:34` (1) |
| Corpus | 9 inputs |

Against the dumb fuzzer's baseline (23.7 runs/sec, never finds the
use-after-free): about 10-13 times the speed, and it finds the bug it never
could.

Success criteria:

1. Met. Finds the use-after-free and stops by itself in 30-36 s, well under
   5 minutes, with only `--guided` and the seed.
2. Met. 255-312 runs/sec here; below the ~400 the fork measurement
   suggested, because each crash still costs ~400 ms of ASan symbolizing
   (ISSUE-0003).
3. Met. `out/report.html` opens from disk: the tree down to `FUZZ` with no
   branch unreached, and the triage table with exactly 2 distinct bugs.
4. Met. The status line shows edges climbing from 6/15 to 15/15.
5. Met. `scripts/test` passes locally and in CI (after ISSUE-0008: the CI
   runner needed `llvm` installed for `llvm-symbolizer`).
6. Met. Seed 1 gives 9,282 runs and first crash at run 5,684 on every run.

What changed from the design, and why (details in the issues):

- **How each run picks its input** (ISSUE-0006). As first built, guided
  mode found no crashes in 5 minutes: the corpus held only short inputs,
  so the 9-byte overflow was unreachable, and `FUZZ` was climbed by
  picking from the whole corpus. Now 1 run in 10 is a fresh random input,
  the newest corpus entry is the parent half the time, and mutations stack
  1-2 edits instead of 1-4.
- **Forkserver startup** gets at least 5 s, whatever the per-run timeout
  (ISSUE-0005).
- **"Unique crash inputs" counts per run** (ISSUE-0007). It used to count
  only files new to `out/crashes/`, so re-running into the same `out/` read
  0; now each run counts its own distinct crashing inputs (4 for seed 1).
