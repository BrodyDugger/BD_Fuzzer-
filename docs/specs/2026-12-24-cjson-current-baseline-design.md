<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Current-cJSON robustness baseline

The next rung of the real-targets ladder (TODO "current versions of both"):
fuzz the **current** cJSON, where — like current ngiflib and unlike every
earlier real target — there is **no planted, known bug to rediscover**. This
is the direct sibling of the current-ngiflib baseline
([design](2026-12-24-ngiflib-current-baseline-design.md)), already shipped.

## Intent and why

The old cJSON target (`3a7bd69`, 2016-05-29) carried CVE-2016-10749 and three
`cJSON_Minify` overflows, and "the fuzzer works" meant "it rediscovers those
in N seconds across seeds 1–5." Current cJSON has no such yardstick. Success is
unchanged in spirit — the fuzzer earns its keep by crashing the target and
finding weaknesses across edge cases — but with nothing planted, the
deliverable is a **robustness / coverage baseline** on current real code: run a
genuine campaign and record what came back. A crash is the win; a clean run is
still a real result ("this code holds up against this much fuzzing"), just a
less interesting one.

The current-ngiflib design already scoped cJSON as the lower-value, later
project: cJSON "has been fuzzed hard by OSS-Fuzz for years and will almost
certainly just produce a clean baseline — useful to state, but lower value."
That expectation stands: a clean baseline is the overwhelmingly likely outcome,
and recording it (with the exact budget, so it is reproducible) is the point.

## Goals

- A new, self-contained `targets/cjson-current/` target that builds the
  **current** cJSON under ASan + coverage + the shared runtime, running under
  `ForkserverTarget`/`ProcessTarget` exactly like the other targets.
- A **Results** writeup in its README recording a by-hand campaign: edges
  covered of the total, corpus size, runs/sec, and every crash found (kind +
  function), across a fixed seed set and budget. Whatever the outcome (crashes
  or clean), the numbers are the deliverable.
- Fast sanity tests in `scripts/test` that keep the target honest (it builds,
  the samples decode cleanly in both parse and minify modes, the forkserver
  runs, a short guided run clears a coverage floor) — with **no** known-bug
  assertions, because there are none.
- The old `targets/cjson/` target is untouched and still passes: it remains our
  proof the fuzzer rediscovers known bugs.

## Non-goals / anti-goals

- **Not** upgrading the old target in place — that would delete our known-bug
  rediscovery proof. The current target is a new sibling.
- **Not** a side-by-side differential harness (old vs current in one run): more
  machinery than a baseline needs. A before/after read is just the two READMEs'
  numbers side by side.
- **Not** committing to upstream bug reporting as part of this work. If the
  campaign finds something that looks novel, record it and flag it for Brody to
  decide — disclosure is his call, out of scope here.
- **Not** a long campaign inside `scripts/test`. The campaign is slow and runs
  by hand; CI only gets the fast sanity tests.
- A failure even if it "runs": if building the current source needs invasive
  edits to cJSON itself (not just the harness), or the harness can no longer
  drive the parser meaningfully, the target is not faithful and we stop and
  reconsider rather than patch the library.

## Constraints

- cJSON is MIT-licensed, so its source *could* be committed — but for
  consistency with every other target (and to keep the repo lean) the Makefile
  **downloads it at a pinned commit, checks the SHA-256 of each file it uses,
  and drops it in a git-ignored `vendor/`**. This is Brody's explicit choice
  over vendoring. `make distclean` removes it. A network hiccup retries (the
  ngiflib targets already do this).
- Deterministic given `--seed`, like all guided runs.
- Target-agnostic fuzzer: nothing in `fuzzer/src` learns anything about cJSON;
  all target-specific code is under `targets/cjson-current/`.
- SPDX headers on every new file (`//` for C, `#` for Makefile/shell).
- `scripts/test` stays green and truthful.

## Approaches considered

