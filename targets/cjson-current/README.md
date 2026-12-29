<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# cjson-current target

The **current** [cJSON](https://github.com/DaveGamble/cJSON) (a small JSON
parser), fuzzed for a robustness / coverage **baseline** — there is no planted
bug here, unlike the old, known-bug target in [`../cjson`](../cjson). The
question this target answers is: pointed at up-to-date real code, does the
fuzzer find a weakness, and how much of the parser does it reach?

- **Version:** commit `c859b25da02955fef659d658b8f324b5cde87be3`
  (release **v1.7.19**, 2025-09-09), the current release when this target was
  built.
- **Not committed.** cJSON is MIT-licensed, so its code *could* live in the
  repo — but for consistency with the other current targets it is **not**
  committed here. `make` downloads it from GitHub (retrying a few times, so a
  one-off CI network hiccup does not fail the build) and checks the SHA-256 of
  the two files it uses (`cJSON.c`, `cJSON.h`) against the hashes in the
  [Makefile](Makefile); a mismatch stops the build. The download lands in
  `vendor/`, which git ignores. `make distclean` removes it.
- **For fuzzing only** — do not use this copy for anything else.

## Building and running

```
make                                     # downloads, checks, builds cjson-current-cov
printf '0{"a":[1,2]}' | ./cjson-current-cov   # parse, then print/copy/look up
printf '1{"a": [1, 2]}' | ./cjson-current-cov # minify in place
./cjson-current-cov < crash-file              # replay a crash the fuzzer saved
```

The **first input byte** picks what is called: even → parse the rest and use
the result (print every way, duplicate, look up every item); odd → minify the
rest in place. The rest of the input is the JSON text. By hand, use `0` and
`1`.

## What changed from the old target

Nothing in the harness: it is [`../cjson/harness.c`](../cjson/harness.c)
verbatim, and it compiles against current `cJSON.h` unchanged — the public API
it uses (`cJSON_Parse`, the four `cJSON_Print*` forms, `cJSON_Minify`,
`cJSON_Duplicate`, `cJSON_GetArraySize` / `cJSON_GetArrayItem` /
`cJSON_GetObjectItem` / `cJSON_HasObjectItem`) is long-stable. cJSON itself is
never edited.

What changed is upstream: the old target's four known read-past-the-end bugs
are all **fixed** in this version and no longer crash it —
[CVE-2016-10749](https://nvd.nist.gov/vuln/detail/CVE-2016-10749) in
`parse_string`, and three overflows in `cJSON_Minify` (an unclosed string, an
unclosed comment, and a string ending in a backslash). `test.sh` runs those
four old triggers and asserts each now runs clean.

## The samples

`samples/` holds small, ordinary JSON inputs for `dumbfuzz --samples`, carried
over verbatim from the old cJSON target. Each is a mode byte followed by a
little JSON: a whole object, an array, a string, a number, a nested structure,
an object key, and one minify-mode seed. They let a run start past what it
cannot build a byte at a time. Unlike the old target there is no "an edit or
two from a known bug" caveat — there is no planted bug to stay away from, so
these are simply good coverage seeds.

## Results

A baseline campaign, run 2026-12-24: `dumbfuzz --guided --samples samples/
--seed S --duration 300` (the release build) against `cjson-current-cov`, for
seeds 1–5, 300 s each.

| seed | runs | runs/s | edges | corpus | crashes |
|---|---|---|---|---|---|
| 1 | 174,609 | 582 | 299 / 816 | 64 | 0 |
| 2 | 171,319 | 571 | 311 / 816 | 69 | 0 |
| 3 | 180,512 | 602 | 282 / 816 | 59 | 0 |
| 4 | 180,031 | 600 | 300 / 816 | 69 | 0 |
| 5 | 170,292 | 568 | 283 / 816 | 60 | 0 |

**Nothing crashed** — no crash, timeout, or out-of-memory across ~877,000
mutated inputs in all. Every seed landed in the same band: ~35–38 % of cJSON's
816 edges (282–311) and a corpus of ~60–69, tightly clustered, so the result is
about the code and the seeds, not luck. This is the robustness baseline: current
cJSON shrugs off the malformed input that crashed the old `3a7bd69` at once —
consistent with all four of that version's known read-past-the-end bugs now
running cleanly here (CVE-2016-10749 and the three `cJSON_Minify` overflows; see
`test.sh`).

That is the expected, lower-value outcome for a target that OSS-Fuzz has
hammered for years, and it is worth stating plainly: against this harness,
samples, and budget the fuzzer found no weakness. The coverage is lower than
current ngiflib's ~69 % because the number is a fraction of a much larger edge
total (816 vs 243) — the harness drives cJSON's whole parse / print / duplicate
/ look-up / minify surface — and eight tiny JSON seeds plus byte-level mutation
only reach so far into it in 300 s. Pushing past that ceiling (richer seeds, a
longer budget, or structure-aware mutation — a long-term TODO) is where a
maintained target like this would next earn its keep.

**Update (2026-12-27):** structure-aware mutation landed (`--dict`, a JSON
token dictionary + corpus splicing). In a same-budget A/B (3 seeds × 150 s) it
reached **304–313 / 816 edges with the dictionary vs 280–298 without** — a win
on every seed that clears the ~35 % wall (313/816 ≈ 38 %). Still no crash: the
gain is reach, not a found weakness. See the
[spec Results](../../docs/specs/2026-12-27-structure-aware-mutation-design.md).

Budget and rate are wall-clock and machine-dependent (duration-bound), so the
runs/s and exact run counts will vary; the coverage band and the zero-crash
result are the reproducible part.

## Benchmark (2026-12-28): dumbfuzz vs libFuzzer vs AFL++

Even-footing coverage comparison — the same `harness.c`, pinned source, seeds,
and `dict`, driven by all three engines; coverage of `vendor/cJSON.c` measured
by one neutral llvm-cov build (regions out of 1950), median [min–max] over
3 trials × 300 s. Run with `scripts/benchmark cjson-current`. **0 crashes** by
any engine.

| engine | regions | lines | funcs |
|---|---|---|---|
| dumbfuzz | 993 [988–993] | 1077 | 42 |
| libfuzzer | 1000 | 1090 | 42 |
| afl | 997 [992–997] | 1084 | 42 |

dumbfuzz finishes a **close third, within ~0.7 %** of libFuzzer (993 vs 1000)
and reaching all the same 42 functions — competitive with the mature tools, not
ahead of them. With the shared dictionary and the full budget it nearly erased
the gap the no-dict 3 s spike showed (842 → 993). Full method and both targets:
[benchmark spec Results](../../docs/specs/2026-12-28-fuzzer-benchmark-design.md).
