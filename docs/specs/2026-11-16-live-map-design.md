<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Live Map: Design

Date: 2026-11-16
Status: Approved 2026-11-16 (builder check done 2026-11-16); implemented 2026-11-17
Builds on: [`2026-10-28-coverage-guided-fuzzer-design.md`](2026-10-28-coverage-guided-fuzzer-design.md)
(done 2026-11-16; this is its plan's Task 9, the stretch goal)

## Purpose

During the November demo (last week of November 2026), a guided run on the
toy takes about 30-36 seconds. Today the room watches one status line a
second. The live map lets them **watch coverage-guided fuzzing happen**: a
tree of the toy's branches that grows in the terminal as the fuzzer
reaches them, with the actual inputs going down each branch.

The after-run report (`out/report.html`) stays as it is; the live map is
what the audience sees while the run is still going.

## What the audience sees **(Brody)**

In the terminal, in place of the once-a-second status lines:

```
dumbfuzz  seed 1   4,812 runs   301/sec   edges 11/15   0 crashes

toy.c
 ├── data[0] == 'B'    41    "B\x9c\x01"
 └── data[0] == 'F'   702    "F\xd3\x07\x44"
       └── data[1] == 'U'   58    "FU\x8e"
             └── data[2] == 'Z'    3    "FUZ\x10"      ← new
```

- **The tree grows.** It starts as just the root (`toy.c`). A branch
  appears the first time the fuzzer reaches it; branches not reached yet
  are not shown. In the demo this is the `F`, `U`, `Z`, `Z` funnel forming
  one letter at a time.
- **Actual inputs appear on the branches.** Each branch shows the latest
  input that went down it, so the inputs visibly change while the fuzzer
  works. (At ~300 runs/sec not every input can be shown; the latest per
  branch is the designer's call.)
- **Colour.** A newly reached branch is highlighted in bright green for
  about a second; a branch where a crash happened is marked in red with the
  bug type (`✖ heap-use-after-free`), as in the report. Everything else is
  plain.
- The header line shows the seed, runs, runs/sec, edges covered of total,
  and crashes.
- When the run stops (by itself, or at `--iterations`/`--duration`), the
  final tree stays on screen, then the usual `edges … covered`, `report:`
  and `done:` lines follow. `summary.json` and `report.html` are written
  exactly as now.

## Scope

**In:**
- A `--live` flag for `--guided` runs **(Brody: a flag, not automatic)**.
- The growing tree, latest input per branch, colour highlights, header.
- Knowing the tree before fuzzing starts, so it can be drawn live.

**Out:**
- A live view in the browser (the report stays after-run only).
- Dumb mode: it has no coverage to draw.
- Targets other than toys: same toy-source rule as the report (every
  branch an `if` on its own line, 4-space nesting).
- Interaction (scrolling, pausing, keys), apart from Ctrl-C stopping cleanly.

**Anti-goals: it fails even if it works, if...**
- the run gets noticeably slower: seed 1 must still finish well under a
  minute;
- an error or early exit leaves the terminal in a mess (hidden cursor,
  stray colour);
- tests or CI need a real terminal;
- anything changes for runs without `--live`, apart from Ctrl-C now
  stopping cleanly: their output and every existing test stay the same.

## Decisions

Brody's decisions are marked **(Brody)**; the rest are the designer's calls.

| Decision | Why |
|---|---|
| In the terminal, not a browser **(Brody)** | The demo already runs in the terminal; nothing else to open. |
| Branches appear when first reached; unreached ones are not shown **(Brody)** | The tree forming is the story. |
| Actual inputs shown on branches **(Brody)**, the latest one per branch | Every input cannot be shown at ~300/sec; the latest keeps changing, which is what makes it look alive. |
| Colour: new branch green for ~1 s, crashes red **(Brody: colour)** | So the room notices the moment a new letter of `FUZZ` is found. |
| `--live` flag, not automatic **(Brody)** | Runs without it stay exactly as they are. |
| `--live` without `--guided` is a usage error (exit 2) | Dumb mode has no coverage. |
| Redraw at most about 10 times a second | Looks alive; cheap next to ~300 runs/sec. |
| Redraw in place with plain ANSI escape codes; no new crate | Enough for a small tree; keeps `libc` and `serde_json` the only dependencies. |
| If stderr is not a terminal, `--live` prints one note and then behaves exactly like plain `--guided` | Tests and CI have no terminal; nothing breaks and nothing fills a log with escape codes. |
| With `--live` (in a terminal), the tree (source file, branches, guard-to-line mapping) is worked out **before** fuzzing starts, and the report reuses it. Without `--live`, or when `--live` falls back, the order stays as now: fuzz, summary, then report | The live map needs it from the first run. Plain `--guided` must not change: a missing `llvm-symbolizer` still fails only after the summary is saved (`report_failure_exits_1_but_keeps_the_summary`). (Designer's call, from the builder check.) |
| Ctrl-C stops cleanly on **every** guided run, with or without `--live` | Brody chose a clean stop. Applying it to all guided runs keeps it testable without a terminal (tests send SIGINT to a plain `--guided` run). The only change for plain runs: Ctrl-C now saves the results instead of losing them. (Designer's call.) |
| Inputs on branches are shown like the report's example inputs (text with `\x..` escapes), cut to a fixed width with `…` | Same reading as the report; a long input must not wrap the tree. |

## Behavior

- **Starting.** With `--live` in a terminal, before the first run: start
  the forkserver, symbolize the guards, read the source, and build the
  tree. If that fails (for example no `llvm-symbolizer`), exit 1 with a
  clear message before fuzzing, since there would be nothing to draw.
  Without `--live`, or when it falls back, nothing is done up front.
- **Each run.** The loop already knows each run's input, coverage, and
  outcome. For every branch whose counting line (the report's rule: the
  first guarded line after the `if`) was hit, that input becomes the
  branch's latest input. A branch is "reached" from the first run that
  hit it.
- **Drawing.** At most ~10 times a second, redraw the whole frame: header,
  then the reached branches in source order and nesting, each with its
  count and latest input; a branch first reached less than ~1 s ago in
  green; crash marks in red. Hide the cursor while drawing; show it again
  at the end.
- **Ending.** Draw one final frame, restore the terminal (cursor shown,
  colour reset), then print the usual closing lines. The terminal must be
  restored on every way out of a guided run, including an error.
- **Ctrl-C** **(Brody: a clean stop)**. Pressing Ctrl-C stops a guided run
  as if its time were up: the loop finishes the current run and stops, the
  terminal is restored, `summary.json` and `report.html` are written, and
  the exit code is 0 as for any normal finish. A second Ctrl-C ends the
  process at once, as an escape hatch if something hangs.

## Testing

All tests run from `scripts/test`, without a terminal.

| What | Test |
|---|---|
| Frame drawing | Building a frame is a function from the run's state to text, tested without a terminal: only reached branches appear, nested as in the source; each shows its count and latest input; a branch reached within the highlight window carries the green code and an older one does not; a crash branch carries the red mark; long inputs are cut with `…`. |
| Latest input per branch | Fake coverage target in memory: after runs that hit a branch with different inputs, the branch's latest input is the last one. |
| Command line | `--live` parses (no value); `--live` without `--guided` exits 2 with usage; `--live` with stderr not a terminal (as in tests) falls back to status lines, exits 0, and still writes `summary.json` and `report.html`. |
| Ctrl-C | A guided run on a fixture that never covers every edge gets SIGINT after a moment: it exits 0 within a few seconds and has written `summary.json` and `report.html`. |
| Unchanged | Every existing test passes unchanged; runs without `--live` print exactly what they print now. |
| By hand | `dumbfuzz --guided --live --seed 1 -- targets/toy/toy-cov` in a real terminal: the funnel forms letter by letter, inputs change on the branches, the run stops by itself in well under a minute, and the terminal is left clean. |

## Success criteria

1. In a real terminal, `--guided --live --seed 1` on `toy-cov` shows the
   tree growing branch by branch, with inputs on the branches and the new
   branch in green, ending with all 15 edges covered and both bugs in red.
2. The run takes no more than ~20% longer than without `--live`.
3. The terminal is clean afterwards, including after an error or Ctrl-C;
   after Ctrl-C the summary and report are saved.
4. `scripts/test` passes locally and in CI, with no test needing a
   terminal.

## Left to the builder

- How the latest input per branch reaches the drawing code (a field kept
  by the guided loop, or the `on_run` callback receiving the run's input
  and coverage), as long as it is tested without processes.
- How the tree computed before fuzzing is shared with `write_report`.
- Exact colours, the highlight window (~1 s), the input display width,
  and the header layout.
- How "is stderr a terminal" is checked (`std::io::IsTerminal`).

## Results

Measured 2026-11-17, seed 1 on `toy-cov`, `--live` in a pseudo-terminal
(`script`) and plain `--guided` straight after:

| | `--live` | plain `--guided` |
|---|---|---|
| Time | 37.6 s | 38.0 s |
| Runs/sec | 248 | 245 |
| Frames drawn | 354 (~9.4 a second) | - |
| Result | 15/15 edges, both bugs, stopped by itself | the same |

The live map costs nothing measurable (criterion 2: at most ~20% slower).
Brody ran it in his own terminal ("looks great") and checked Ctrl-C by
hand. Success criteria 1-3 are met; 4 waits on CI.

Found while building it (plan Task 5): a terminal's Ctrl-C reaches the
whole process group, so the forkserver now has its own; and a Ctrl-C that
lands while waiting in `poll` gives `EINTR`, which `read_status` now
retries.
