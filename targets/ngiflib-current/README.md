<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# ngiflib-current target

The **current** [ngiflib](https://github.com/miniupnp/ngiflib) (a small GIF
decoder), fuzzed for a robustness / coverage **baseline** — there is no planted
bug here, unlike the old, known-bug target in [`../ngiflib`](../ngiflib). The
question this target answers is: pointed at up-to-date real code, does the
fuzzer find a weakness, and how much of the decoder does it reach?

- **Version:** commit `cfbedecfeca66e22b62c37b85fcad5aa825625d7`
  (2025-03-16), current master when this target was built.
- **Not committed.** ngiflib has no license: its files say "all rights
  reserved". So the code is **not** in this repository. `make` downloads it
  from GitHub (retrying a few times, so a one-off CI network hiccup does not
  fail the build) and checks the SHA-256 of the two files it uses
  (`ngiflib.c`, `ngiflib.h`) against the hashes in the [Makefile](Makefile); a
  mismatch stops the build. The download lands in `vendor/`, which git
  ignores. `make distclean` removes it.

## Building and running

```
make                       # downloads, checks, builds ngiflib-current-cov
printf '0' | cat - a.gif | ./ngiflib-current-cov   # decode a.gif as indexed
printf '1' | cat - a.gif | ./ngiflib-current-cov   # decode it as true colour
./ngiflib-current-cov < crash-file # replay a crash the fuzzer saved
```

The **first input byte** picks the colour mode: even → indexed (8-bit),
odd → true colour (24-bit). The rest of the input is the GIF.

## What changed from the old target

The harness is the old target's, with **one required edit**: current ngiflib
tracks how many input bytes are left (`g->input.buffer.count`), so the harness
sets that count alongside the byte pointer. That byte count is exactly what the
old `3bb9980` lacked — the old target's dominant "bug 4" (memory mode reads
past the end because it has no length) is **fixed** in this version. The screen
decode API (`struct ngiflib_gif`, `LoadGif`, `GifDestroy`, the mode flags) is
otherwise unchanged. ngiflib itself is never edited.

## The screen-size cap

Before decoding, the harness reads the logical screen width and height and
skips any GIF over **1,000,000 pixels**. In true colour ngiflib allocates and
fills `4 x width x height` bytes, which two byte edits can push toward 17 GB
and get the run killed for memory. The cap only skips the input; it never pads
or copies it, so ASan still sees every access. A GIF too short to carry a
screen size (under 10 bytes) is never capped.

## The samples

`samples/` holds tiny valid GIFs for `dumbfuzz --samples`, written byte by byte
by [make_samples.py](make_samples.py) (re-running gives identical files). Each
is a mode byte followed by a small valid GIF; the eight cover both colour
modes, both signatures (`GIF87a` and `GIF89a`), local and global palettes, an
animation, a transparent colour, and LZW code sizes 2 and 4. Unlike the old
target, there is no "two edits from a known bug" rule — there is no planted bug
to stay away from, so these are simply good coverage seeds.

## Results

A baseline campaign, run 2026-12-24: `dumbfuzz --guided --samples samples/
--seed S --duration 300` (the release build) against `ngiflib-current-cov`,
for seeds 1–5, 300 s each (~24 min total).

| seed | runs | runs/s | edges | corpus | crashes |
|---|---|---|---|---|---|
| 1 | 161,239 | 537 | 169 / 243 | 45 | 0 |
| 2 | 170,905 | 570 | 169 / 243 | 43 | 0 |
| 3 | 169,733 | 566 | 167 / 243 | 45 | 0 |
| 4 | 176,547 | 588 | 168 / 243 | 43 | 0 |
| 5 | 166,918 | 556 | 170 / 243 | 44 | 0 |

**Nothing crashed** — no crash, timeout, or out-of-memory across ~845,000
mutated inputs in all. Every seed converged to the same place: ~69 % of
ngiflib's 243 edges (167–170) and a corpus of ~44, tightly clustered, so the
result is about the code and the seeds, not luck. This is the robustness
baseline: the current decoder shrugs off the kind of malformed input that the
old `3bb9980` fell over on at once — consistent with every one of that
version's known bugs (1–4) now decoding cleanly here (see `test.sh`).

That is the expected, lower-value outcome for a maintained target, and it is
worth stating plainly: against this harness, samples, and budget the fuzzer
found no weakness. The ~31 % of edges never reached are the ceiling of what
these eight small seeds plus byte-level mutation explore in 300 s; pushing past
it (richer seeds, a longer budget, or structure-aware mutation — a long-term
TODO) is where a current target like this would next earn its keep. The next
rung, current cJSON, is expected to be a clean baseline too, for the same
reason (it is fuzzed continuously by OSS-Fuzz).

Budget and rate are wall-clock and machine-dependent (duration-bound), so the
runs/s and exact run counts will vary; the coverage and the zero-crash result
are the reproducible part.

## Benchmark (2026-12-28): dumbfuzz vs libFuzzer vs AFL++

Even-footing coverage comparison — the same `harness.c`, pinned source, seeds,
and `dict`, driven by all three engines; coverage of `vendor/ngiflib.c` measured
by one neutral llvm-cov build (regions out of 446), median [min–max] over
3 trials × 300 s. Run with `scripts/benchmark ngiflib-current`. **0 crashes** by
any engine.

| engine | regions | lines | funcs |
|---|---|---|---|
| dumbfuzz | 363 [361–367] | 598 | 12 |
| libfuzzer | 367 [364–368] | 608 | 12 |
| afl | 366 [363–367] | 607 | 12 |

dumbfuzz finishes a **close third, within ~1.1 %** of libFuzzer (363 vs 367),
reaching the same 12 functions — competitive on this binary-format target too.
Full method and both targets:
[benchmark spec Results](../../docs/specs/2026-12-28-fuzzer-benchmark-design.md).
