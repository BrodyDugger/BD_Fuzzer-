<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# dumbfuzz

A coverage-guided fuzzer written from scratch in Rust — forkserver execution,
its own LLVM coverage instrumentation, crash triage with minimization, and
structure-aware mutation. It rediscovers real CVEs in old C libraries and, on
clean code, keeps pace with libFuzzer and AFL++ to within ~1% on coverage.

## What it does

Given a target binary that exposes `int LLVMFuzzerTestOneInput(const uint8_t*,
size_t)`, dumbfuzz drives it with mutated inputs, watches which edges of the
target get covered, keeps the inputs that reach new code, and reports and
shrinks any crash it finds.

- **Forkserver execution** — the target is started once and forked per input,
  reaching ~255–312 runs/s versus ~24 runs/s for the naive spawn-per-input
  baseline.
- **Own coverage instrumentation** — a small runtime over Clang's
  `trace-pc-guard` / `pc-table`, so edge coverage needs no third-party fuzzing
  engine linked into the target.
- **Coverage-guided loop** — an edge-coverage corpus; inputs that open new
  edges are kept and re-mutated.
- **Crash handling** — crashes are saved, de-duplicated by a symbolized stack
  fingerprint, and minimized to a 1-minimal reproducer. A crash "lineage" that
  keeps re-finding the same bug is de-prioritized so the budget goes elsewhere.
- **Structure-aware mutation** — an AFL-style token dictionary (`--dict`) plus
  corpus splicing; with no `--dict` the byte-level mutation stream is unchanged.
- **Live coverage map** — `--live` draws the target's branch tree filling in as
  the run proceeds.
- **Guardrails** — per-run timeout and `--rss-limit-mb` memory cap; `Ctrl-C`
  stops a run cleanly.

## Results

- **Toy target** — finds a planted use-after-free and stops itself in ~30 s.
- **cJSON (old)** — rediscovers **CVE-2016-10749** across seeds (seconds to
  tens of seconds); a wider harness also surfaces a `cJSON_Minify` buffer
  overflow.
- **ngiflib (old)** — rediscovers **CVE-2019-16346** in 4 of 5 seeds.
- **Benchmark vs libFuzzer and AFL++** — same harness, pinned source, seeds, and
  dictionary for all three; coverage of the vendored library measured by one
  neutral `llvm-cov` build, median over 3 trials × 300 s. On the clean current
  libraries dumbfuzz is a close third, within ~1%:

  | target (regions covered) | dumbfuzz | libFuzzer | AFL++ |
  |---|---|---|---|
  | cJSON (of 1950) | 993 | 1000 | 997 |
  | ngiflib (of 446) | 363 | 367 | 366 |

  All three reach the same functions, with no crashes on the clean libraries.
  Full method and numbers: [docs/specs/2026-12-28-fuzzer-benchmark-design.md](docs/specs/2026-12-28-fuzzer-benchmark-design.md).

## Build and run

**Toolchain:** Rust (stable) + Cargo, Clang with the sanitizer runtime
(`clang`, `libclang-rt-dev`), LLVM tools (`llvm-symbolizer`, and
`llvm-cov`/`llvm-profdata` for the benchmark), `make`, `curl`, `jq`, `python3`,
and AFL++ (for the benchmark only). Target library sources (cJSON, ngiflib) are
downloaded at build time at a pinned commit and checksum-verified; they are not
vendored into this repo.

```sh
- Toy Build:
 - `make -C targets/toy`
- Dumb Fuzz:
 - `cargo run --release --manifest-path fuzzer/Cargo.toml -- -- targets/toy/toy`
- Guided Fuzz:
 - `cargo run --release --manifest-path fuzzer/Cargo.toml -- --guided -- targets/toy/toy-cov`
- Guided Live Map Fuzz:
 - `cargo run --release --manifest-path fuzzer/Cargo.toml -- --guided --live -- targets/toy/toy-cov` 
- cJSON:
 - `make -C targets/cjson`
 - `cargo run --release --manifest-path fuzzer/Cargo.toml -- --guided --live --duration 60 --out out/cjson -- targets/cjson/cjson-cov`
 - From sample files: `cargo run --release --manifest-path fuzzer/Cargo.toml -- --guided --samples targets/cjson/samples --duration 99 --out out/cjson-samples -- targets/cjson/cjson-cov`
 - Always give a real target a limit (`--duration` or `--iterations`), or stop it with Ctrl-C: unlike the toy, it has code no input can reach, so the run never ends by itself.
- Other Options:
 - | Flag | Meaning |
   |---|---|
   | `--seed N` | RNG seed, so a run can be repeated |
   | `--iterations N` | stop after N runs |
   | `--duration S` | stop after S seconds |
   | `--max-len N` | maximum input length (default 64) |
   | `--timeout-ms N` | time limit per run |
   | `--out DIR` | output folder (default `out/`) |
   | `--samples DIR` | with `--guided`: start from the files in DIR, such as `targets/cjson/samples` |
   | `--dict FILE` | with `--guided`: structure-aware mutation from an AFL-style token dictionary, such as `targets/cjson/dict` |

- Campaign (multi-seed guided run): `scripts/campaign` builds the target and the
  release fuzzer, runs seeds `1..N`, and prints a Results table. It picks up the
  target's `samples/` and `dict` automatically.
 - Run it: `scripts/campaign <target> [seeds] [duration]`, e.g. `scripts/campaign cjson-current` (defaults: 5 seeds, 300s each) or a quick look `scripts/campaign cjson-current 3 120`.
 - Re-print a finished run's table without re-fuzzing: `scripts/campaign --format <run-dir>`.
 - A real campaign is slow (minutes per seed) and machine-variable, so `scripts/test` never runs one.
 - Options (environment variables):
 - | Variable | Effect |
   |---|---|
   | `CAMPAIGN_LIVE=1` | draw dumbfuzz's live coverage map while each seed runs (via `script(1)`, so the per-seed log is still captured) |
   | `CAMPAIGN_DRY_RUN=1` | print the per-seed command(s) and stop — no build, no fuzzing; a preview |
   | `CAMPAIGN_NO_DICT=1` | skip the token dictionary (the A/B control arm) |
   | `CAMPAIGN_OUT=DIR` | where run output goes (default: a fresh temp dir, whose path is printed at the end) |


**Tests:** `scripts/test` runs every target's checks plus the full Rust test
suite (CI runs it on each push).

**Multi-seed campaign:** `scripts/campaign <target> [seeds] [duration]` runs
several seeds and prints a coverage/crash table. `CAMPAIGN_LIVE=1` shows the
live map; `CAMPAIGN_DRY_RUN=1` previews the commands.

**Benchmark:** `scripts/benchmark [target...]` builds libFuzzer/AFL++/coverage
binaries from the same harness, runs all three engines, and prints the
comparison table.

## Layout

| Path | What |
|---|---|
| `fuzzer/` | the `dumbfuzz` Rust crate (engine, coverage, triage, mutation, report) |
| `targets/` | fuzz targets: `toy`, `cjson`, `ngiflib`, and clean current builds, each with a harness, seeds, and a dictionary |
| `scripts/` | `test`, `campaign`, `benchmark` |
| `docs/specs/`, `docs/plans/` | design docs and the implementation plans built from them |
| `issues/` | a file-based log of bugs found and fixed during development |

## License

MIT — see [LICENSE](LICENSES/LICENSE). Downloaded third-party library sources keep their
own licenses (cJSON is MIT; ngiflib is fetched at build time, not redistributed
here).
