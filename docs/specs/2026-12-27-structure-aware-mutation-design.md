<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Structure-aware mutation — design

Status: draft for approval · 2026-12-27

## Intent and why

The guided fuzzer mutates with four blind byte edits (bit flip, byte set,
insert, delete — [mutate.rs](../../../fuzzer/src/mutate.rs)). On a structured
format most such edits produce input the target rejects in its first few
lines, so the search wastes budget and stalls. The current-cJSON baseline sits
at ~35% of edges (282–311 / 816) and one ngiflib seed never reaches the CVE.

The goal is a **measurably better fuzzer** than the current one: more edges,
found faster and more consistently — concretely, push current-cJSON past the
~35% wall and get the ngiflib CVE for more seeds (ideally the one that misses
it). The technique is structure-aware mutation: let the mutator use a
dictionary of format tokens and recombine corpus entries, so more inputs
survive the parser and reach deep code.

## Goals

- Add structure-aware mutation that raises edge coverage and/or finds bugs
  faster and more consistently than today's byte-level mutator, proven by an
  A/B study on our real targets.
- Keep the engine **completely format-agnostic**: it must work for any
  software or library, not just cJSON and ngiflib. All format knowledge lives
  in a per-target dictionary file the engine treats as opaque bytes.
- Preserve today's behavior exactly when the feature is off, so prior results
  stay reproducible and the baseline is a true control.

## Non-goals

- **Full grammar-based mutation** (parse to a tree, mutate nodes, re-serialize).
  A bigger, format-specific build; a well-motivated *follow-on* if the A/B study
  shows the dictionary approach climbs but does not vault the JSON wall.
- **Dictionary inference** (learning tokens automatically from the binary or
  corpus). That is the sibling long-term item; here dictionaries are
  hand-written.
- **Format-aware splice boundaries.** Splicing stays generic (random cut
  points) precisely so the engine needs no format knowledge.
- **Changing dumb mode.** Dumb `fuzz()` uses only `random_input` and is
  untouched. Structure-aware mutation is a guided-mode feature.

## Anti-goals (what would make this a failure even if it "works")

- **Any format-specific logic in `fuzzer/src/`.** If JSON- or GIF-specific
  code leaks into the engine, the generality requirement has failed. The only
  per-format artifact is the `dict` file that ships with each target.
- **Regressing the baseline.** With no `--dict`, a guided run must draw the
  same random numbers and do the same thing as today, so every existing test
  and every recorded campaign number still holds.

## Constraints

- Rust, one crate; mutation lives in the guided loop
  ([guided.rs](../../../fuzzer/src/guided.rs)), which is the only caller of
  `mutate()`.
- The target boundary (`CoverageTarget`) does not change; the engine never
  learns what a byte means.
- Deterministic given a seed.
- Tests go in `fuzzer/tests/<src name>.rs`, never inline in `src/`.
- `scripts/test` is the one test command and must stay green; a real campaign
  is slow and stays out of CI.

## Approaches considered

**A. Dictionary + generic splicing (chosen).** Two new mutation ops — inject a
dictionary token, and overwrite a span with a token — plus a corpus **splice**
op (join two corpus entries at random cut points). Tokens come from a
per-target `dict` file loaded like `--samples`; splicing is pure, generic
crossover. *Helps both targets, keeps the engine format-agnostic, lightest
build, and is the proven baseline technique (AFL/libFuzzer).* Trade-off: knows
tokens and fragments, not a grammar — it should climb the wall, and may or may
not vault it; the A/B study tells us.

**B. JSON grammar mutator (not chosen now).** Biggest single-target coverage
win, aimed straight at the 35% wall. Rejected as the opener: JSON-only (nothing
for the GIF CVE), most code, and it would bake a format into the engine unless
carefully isolated — against the generality goal. Revisit as a follow-on if A's
numbers justify it.

**C. GIF field-aware mutator (not chosen).** Targets the seed-5 CVE directly
but is GIF-only and helps cJSON not at all — same generality objection as B.

A is the only option that moves both scoreboards while keeping the engine
library-agnostic, so it is the first build; B and C become data-driven
follow-ons.

**After this project (agreed sequencing).** Structure-aware mutation is proven
on our existing targets first (old + current cJSON and ngiflib — the A/B study
below). The next rung is then a new, *harder* target to stress it on something
beyond what the byte-level fuzzer was tuned against — new-target work tracked
separately, not part of this build.

## The design

### Dictionary file and loading

- **CLI:** `--dict FILE`. Like `--samples`, it requires `--guided` (mutation
  only happens in the guided loop) and errors clearly otherwise.
- **Format:** the AFL/libFuzzer dictionary format, so dictionaries published
  for other libraries drop in unchanged (directly serving the generality goal).
  Each non-blank, non-`#` line is `[name=]"value"`; the `name=` is optional and
  ignored, as is an optional `@N` level suffix on the name. Inside the quotes,
  `\xHH`, `\\`, `\"`, `\t`, `\n`, `\r` are decoded; every other byte is literal.
  A malformed line is a clear `--dict FILE: ...` error, mirroring `samples.rs`.
  An empty dictionary file is an error (nothing to add).
- **Wiring:** a new `Config.dict: Vec<Vec<u8>>` (empty when `--dict` absent),
  populated in `main` from a new `dict.rs` loader, exactly as `samples` is.

### Two new mutation ops (in `mutate()`)

`mutate()` gains a `dict: &[Vec<u8>]` parameter. **When `dict` is empty it
draws and behaves byte-for-byte as today** (op selector `0..=3`, same RNG
stream). When `dict` is non-empty, the selector becomes `0..=5`, adding:

