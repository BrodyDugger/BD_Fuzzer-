<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Dumb Fuzzer: Design

Date: 2026-10-05
Status: Approved 2026-10-05; implemented 2026-10-21 (Tasks 1-6), bug types 2026-10-26 (Task 7)
Plan: [`2026-10-05-starting_plans.md`](../plans/2026-10-05-starting_plans.md)

## Purpose

`dumbfuzz` sends purely random inputs to a target program and saves the
inputs that crash it. It has no mutation and no coverage feedback.

It is step 1 of a coverage-guided fuzzer built over the semester, and it
serves two roles:

- **Foundation.** Later steps build on this code: a coverage map from an
  LLVM pass, mutation, a corpus, a forkserver, and in-process targets.
- **Baseline.** Every later step is measured against its numbers.

## Scope

**In:**
- random input generation from a seed
- running a target as a new process per input, with the input on stdin or
  in a file (`@@`)
- detecting crashes through ASan reports and fatal signals, plus timeouts
- saving crashing inputs
- run statistics and a JSON summary
- an ASan-instrumented toy target with planted bugs

**Should have (low priority):** counting crashes by ASan bug type.

**Out:** mutation, coverage feedback, a corpus, crash minimization, a
forkserver, in-process targets, and saving the summary on Ctrl-C.

## Decisions

| Decision | Why |
|---|---|
| Fuzzer in Rust (stable); toy target in C, built by clang with `-fsanitize=address` | ASan for Rust code needs nightly. ASan on a C target is the standard setup. |
| One `Target` trait now. Other interfaces (generator, observer, feedback, corpus) come when coverage-guided fuzzing brings their second implementation. | A process-per-input target and an in-process target are both planned, so `Target` is the one interface known to need two versions. Building interfaces before a second version exists means guessing their shape. |
| Process-per-input first; in-process later if time allows | It matches the toy and real command-line tools, and it is what an AFL-style coverage map and forkserver build on. |
| Input via stdin, or via a file when the command contains `@@` | Many real tools only read a named file. `@@` is AFL++'s convention. |
| `serde_json` is the only dependency, used only for the summary | Hand-written JSON with escaped command strings is easy to get wrong. |
| The seed defaults to the clock and is always printed and recorded | Repeated runs sample different inputs, and any run can still be replayed. |

## Components

```
            ┌──────────── fuzz loop ────────────┐
 Rng ──► random_input ──► Target::run ──► Outcome ──► crash store
                                │                 └──► Stats ──► summary.json
                         ProcessTarget
```

- **`Target` trait:** `fn run(&mut self, input: &[u8]) -> io::Result<Outcome>`.
  - It takes `&mut self` so later versions (a forkserver, an in-process
    harness) can keep state between runs.
  - `Err` means the target could not be run at all, which is fatal.
- **`Outcome`:** `Ok`, `Crash { report: String }`, or `Timeout`. It carries
  no process details (no exit status, no process ID), so an in-process
  target can return it too.
- **`ProcessTarget`:** built from a command (program plus arguments) and a
  timeout.
  - If any argument is `@@`, each input is written to one temp file, reused
    for every run, and `@@` is replaced with its path. Otherwise the input
    goes to stdin.
  - stdin is written and stderr is read on separate threads, so a full pipe
    cannot stall the timeout.
  - A run is a **Crash** if stderr contains `ERROR: AddressSanitizer` or the
    process was killed by a signal. Any other exit, whatever the exit code,
    is **Ok**. A target still running at the deadline is killed and is a
    **Timeout**.
- **`Rng` and `random_input`:** a seeded xorshift64* generator. Each input
  has a length uniform in `0..=max_len` and random bytes.
- **Crash store:** writes `<out>/crashes/crash-<hash>` (the input) and
  `crash-<hash>.txt` (the report). The same input is stored once.
- **`Stats`:** counts runs, crashes, unique crashing inputs, and timeouts.
  It also tracks elapsed time, runs per second, and the first crash (run
  number and seconds). Bug-type counts are the should-have.
- **Fuzz loop:** `fuzz(target: &mut dyn Target, cfg: &Config) -> io::Result<Stats>`.
  It knows only the trait.
- **Toy target (`targets/toy/`):** reads stdin. It has two planted bugs:
  - **easy:** first byte `B` and more than 8 bytes → `heap-buffer-overflow`.
    About 1 in 300 random inputs hits it.
  - **hard:** input starts with `FUZZ` → `heap-use-after-free`. About 1 in
    4 billion; a dumb fuzzer should never find it.

## Behavior

```
dumbfuzz [options] -- <program> [args...]      # @@ in args = input file
```

