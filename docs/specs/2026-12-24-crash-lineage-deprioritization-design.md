<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Crash-lineage deprioritization: don't let a shallow crash starve deep bugs

Closes [ISSUE-0013](../../../issues/open/0013-shallow-crash-starves-deep-bugs.md).

## Intent and why

On ngiflib, almost any truncated input trips bug 4 (a missing length check in
memory mode) at once. Those crashes flood a run — thousands of distinct
crashing inputs, nearly all bug 4 — while a deeper bug like the CVE (bug 1)
needs two coordinated edits and is reached far less often. The measured effect
(ngiflib Results): at 99 s and again at 300 s, 4 of 5 seeds found the CVE but
seed 5 never did. More time did not help, so the limit is the *search*, not the
budget: the fuzzer spends most of its energy around a shallow, already-known
crash instead of past it.

This is a fuzzer-wide weakness. A real fuzzer keeps finding a known crash but
does not let it dominate. The goal is to spend less of the mutation budget on
lineages that only re-find a crash we already have, so deeper bugs are reached
more reliably — without hiding that the shallow crash was found.

## How the search works today (grounding)

In `fuzzer/src/guided.rs::fuzz_guided`:

- The corpus is the set of **non-crashing** inputs that each reached an edge no
  earlier run reached (`guided.rs:148`, the `new_edge && !crashed` guard). A
  crashing input is never added to the corpus.
- Each run picks its input (`guided.rs:114-128`): the next sample if any; else
  1-in-`RANDOM_EVERY` (10) a fresh random input; else it mutates a corpus
  **parent** — the newest entry half the time (to climb funnels like the toy's
  `FUZZ`), any entry uniformly otherwise.
- Every crash is recorded and grouped by `Triage::add` into a distinct **bug**
  keyed by `(bug_type, crash location)` (`triage.rs:35-56`). Crash files are
  deduplicated by exact input bytes.

So this is **not** corpus pollution — crashing inputs already stay out of the
corpus. The waste is *energy*: most mutations of good corpus entries veer
straight into the shallow crash, and the budget drains there.

## Goals

- A corpus lineage whose mutations keep reproducing an **already-known** bug is
  chosen to mutate less often, shifting energy toward other lineages (including
  those that lead to the deep bug).
- The first time any bug is found it is still found, recorded, and triaged
  exactly as today — nothing about "the crash was found" is hidden.
- Target-agnostic: nothing in the mechanism knows about any specific target.
- `scripts/test` passes, and the existing guided results do not regress.

## Non-goals / anti-goals

- **Not** rare-edge / coverage-frequency scheduling (considered as Approach 1
  below; not chosen).
- **Not** making crashing inputs contribute corpus footholds, and **not**
  running past a fatal crash (impossible within one run) — considered as
  Approach 3; not chosen.
- Not suppressing, hiding, or de-duplicating crash *reporting* beyond today's
  behavior. Demerits steer future mutation only.
- Not a per-bug saturation threshold in v1 (a bug counts as "known" the moment
  it has been seen once).
- **No user-facing flag** to turn the mechanism on or off — the issue does not
  ask for one, so it is always on and the CLI surface is unchanged. The "off"
  baseline the end-to-end test needs is an internal, test-only parameter to
  `fuzz_guided` (not a CLI option).
- A failure even if it "works": if the change makes the toy or cJSON/ngiflib
  results meaningfully worse, or makes runs flaky, it has failed.

## Constraints

- Deterministic given `--seed`: selection must stay reproducible, so any
  weighted pick draws from the existing `Rng`.
- The existing guided tests must still hold — notably the toy finding its
  use-after-free and stopping in ~30-36 s, and the cJSON/ngiflib per-seed
  findings. The newest-entry climbing bias is load-bearing for the toy funnel.
- Changes live in the fuzzer crate; the C fixture builds through the existing
  `fuzzer/tests/fixtures/c/Makefile`.

## Approaches considered

1. **Rare-edge-weighted selection** (AFL-style). Weight parents by how rare the
   edges they cover are, using the `EdgeStat.hits` we already track. Smallest,
   proven, needs no crash reasoning; de-emphasizes frequently-hit regions
   (which the shallow crash is). *Rejected by choice:* it reframes "known crash"
   as "frequent region" and never uses the crash signal directly.
2. **Crash-lineage deprioritization** — *chosen*. Explicitly cut the energy of
   corpus parents whose mutations reproduce an already-known bug. Matches the
   issue's wording and uses the crash signal directly. Trade-off: attribution is
   fuzzy — a parent that leads to the shallow crash *and* occasionally the deep
   path is penalized for the former, so the weight floor must keep it reachable.
3. **Saturated-crash cutoff + footholds.** After K hits mark a bug "known" (no
   novelty credit) and let a crashing input that reached a new edge contribute a
   trimmed non-crashing prefix to the corpus. Most powerful, most complex,
   several moving parts and extra trimming runs. *Rejected* as too large an
   increment for this iteration.

## The design (as decided)

Add a per-corpus-entry **demerit** count, and bias parent selection away from
high-demerit entries.

**State.** Alongside `corpus: Vec<Vec<u8>>`, keep `demerits: Vec<u64>` of the
same length (index-aligned), each new entry pushed with `0`.

