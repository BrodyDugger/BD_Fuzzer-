<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Current-ngiflib robustness baseline

The next rung of the real-targets ladder (TODO "current versions of both"):
fuzz the **current** ngiflib, where — unlike every real target so far — there
is **no planted, known bug to rediscover**.

## Intent and why

Every real target to date (cJSON `3a7bd69`, ngiflib `3bb9980`) was an *old*
version with a known CVE, and "the fuzzer works" meant "it rediscovers that
bug in N seconds across seeds 1–5." The current versions have no such
yardstick. Success is unchanged in spirit — the fuzzer earns its keep by
crashing the target and finding weaknesses across edge cases — but with
nothing planted, the deliverable is a **robustness / coverage baseline** on
current real code: run a genuine campaign and record what came back. A crash
is the win; a clean run is still a real result ("this code holds up against
this much fuzzing"), just a less interesting one.

ngiflib goes first because it is the better bet. It is tiny, niche, and not
continuously fuzzed, so a reachable edge case is plausible — and its current
master (`cfbedec`, 2025-03-16) still took bug-fix commits in 2025, so the
decoder is not long-settled. We also already own its harness, sample tooling,
and download/checksum machinery, so building the target is cheap. cJSON is a
separate, later project (it has been fuzzed hard by OSS-Fuzz for years and
will almost certainly just produce a clean baseline — useful to state, but
lower value, so it waits).

## Goals

- A new, self-contained `targets/ngiflib-current/` target that builds the
  **current** ngiflib under ASan + coverage + the shared runtime, running
  under `ForkserverTarget`/`ProcessTarget` exactly like the other targets.
- A **Results** writeup in its README recording a by-hand campaign: edges
  covered of the total, corpus size, runs/sec, and every crash found (kind +
  function), across a fixed seed set and budget. Whatever the outcome
  (crashes or clean), the numbers are the deliverable.
- Fast sanity tests in `scripts/test` that keep the target honest (it builds,
  a valid GIF decodes cleanly in both colour modes, the forkserver runs) —
  with **no** known-bug assertions, because there are none.
- The old `targets/ngiflib/` target is untouched and still passes: it remains
  our proof the fuzzer rediscovers known bugs.

## Non-goals / anti-goals

- **Not** upgrading the old target in place — that would delete our known-bug
  rediscovery proof. The current target is a new sibling.
- **Not** a side-by-side differential harness (old vs current in one run):
  more machinery than a baseline needs. A before/after read is just the two
  READMEs' numbers side by side.
- **Not** committing to upstream bug reporting as part of this work. If the
  campaign finds something that looks novel, record it and flag it for Brody
  to decide — disclosure is his call, out of scope here.
- **Not** a long campaign inside `scripts/test`. The campaign is slow and runs
  by hand (like the ngiflib milestone-1 writeup); CI only gets the fast
  sanity tests.
- A failure even if it "runs": if building the current source needs invasive
  edits to ngiflib itself (not just the harness), or the harness can no longer
  drive the decoder meaningfully, the target is not faithful and we stop and
  reconsider rather than patch the library.

## Constraints

- **ngiflib has no license** ("all rights reserved"), so its source is never
  committed. The Makefile downloads it at a pinned commit, checks the SHA-256
  of each file it uses, and drops it in a git-ignored `vendor/` — identical to
  the old target, just a new commit and new hashes. `make distclean` removes
  it. A network hiccup retries (the old target already does this).
- Deterministic given `--seed`, like all guided runs.
- Target-agnostic fuzzer: nothing in `fuzzer/src` learns anything about
  ngiflib; all target-specific code is under `targets/ngiflib-current/`.
- SPDX headers on every new file (`//` for C, `#` for Makefile).
- `scripts/test` stays green and truthful.

## Approaches considered

1. **New sibling target replicating the proven pattern** — *chosen*. Copy the
   `targets/ngiflib/` structure to `targets/ngiflib-current/`, repin to current
   master, reuse the harness and samples, and write up a baseline campaign.
   Smallest, lowest-risk, maximally comparable to the old run.
2. **Upgrade the old target in place.** *Rejected:* destroys the known-bug
   rediscovery proof the old target provides.
3. **Differential old-vs-current harness in one process.** *Rejected:* a
   baseline only needs each version's own numbers; the comparison is reading
   two READMEs.

## The design (as decided)

**Version.** Current master pinned to `cfbedec` (full SHA and the two file
SHA-256s pinned in the plan/Makefile during implementation). If a newer commit
lands before we build, we pin that one instead; the point is "current," not a
specific hash.

**Layout.** `targets/ngiflib-current/` mirrors `targets/ngiflib/`:
`Makefile` (new COMMIT + hashes), `harness.c`, `make_samples.py`, `samples/`,
`test.sh`, `README.md`, and a git-ignored `vendor/`. Only `ngiflib.c` is built
with `$(COV)`, so edge counts describe ngiflib alone.

**Harness — reuse as-is.** The old `harness.c` (mode byte + GIF from memory,
`LoadGif`/`GifDestroy`, the `CAP_PIXELS` screen-size cap) is copied verbatim.
The cap stays: in true colour ngiflib still allocates `4 × width × height`, and
the project-wide memory limit (ISSUE-0012, now shipped) is a second safety net.
The one real drift risk is the ngiflib API — if current `ngiflib.h` renamed the
`struct ngiflib_gif` fields or changed `LoadGif`'s signature, the harness gets
the **minimal** edit to compile against it, documented in the README. Any such
edit is to the harness, never to ngiflib.

**Samples — reuse as-is.** The eight sample GIFs (via `make_samples.py`) are
good coverage seeds and carry over unchanged. The old "at least two edits from
CVE-2019-16346" rule and its structural test are **dropped**: that CVE is fixed
here, so there is nothing to stay away from. Samples are just seeds now.

**The baseline campaign (by hand, written into the README Results).** Run
`dumbfuzz --guided --samples samples/ --seed S` against `ngiflib-current-cov`
for seeds 1–5, each for a fixed budget of **~300 s** (matching the old ngiflib
run, so the numbers are comparable). Record per seed: edges covered / total,
corpus size, runs/sec, and each distinct crash as (kind, function, shortest
input). Summarize across seeds. State plainly whether anything crashed.
- If a crash is found: triage it (the fuzzer already groups by kind+function),
  save the minimized input, and note whether it resembles a known/old bug or
  looks new (flag new-looking ones for Brody).
- If nothing crashes: that is the baseline result — report coverage reached and
  note the code held up, with the exact budget so it is reproducible.

**Fast tests (`scripts/test`), in `fuzzer/tests/ngiflib_current.rs`.** Mirror
the shape of the other targets' fast tests, asserting only what is stable:
- the target builds (via `make`, like the others);
- a known-good sample GIF decodes cleanly (`Outcome::Ok`) in both indexed and
  true-colour mode under `ForkserverTarget`;
- a short guided run with `--samples` completes without error and covers at
  least the edges the seed samples themselves reach (a floor, not a pinned
  count, to avoid rng-trajectory fragility — cf. the ISSUE-0013 seed-pinning
  lesson).
No test asserts a crash: the current code may be clean.

## Left to the builder

- The exact current commit to pin and its three SHA-256 values (compute at
  build time; prefer the latest master at implementation).
- The minimal harness edit, *if any*, needed to compile against current
  `ngiflib.h` (reuse verbatim if the API is unchanged).
- Whether `make_samples.py` runs unchanged against the current decoder (it
  should — it only writes bytes — but confirm the samples still decode clean).
- The precise coverage floor the fast guided test asserts, read off a real run
  so it is a safe lower bound.
- Campaign budget is ~300 s/seed by default; Brody can dial it up or down when
  he runs it.
