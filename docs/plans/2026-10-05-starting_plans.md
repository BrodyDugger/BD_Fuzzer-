<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Dumb Random Fuzzer Plan

**Goal:** `dumbfuzz` sends purely random inputs (no mutation, no coverage
feedback) to a toy C target built with AddressSanitizer (ASan), and saves
the inputs that crash it.

**Why:** It is step 1 of the coverage-guided fuzzer and the baseline every
later step is measured against. It should find the toy's easy bug quickly
and never find the hard one.

**Spec:** [`2026-10-05-dumb-fuzzer-design.md`](../specs/2026-10-05-dumb-fuzzer-design.md)
covers behavior, decisions, and success criteria. This plan is the order
of work.

## Constraints

- The fuzzer is Rust on the stable toolchain. `serde_json` (with `serde`)
  is the only dependency, used only for the summary.
- The target is C, because ASan on Rust code needs the nightly compiler.
- The fuzz loop knows only the `Target` trait.
- The same `--seed` gives the same inputs. Tests always pass a seed.
- Each task starts with a failing test, and `scripts/test` runs every test.

## Layout

```
targets/toy/   toy.c, Makefile (clang -O0 -g -fsanitize=address), test.sh
fuzzer/src/    rng.rs, input.rs, target.rs, process.rs, crash.rs,
               fuzz.rs, summary.rs, cli.rs, main.rs
fuzzer/tests/  process.rs, cli.rs, toy.rs, fixtures/*.sh
```

## Tasks

### 1. Toy target
- [x] `toy.c` reads stdin and has two bugs:
  - **easy:** first byte `B` and more than 8 bytes → heap-buffer-overflow
    (about 1 in 300 random inputs)
  - **hard:** input starts with `FUZZ` → use-after-free (about 1 in 4 billion)
- [x] `test.sh` checks that `""`, `hello`, `BBBBBBBB` (8 bytes), and `FUZ`
  exit 0, and that `BBBBBBBBB` and `FUZZ` produce the right ASan report.
- [x] `scripts/test` runs `test.sh`. Gitignore `targets/toy/toy`,
  `fuzzer/target/`, and `out/`.

### 2. Random inputs
- [x] `Rng::new(seed)` is xorshift64*, a small random number generator.
  Tests: the same seed gives the same sequence, and seed 0 doesn't get stuck
  at 0.
- [x] `range_inclusive(lo, hi)` and `fill_bytes(buf)`. Tests: results stay
  in bounds, both ends get hit, and `0..=usize::MAX` doesn't overflow.
- [x] `random_input(rng, max_len)` returns a random length in `0..=max_len`
  filled with random bytes.
- [x] `scripts/test` also runs `cargo test --manifest-path fuzzer/Cargo.toml`.

### 3. `Target` trait and `ProcessTarget` (stdin)
- [x] `target.rs`: `trait Target { fn run(&mut self, input: &[u8]) -> io::Result<Outcome>; }`
  and `enum Outcome { Ok, Crash { report: String }, Timeout }`.
- [x] `process.rs`: `ProcessTarget::new(command: Vec<String>, timeout)`.
  - The input goes to stdin, written on its own thread. stderr is read on
    another thread, so a full pipe can't stall the timeout.
  - **Crash** means stderr contains `ERROR: AddressSanitizer` or the process
    was killed by a signal. Any other exit code counts as **Ok**.
- [x] Each fixture script is a target that misbehaves in one way, with the
  result it should get:

  | Fixture | Behavior | Expected |
  |---|---|---|
  | `segv.sh` | kills itself with SIGSEGV | Crash |
  | `fake_asan.sh` | prints an ASan report, exits 1 | Crash |
  | `noread_exit3.sh` | ignores a 1 MB input, exits 3 | Ok |
  | `noisy.sh` | writes 200 KB to stderr | Ok |
  | `hang.sh` (`exec sleep`) | never finishes | Timeout in under 2 s |
  | a path that doesn't exist | | `Err(NotFound)` |

- [x] Against the real toy: benign input → Ok, and each bug → Crash with the
  right report.

### 4. `@@` file input
- [x] If any argument is `@@`, `ProcessTarget` writes each input to one
  temp file, reused for every run, and replaces `@@` with that file's path.
  stdin then gets nothing. Each target gets its own file (pid + counter),
  and dropping the target deletes it.
- [x] `boom.sh FILE` crashes only when FILE contains `boom`. Tests: `boom`
  → Crash, `fine` → Ok, and the same command without `@@` → Ok, which
  shows the input isn't passed as a file.
