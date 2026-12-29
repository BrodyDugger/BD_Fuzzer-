<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Fuzzer Benchmark: dumbfuzz vs libFuzzer vs AFL++ — design

**Date:** 2026-12-28

## Intent and why

The project's north star is a fuzzer that is *objectively better than the latest
one built*. Until now "better" has been measured only against dumbfuzz's own
past runs (the campaign tables). This builds the missing yardstick: a fair,
head-to-head comparison of dumbfuzz against the two mature, widely-used
coverage-guided fuzzers — **libFuzzer** and **AFL++** — on the same code, so the
claim can be backed with numbers (or honestly revised).

The chosen venue is the **clean current targets** (`cjson-current`,
`ngiflib-current`). These have no known bugs, so the comparison is a pure
*exploration* story: given the same start and the same wall-clock, which engine
reaches more of the code under test. Crashes are not expected and are recorded
only as a bonus if they occur.

## Goals

- A fair, reproducible comparison of dumbfuzz, libFuzzer, and AFL++ on
  `cjson-current` and `ngiflib-current`.
- **One neutral coverage yardstick** applied identically to all three engines:
  replay each engine's resulting corpus through a single
  `-fcoverage-mapping` build of the *same* harness + target source, and report
  llvm-cov region / line / function coverage of the vendored library file.
- Report the headline metric (region coverage) as **median + range over N
  independent trials**, because a single trial is noise.
- A `scripts/benchmark` wrapper that automates build → run → replay → table,
  in the spirit of `scripts/campaign`, plus a committed write-up of the result.

## Non-goals

- Crash-finding or time-to-bug comparison (that is the *old buggy* targets; not
  this project — the clean targets have no bugs to find).
- Coverage-over-time growth curves (FuzzBench-style). Final-corpus coverage
  only; curves are a possible later extension.
- Tuning any engine for maximum performance beyond the shared inputs. Every
  engine runs from the same seeds *and the same token dictionary*
  (`targets/<target>/dict`), and is otherwise near-default — no per-engine
  schedules, CMPLOG, value profiles, etc. Even footing over cleverness.
- Throughput as a comparison axis. The engines differ by design (libFuzzer and
  AFL++ run in-process/persistent; dumbfuzz uses a forkserver), so execs/sec is
  reported as *context*, never as the verdict.

## Anti-goals (what would make this a failure even if it runs)

- A comparison that isn't apples-to-apples: a different harness, different
  target source, a different seed corpus, or each engine's *self-reported*
  coverage (their instrumentation differs — self-reported numbers are not
  comparable). The whole value is the shared harness/source/seeds and the one
  neutral yardstick.
- A result dressed up to make dumbfuzz look good. If the mature tools win, the
  write-up says so plainly; the measurement is the deliverable either way.

## Constraints

- Same harness entry point for all engines: `int LLVMFuzzerTestOneInput(const
  uint8_t *data, size_t size)` — already how both targets are written
  (`targets/*/harness.c`), and exactly libFuzzer's entry point. AFL++'s
  `afl-clang-fast -fsanitize=fuzzer` consumes the same harness.
- Same pinned target source and the same checksum machinery the targets already
  use (do not re-vendor or fork the source for the benchmark).
- Same seed corpus for every engine: `targets/<target>/samples/`.
- Toolchain already present in the container: `clang`/`llvm-cov`/`llvm-profdata`
  21, `afl-fuzz`/`afl-clang-fast` (AFL++ 5.04a), `cargo-fuzz` 0.13.2 (cJSON/
  ngiflib are C, so libFuzzer is used via `clang -fsanitize=fuzzer`, not
  cargo-fuzz; cargo-fuzz remains available for any future Rust target).
- A real benchmark is slow and machine-variable, so — like `scripts/campaign` —
  it is **never run by `scripts/test`**. Only its fast, pure-formatting parts
  are covered by CI, against canned fixtures.

## Approaches considered

- **A — Final-corpus coverage via one neutral llvm-cov build (CHOSEN).** Run each
  engine for a fixed budget × N trials; replay each resulting corpus (seeds ∪
  the inputs the engine kept) through a single `-fcoverage-mapping` binary;
  report llvm-cov region/line/function coverage. Standard practice, tool-neutral,
  needs **zero changes to dumbfuzz**, fastest to a real result. *Chosen because
  it is the honest minimum that answers the question, and the spike proved it
  works end to end.*