**Selection.** The sample path and the 1-in-`RANDOM_EVERY` random path are
unchanged. The newest-entry-half-the-time bias is **unchanged** (it climbs
funnels). Only the "any other entry" fallback changes: instead of a uniform
pick it is a **weighted** pick with entry weight `1 / (1 + demerits[i])`, drawn
from the existing `Rng`. The floor (weight is never 0) keeps every lineage
reachable, so a deep bug behind a crash-prone entry is not locked out.

With all demerits at 0 this is exactly today's behavior, so a run only diverges
once a lineage has actually been blamed.

**Blame.** After a run's coverage/corpus bookkeeping, if the outcome was a
crash:

- Determine whether the crash's bug `(bug_type, location)` was **already known**
  before this run. `Triage` gains a way to report this — e.g. `add` returns
  whether the bug was newly discovered (a single lookup it already does), or a
  `knows(report) -> bool` query made before `add`.
- If the bug is **new**, do nothing (it is a discovery — keep it).
- If the bug is **known** and this run's input came from a corpus **parent**
  (not a random or sample input), increment `demerits[parent]`.

Blame therefore needs the run to remember which parent (if any) it mutated.
Random and sample inputs have no parent and blame nothing.

A known-bug crash penalizes its parent even if the same run incidentally
reached a new edge: because we rejected footholds (Approach 3), a crashing
input is never a corpus entry, so that new edge gives no lineage to build on —
the parent's useful contribution is still just the known crash.

Everything else — `record_outcome`, `triage.add`, crash-file writing,
`guided.crashes` — is untouched.

## Proof (tests)

Chosen with Brody: a synthetic fixture plus fast unit tests. The proof clause
below was settled during the work (see *Verification outcome*): the robust,
deterministic form is "far fewer runs re-find the known crash," not "the deep
bug is found for more seeds."

- **`fuzzer/tests/fixtures/c/starved.c`** — a fixture with a frequent shallow
  crash (`shallow`) guarding a deep bug (`deep`) behind a progressive byte
  staircase, at two distinct source locations triage keys apart. Built via the
  existing Makefile; its own `main`, so it runs under the forkserver like the
  other fixtures. Kept as the realistic *shape* of the problem, exercised by
  sanity tests in `fuzzer/tests/starved.rs` (shallow input → `shallow`, the
  `FUZX` trigger → `deep`).
- **Direct effect (`fuzzer/tests/guided.rs`,
  `deprioritizing_a_known_crash_wastes_less_budget_refinding_it`)** — the
  `Factory` model puts a crash-factory foothold beside a benign one so the
  factory is reached only through the demerit-weighted fallback. With the
  mechanism on, the known crash is re-found **strictly fewer times** for every
  seed (~3-4× fewer), and never zero (the weight floor keeps it reachable).
  This is the deterministic lever the issue asks for, isolated from search
  noise.
- **Guards (`fuzzer/tests/guided.rs`)** — a known crash from a parentless
  (random/sample) input blames nobody and never panics; a run with demerits on
  is deterministic for a fixed seed; and `without_samples_nothing_changes` pins
  `deprioritize = false` to the exact pre-mechanism rng stream.
- **Unit (`fuzzer/tests/rng.rs`)** — `weighted_index` is proportional, handles a
  single entry and equal weights, and never starves a small weight (the floor).

### Verification outcome (settled during the work)

The "deep bug found for more seeds" end-to-end claim proved **not** robustly
demonstrable, for two measured reasons:

1. On the real `starved` binary the deep bug is effectively unreachable within a
   sane budget — its four-byte `FUZX` staircase has no smooth climb (every
   near-miss crashes shallow, so no intermediate foothold survives for coverage
   to ride): **0/10 seeds found it at 5000 iters, with and without the
   mechanism.** The fixture illustrates the scenario but can't distinguish the
   lever.
2. In an in-memory model the "more seeds" signal collapsed into per-seed noise
   (even inverting over 20 seeds), because `fuzz_guided` spends half its
   selections on the always-newest entry — which demerits deliberately do **not**
   touch — so the fallback-only reweighting can only shift the other half, and
   discovery variance swamps the rest.

Per the *Left to the builder* note, this is the condition that would justify
making the newest-entry bias demerit-aware. **Decision (Brody): keep the
mechanism fallback-only as designed** and prove the direct effect instead of the
end-to-end one. Widening the bias is recorded as possible future work (see the
issue). The mechanism is harmless and correct where it acts; its end-to-end
reach is bounded by the untouched newest bias.

## Left to the builder

- Whether `Triage::add` returns the new/known bool or a separate `knows` query
  is added — builder's call; pick the one that reads cleanly at the call site.
- The weighted-pick helper on `Rng` (cumulative weights; integer or f64, as long
  as it stays deterministic for a seed).
- `starved.c`'s exact trigger bytes and the test's seed set and budget, tuned so
  the contrast is clear and the test is fast and non-flaky. The baseline
  ("demerits off") can be a test-only switch or a captured number; builder's
  call.
- Whether to make the newest-entry bias demerit-aware too. Default: no — only
  widen it if the fixture test shows the fallback-only change is too weak.
  **Settled:** the fallback-only change *is* too weak for an end-to-end "more
  seeds" result (see *Verification outcome*), but per Brody's call the bias
  stays unchanged for this iteration; widening it is future work.