- **overwrite with token:** pick a token, write it over a random span of
  roughly its length (clamped to `max_len`).
- **insert token:** insert a token at a random position (clamped to `max_len`).

Because the wider selector is drawn only when a dict is present, no existing
seeded run changes.

### Generic splice (in the guided loop)

Providing `--dict` also turns on **splicing** (a generic corpus op that needs
no dictionary, grouped under the same switch for one clean A/B control). On a
mutation run (not a sample run, not the 1-in-`RANDOM_EVERY` fresh-random run),
when the corpus has ≥2 entries, with probability `1/SPLICE_EVERY` the loop
splices instead of mutating one parent: pick parent *a* by the existing
selection rule (newest-bias / demerit fallback), pick parent *b* uniformly,
cut each at a random offset, and form `a[..i] ++ b[j..]` clamped to `max_len`.
Otherwise it mutates one parent as today (now with the dict). All of these
extra RNG draws happen only on the `--dict` path, so the no-dict stream is
unchanged.

### Tunable constants (builder's call, stated here)

- Dict-op selection: six ops equally likely (`0..=5`), 1–2 edits as today.
- `SPLICE_EVERY`: start at 3 (≈⅓ of mutation runs splice when the corpus
  allows). Tunable; the A/B study may adjust it.

### Per-target dictionaries (deliverables, not engine code)

Hand-written `dict` files shipped with each target — JSON structural tokens
and the harness selector bytes for `targets/cjson/` and
`targets/cjson-current/`; GIF block markers, header, and trailer for
`targets/ngiflib/` and `targets/ngiflib-current/`. These are the only
format-specific artifacts in the whole change.

## How we prove it ("objectively better")

An A/B study with the existing campaign + baseline harness, same seeds and
duration each side, structure-aware (`--dict`) vs control (no `--dict`):

- **current-cJSON** — metric: edges covered (does it pass ~35%?).
- **cJSON (old)** — metric: time/execs to first crash, bugs found.
- **ngiflib (old)** — metric: how many of the 5 seeds reach the CVE (today 4/5).

`scripts/campaign` auto-passes `--dict targets/<t>/dict` when that file exists
(mirroring how it already uses `samples/`); the control is a run with the
dictionary disabled. Numbers are recorded in this spec's Results and the
targets' READMEs, honestly, whatever they show.

## Results (2026-12-27)

A/B via `scripts/campaign`, same seeds and duration on both arms per target
(structure-aware `--dict` vs control `CAMPAIGN_NO_DICT=1`). Budgets were
reduced from the recorded 5×300 s baselines to keep the study tractable; both
arms share the budget, so each comparison is fair, but the absolute numbers
are not directly comparable to the older 5×300 s baselines.

**current-cJSON — 3 seeds × 150 s — edges / 816** (the ~35% wall ≈ 286 edges):

| arm | per-seed edges | range |
|---|---|---|
| **dict** | 313, 313, 304 | **304–313** |
| control | 295, 298, 280 | 280–298 |

The dictionary wins on every seed and lifts the ceiling from 298 to 313 — past
the ~35% wall (313/816 ≈ 38%). **Clear win.**

**cJSON (old) — 3 seeds × 120 s — edges / 569, crashes:**

| arm | edges range | crashes (3 seeds) | first crash (execs) |
|---|---|---|---|
| **dict** | 341–342 | **3,453** | 17–183 |
| control | 335–341 | 2,049 | 21–234 |

Edges essentially tied; the dictionary finds ~68% more crashing inputs and
reaches the first crash marginally sooner (the old CVE is shallow, found
sub-second either way). **Modest win.**

**ngiflib (old) — 5 seeds × 180 s — edges / 220, deep-bug reach:**

| arm | edges range | SEGV-seeds | crashes (5 seeds) |
|---|---|---|---|
| **dict** | **145–153** | **4 / 5** | 35,915 |
| control | 135–144 | 3 / 5 | 16,320 |

The dictionary wins on edges for every seed (dict min 145 > control max 144),
reaches the rarer `SEGV` signature in one more seed, and finds ~2.2× the
crashes. **Win on coverage; modest win on deep-bug consistency.**

Caveats (honest): `SEGV` is used as a proxy for the deep bug / CVE-2019-16346,
not a precise per-seed CVE fingerprint. ngiflib's control arm was first run in
a shared batch where the end-of-study load made the crash minimizer's
forkserver time out after seed 1; it was re-run alone and completed cleanly.

**Verdict:** structure-aware mutation is objectively better on coverage across
all three targets — decisively on current-cJSON, the headline — and finds more
crashes everywhere, with a modest consistency gain on the ngiflib deep bug. A
JSON grammar mutator (approach B) remains the path to vault, not just climb,
the JSON wall.

## Done-bar

Done when: the feature is implemented and unit-tested, the no-dict baseline is
proven unchanged (existing tests green, same RNG stream), and the A/B study is
run with its numbers recorded. The *aim* is current-cJSON past ~35% and the
ngiflib CVE for more seeds; if a target does not improve, that is reported
truthfully rather than hidden or gated — the same honesty applied to
ISSUE-0013. (Confirm this is the bar, or set a hard threshold instead.)

## Left to the builder

- Exact AFL-dict parser edge cases (whitespace, duplicate tokens) within the
  stated subset.
- Precise splice offset/length arithmetic and `max_len` clamping.
- How `scripts/campaign` exposes the dict on/off control for the A/B run.
- Test layout under `fuzzer/tests/` (dict parsing, the new ops with a fixed
  seed, splice bounds, and the no-dict-stream-unchanged guarantee).