- [x] `show_path.sh` prints its `$1` and crashes, so tests can read the
  path back: `@@` is replaced, the file exists while the target lives and
  is gone after drop, and two targets get different files.

### 5. Crash store, stats, fuzz loop
- [x] `save_crash(dir, input, report)` writes `crash-<hash>` and
  `crash-<hash>.txt`. Tests: it creates nested directories that don't exist
  yet, the same input is stored once, and an empty input works. Also:
  different inputs get different files. The hash is FNV-1a (stable across
  Rust versions), and it returns `true` only for a new input, which the loop
  counts as `unique_crash_inputs`.
- [x] `fuzz(&mut dyn Target, &Config) -> io::Result<Stats>`.
  - `Stats` holds: `execs`, `crashes`, `unique_crash_inputs`, `timeouts`,
    `elapsed`, and `first_crash: Option<FirstCrash>` (a struct with `execs`
    and `secs` instead of a tuple, so it maps straight to the summary JSON).
  - `Config` holds `seed`, `iterations`, `duration`, `max_len`, and `out`;
    crashes go in `out/crashes/`. The per-run timeout stays on the target.
  - The loop stops at `iterations` or `duration`, whichever comes first.
- [x] Tests use **fake targets** (in-memory, no processes):
  - one that crashes on call 5: `first_crash.execs == 5`, and the crash is
    saved
  - one that never crashes: `first_crash` is `None`
  - one that always times out: the timeouts are counted
  - one that returns `Err`: `fuzz` returns `Err`
  - one that records its inputs: two runs with the same seed see identical
    inputs (and a different seed sees different ones)
  - one that sleeps 10 ms: `duration` 100 ms stops long before
    `iterations`
  - one that always crashes with `max_len` 0: 5 crashes, 1 unique input

### 6. Summary, command line, end to end
- [x] `summary.rs` writes `out/summary.json` using `serde_json`, with the
  fields in the spec. Test: parse it back, check every field, and check
  `first_crash: null` when nothing crashed.
- [x] `cli.rs` parses `dumbfuzz [options] -- <program> [args...]` with
  `--iterations`, `--duration`, `--seed` (defaults to the clock),
  `--max-len`, `--timeout-ms`, and `--out`.
  - Unit tests: the defaults, every flag, a missing `--` or program, an
    unknown flag, and a bad number.
- [x] `main.rs` prints the seed and a status line every second on stderr,
  and exits 0, 1, or 2. `tests/cli.rs` runs the built binary to check each
  exit code.
  - The status line comes from a `Progress` wrapper around the target, so
    `fuzz` stays free of printing.
  - `out/` is created before fuzzing, so an unwritable `--out` exits 1 at
    once even if nothing would crash.
- [x] **End to end** (`tests/toy.rs`): the toy with seed 1 and ~~3000~~ 700
  runs finds the easy bug, every saved input starts with `B`, and
  `first_crash` in the summary is ~~not null~~ run 626.
  - Changed 2026-10-21 (ISSUE-0003): the toy runs at ~25/sec here, so 3000
    runs would add ~2 min to every `scripts/test`. Seed 1 first hits the
    easy bug at run 626, so 700 runs is enough.
  - At the old 1 s default timeout, the crash report (~400 ms of ASan
    symbolizing) ran over under test load and was counted a Timeout. The
    default is now 3 s (`cli.rs`, spec), so the test uses the default.

### 7. (Low priority) Bug types
- [x] Get the bug type from the ASan report (`heap-buffer-overflow`, ...)
  and count it in `bug_types`. Test with the two reports from the toy.
  - `bug_type.rs`: the word after `ERROR: AddressSanitizer: `; a crash with
    no ASan report is `signal-<N>`; anything else is `unknown`. Unit tests
    use the first lines of real toy reports, plus the edge cases.
  - `Stats.bug_types` is a `BTreeMap` (sorted, so the summary is stable),
    counted per crash, so the counts add up to `crashes`.
  - The toy tests check `bug_type` of the live reports, and the end-to-end
    test checks `bug_types` is `{"heap-buffer-overflow": crashes}`.

## Done when

- [x] `scripts/test` passes locally and in CI.
- [x] By hand: run `dumbfuzz --duration 60 --seed 1 -- targets/toy/toy`.
  Write the runs per second and the first crash in the spec's **Results**
  section, and confirm there's no `heap-use-after-free`.
- [x] Check this plan off in `TODO.md`.