| Option | Default | Meaning |
|---|---|---|
| `--iterations N` | 10000 | stop after N runs |
| `--duration SECS` | none | stop after this many seconds; with both, whichever comes first |
| `--seed N` | from the clock | recorded in the summary |
| `--max-len N` | 64 | longest input generated |
| `--timeout-ms N` | 3000 | per-run time limit (was 1000; raised 2026-10-21, ISSUE-0003: an ASan crash report takes ~400 ms, and under load a crash ran past 1 s and was counted as a timeout) |
| `--out DIR` | `out/` | crashes and summary go here |

**Output:**
- one status line per second on stderr (runs, runs/sec, crashes, timeouts)
- `out/crashes/`
- `out/summary.json`:

```json
{"seed": 1, "command": ["./toy"], "execs": 10000, "elapsed_secs": 12.4,
 "execs_per_sec": 806.5, "crashes": 31, "unique_crash_inputs": 31,
 "timeouts": 0, "first_crash": {"execs": 212, "secs": 0.27},
 "bug_types": {"heap-buffer-overflow": 31}}
```

`first_crash` is `null` when nothing crashed. `bug_types` may be `{}` until
the should-have is done.

**Exit codes:**
- `0`: the run completed, whether or not anything crashed.
- `1`: the target cannot be started, or `out/` cannot be written. The first
  run surfaces either problem, so a typo fails at once instead of producing
  a clean-looking run.
- `2`: bad arguments, printed with a usage line.

## Testing

All tests run from `scripts/test`, locally and in CI.

| Layer | Test |
|---|---|
| `Rng`, `random_input`, argument parsing | Unit tests: same seed gives the same output, values stay in bounds, every flag and error case. |
| `ProcessTarget` | Fixture scripts, each a target that misbehaves in one way: dies by SIGSEGV, prints a fake ASan report, ignores a 1 MB input, writes 200 KB to stderr, hangs, path doesn't exist. Plus an `@@` script that crashes only when its file contains `boom`. |
| Fuzz loop and `Stats` | A fake `Target` in memory, for example one that crashes on call 5. Checks run counts, `first_crash.execs == 5`, timeouts, and that crashes are saved. No processes involved. |
| `summary.json` | Parse the file back and check every field, including `first_crash: null` when nothing crashed. |
| Command line | Run the built binary and check exit codes 2, 1, and 0. |
| End to end | The toy with seed 1 and 700 runs (3000 was too slow at ~25 runs/sec, ISSUE-0003): the easy bug is found, every saved input starts with `B`, and `first_crash` is run 626. |
| Toy target | `targets/toy/test.sh`: benign inputs exit 0, and each bug produces its ASan report. |

## Success criteria

1. It finds the toy's easy bug within 3000 runs with seed 1.
2. A 60-second run never reports `heap-use-after-free`. This is checked by
   hand and recorded below.
3. The same seed and command produce the same inputs and the same crash
   files.
4. `summary.json` is valid and has every field above.
5. The fuzz loop depends only on `&mut dyn Target`, and is tested with a
   fake target.
6. `scripts/test` passes in CI.

## Future steps

- **Coverage-guided step:** an LLVM pass writes a shared-memory coverage
  map. Add the generator, observer, feedback, and corpus interfaces as
  their second implementations appear. Add a forkserver `Target`.
- **In-process `Target`:** a libFuzzer-style harness, if time allows. It
  must return the same `Outcome`, which is why `Outcome` stays free of
  process details.

## Results

Measured 2026-10-21 in the dev container on WSL2, with
`dumbfuzz --duration 60 --seed 1 -- targets/toy/toy`:

| | |
|---|---|
| Runs | 1424 in 60.0 s |
| Runs/sec | **23.7** (the example above assumed ~800) |
| First crash | run **626**, at 25.3 s |
| Crashes | 2, both unique; both inputs start with `B` (61 and 28 bytes) |
| Bug types | `heap-buffer-overflow` only; no `heap-use-after-free` |
| Timeouts | 0 |

What it shows:

- **The success criteria hold.** The easy bug is found well within 3000
  runs (run 626), and the hard bug is not found. The first crash is run 626
  every time with seed 1: the end-to-end test asserts it, and the crash file
  `crash-c93ea08bd79d4654` has the same name in every run.
- **The baseline measures ASan startup, not the fuzzer** (ISSUE-0003). Each
  run of the ASan-built toy costs ~60 ms to start (2.5 ms without ASan),
  and a crash ~400 ms more for the symbolized report. Process-per-input pays
  this on every run. This is the number a forkserver should beat.
- **The per-run timeout was raised from 1 s to 3 s.** At 1 s a crash under
  load ran past the limit and was counted as a timeout.
- **Not yet measured:** the same run on plain Linux (Codespaces or CI) to
  see how much of the startup cost is WSL2.