- **B — Coverage-over-time curves.** A, plus periodic corpus snapshots replayed
  to plot coverage vs wall-clock. More convincing visually, substantially more
  plumbing and bookkeeping. *Deferred: an additive follow-on if the A result
  warrants it.*
- **C — Dual yardstick (llvm-cov + dumbfuzz's own 816-edge metric).** A, plus
  report dumbfuzz's edge count so numbers tie back to existing README figures.
  *Deferred: needs a new "measure edges of a given corpus" path in dumbfuzz; the
  llvm-cov numbers stand on their own without it.*

## Methodology (the how, as decided)

**Engines and how each is built, from the one harness + pinned source:**

| Engine | Build | Run (budget S, trial t) | Corpus location |
|---|---|---|---|
| dumbfuzz | existing `make` `*-cov` binary (forkserver, trace-pc-guard) | `dumbfuzz --guided --samples samples --dict <dict> --seed t --duration S --out …` | `<out>/corpus/` |
| libFuzzer | `clang -O1 -g -fsanitize=fuzzer,address` harness + vendored source | `./<t>-libfuzzer -max_total_time=S -seed=t -dict=<dict> <corpus-dir>` (corpus seeded from `samples/`) | the corpus dir (grows in place) |
| AFL++ | `AFL_USE_ASAN=1 afl-clang-fast -fsanitize=fuzzer` harness + vendored source | `afl-fuzz -i samples -o <out> -x <dict> -V S -- ./<t>-afl` | `<out>/default/queue/` |
| yardstick | `clang -O0 -g -fsanitize=fuzzer -fprofile-instr-generate -fcoverage-mapping`, coverage on the **vendored library file only** | not fuzzed — replay driver | — |

All three engines run with the **same token dictionary** `targets/<target>/dict`
(AFL/libFuzzer dictionary format — the same file for all: libFuzzer `-dict=`,
AFL++ `-x`, dumbfuzz `--dict`), from the same seeds, so the comparison is even
footing: each engine gets the same structural hints, and only the engine itself
varies. The build targets live in each target's `Makefile` as explicit, separate
rules (not built by `all`), reusing the existing vendor download + checksum; the
coverage build instruments only `vendor/cJSON.c` / `vendor/ngiflib.c`, mirroring
the existing `-cov` convention so "coverage of the library" holds.

**The measurement (identical for every engine):**
1. After a trial, collect the engine's corpus.
2. Replay **seeds ∪ that corpus** through the one yardstick binary
   (`LLVM_PROFILE_FILE=…`), so every engine gets equal credit for the seeds.
3. `llvm-profdata merge` → `llvm-cov export -summary-only` → take the vendored
   library file's `regions`, `lines`, `functions` (covered / total).

**Fairness rules (locked):**
- Identical wall-clock budget S per trial across engines (the three "S seconds"
  flags are measured slightly differently per tool; documented, close enough).
- Identical seed corpus; identical pinned target source; identical harness.
- N independent trials per engine per target; report median and [min–max].
  dumbfuzz and libFuzzer take a per-trial seed; AFL++ uses its own entropy
  (documented), N trials still capture its variance.
- Same machine, runs not overlapped (one engine at a time) to avoid contention
  skew.

**Defaults (tunable, like the campaign):** N = 3 trials, S = 300 s, both
targets, all three engines → ~1.5 h total. Overridable by env/args.

**Output:** per target, a table — one row per engine — with region coverage
(covered/total, median [min–max]), line and function coverage, execs and
execs/sec (context only), and crashes (expected 0). Then one factual summary
line. No pass/fail verdict in the tool; the verdict is the written analysis.

## Deliverables

- `scripts/benchmark` — build the per-engine binaries + the yardstick, run the
  trials, replay corpora, print the comparison table. A `--format <dir>` path
  re-tabulates a finished run (as `scripts/campaign --format` does).
- Makefile rules in `targets/cjson-current/` and `targets/ngiflib-current/` for
  the libFuzzer, AFL++, and coverage-measure binaries.
- Fast CI coverage: the table formatter and the llvm-cov-export → row parsing
  tested in `scripts/test` against canned fixtures (export JSON / profdata),
  never a live benchmark.
- A committed write-up of the result: a **Benchmark** section in each target's
  `README.md` and a dated **Results** section appended to this design doc, with
  the honest verdict and the exact commands + commit to reproduce.

## What is left to the builder

- Exact Makefile rule wording and object reuse (follow the existing `-cov`
  rule style; reuse the vendor + checksum rules verbatim).
- The `scripts/benchmark` argument/env surface (mirror `scripts/campaign`:
  `BENCH_TRIALS`, `BENCH_DURATION`, `BENCH_OUT`, a dry-run if useful).
- The exact fixture shape for the CI formatter tests.
- AFL++ environment flags needed for a clean non-interactive run in this
  container (the spike used `AFL_SKIP_CPUFREQ`, `AFL_NO_AFFINITY`,
  `AFL_I_DONT_CARE_ABOUT_MISSING_CRASHES`; ASan via `AFL_USE_ASAN` at build and
  `ASAN_OPTIONS=abort_on_error=1:symbolize=0` at run).

## Honest caveats

- These are mature tools; the spike already shows dumbfuzz behind both at 3 s.
  The write-up reports whatever the 300 s runs show, including a loss — seeing
  where dumbfuzz lands against them is itself the point.
- All three engines share the same dictionary and seeds and are otherwise
  near-default; the comparison is of the engines, on even footing.
- "S seconds" differs subtly across the three tools' timing flags; documented.
- Coverage is of the *saved corpus*, not of every input executed (the standard
  FuzzBench-style measure); an engine that found and discarded a path gets no
  credit for it, same rule for all three.

## Validation (spike, 2026-12-28, throwaway)

Proved the full pipeline on `cjson-current` at 3 s each: the one harness built
under libFuzzer, AFL++, and the coverage yardstick; all three ran and produced
corpora; replay through the single llvm-cov binary gave comparable numbers —
libFuzzer 995/1950 regions, AFL++ 914, dumbfuzz 842, seeds-only 779. Method
confirmed; absolute numbers are not the real result (3 s, one trial).

## Results (2026-12-28)

3 trials × 300 s per engine, same harness / pinned source / seeds / dictionary;
region coverage of the vendored library file by one neutral llvm-cov build,
reported as median [min–max] over the trials. **0 crashes** by any engine on
either target (clean baselines, as expected). Reproduce:
`BENCH_OUT=<dir> scripts/benchmark` (cJSON at `c859b25`, ngiflib at `cfbedec`).

**cjson-current** (regions out of 1950)

| engine | regions | lines | funcs |
|---|---|---|---|
| dumbfuzz | 993 [988–993] | 1077 | 42 |
| libfuzzer | 1000 | 1090 | 42 |
| afl | 997 [992–997] | 1084 | 42 |

**ngiflib-current** (regions out of 446)

| engine | regions | lines | funcs |
|---|---|---|---|
| dumbfuzz | 363 [361–367] | 598 | 12 |
| libfuzzer | 367 [364–368] | 608 | 12 |
| afl | 366 [363–367] | 607 | 12 |

**Verdict (honest).** On even footing, **dumbfuzz finishes a close third on both
targets** — behind libFuzzer and AFL++, but by a thin margin: ~0.7 % of regions
on cJSON (993 vs 1000) and ~1.1 % on ngiflib (363 vs 367), reaching the same
functions as both. It does not beat the mature tools, but it is *competitive*
with them on coverage of clean code. Notably, the shared dictionary plus the
full 300 s budget closed almost the entire gap the no-dict 3 s spike showed
(cJSON 842 → 993): the project's own structure-aware work is most of what makes
dumbfuzz competitive here.

**Caveats.** Throughput (execs/sec) is not tabulated: the three report it in
incompatible formats and the design treats it as context, not the verdict — the
engines differ by design (in-process/persistent vs forkserver). This is
coverage of the *saved corpus* on clean targets; a bug-finding comparison on the
old buggy targets (time-to-CVE, unique crashes) is a separate, still-open rung.