1. **New sibling target replicating the proven pattern** — *chosen*. Copy the
   `targets/cjson/` structure to `targets/cjson-current/`, repin to current
   master, reuse the harness and samples, and write up a baseline campaign.
   Smallest, lowest-risk, maximally comparable to the old run and to the
   current-ngiflib baseline.
2. **Upgrade the old target in place.** *Rejected:* destroys the known-bug
   rediscovery proof the old target provides.
3. **Differential old-vs-current harness in one process.** *Rejected:* a
   baseline only needs each version's own numbers; the comparison is reading two
   READMEs.
4. **Vendor the source directly (MIT allows it).** *Rejected by Brody:*
   download-and-checksum keeps the pattern identical across all targets.

## The design (as decided)

**Version.** Current master pinned to a specific commit (full SHA + the two
file SHA-256s pinned in the plan/Makefile during implementation; prefer the
latest master/release at implementation). The point is "current," not a
specific hash.

**Layout.** `targets/cjson-current/` mirrors `targets/cjson/`: `Makefile` (new
COMMIT + hashes, output `cjson-current-cov`), `harness.c`, `samples/`,
`test.sh`, `README.md`, and a git-ignored `vendor/`. Only `cJSON.c` is built
with `$(COV)`, so edge counts describe cJSON alone.

**Harness — reuse as-is.** The old `harness.c` (mode byte → parse + print +
duplicate + look-up, or minify) uses only long-stable public cJSON API, so it
is expected to compile **verbatim**. The one real drift risk is an API change
(a renamed/removed function or a changed signature); if it will not compile, the
harness gets the **minimal** edit to compile against current `cJSON.h`,
documented in the README. Any such edit is to the harness, never to cJSON.

**Samples — reuse as-is.** The eight sample inputs carry over unchanged as
seeds. The old README's caveat about samples being an edit or two from a known
bug is **dropped**: those bugs are fixed here, so there is nothing to stay away
from. Samples are just seeds now.

**The baseline campaign (by hand, written into the README Results).** Run
`dumbfuzz --guided --samples samples/ --seed S` against `cjson-current-cov` for
seeds 1–5, each for a fixed budget comparable to the old cJSON runs (propose
~300 s/seed, matching current-ngiflib so the numbers line up; Brody can dial it).
Record per seed: edges covered / total, corpus size, runs/sec, and each distinct
crash as (kind, function, shortest input). Summarize across seeds. State plainly
whether anything crashed.
- If a crash is found: triage it (the fuzzer groups by kind+function), save the
  minimized input, and note whether it resembles a known/old bug or looks new
  (flag new-looking ones for Brody).
- If nothing crashes: that is the baseline result — report coverage reached and
  note the code held up, with the exact budget so it is reproducible.

**Fast tests (`scripts/test`), in `fuzzer/tests/cjson_current.rs`.** Mirror the
shape of `fuzzer/tests/ngiflib_current.rs`, asserting only what is stable:
- the target builds (via `make`, like the others);
- the sample inputs decode cleanly (`Outcome::Ok`) under `ForkserverTarget`, in
  both parse (even first byte) and minify (odd first byte) modes;
- a short guided run with `--samples` completes without error and covers at
  least a measured floor of edges (a floor, not a pinned count, to avoid
  rng-trajectory fragility — cf. the ISSUE-0013 seed-pinning lesson).
No test asserts a crash: the current code is expected clean.

## Left to the builder

- The exact current commit to pin and its SHA-256 values (compute at build
  time; prefer the latest master at implementation).
- The minimal harness edit, *if any*, needed to compile against current
  `cJSON.h` (reuse verbatim if the API is unchanged, which is expected).
- Confirm the eight samples still decode clean against the current parser.
- The precise coverage floor the fast guided test asserts, read off a real run
  so it is a safe lower bound.
- Campaign budget is ~300 s/seed by default; Brody can dial it up or down when
  he runs it.
