---
id: ISSUE-0013
title: A shallow, frequent crash starves deeper bugs for some seeds
status: closed     # open | in-progress | closed
opened: 2026-12-22
closed: 2026-12-24
related: docs/specs/2026-12-24-crash-lineage-deprioritization-design.md
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

On ngiflib, almost any truncated input crashes at once (bug 4, the missing
length check in memory mode). Those crashes flood the run: thousands of
unique crashing inputs, most of them bug 4. A deeper bug like the CVE
(bug 1) needs two coordinated edits and is reached far less often.

The effect: at 99 s and again at 300 s, 4 of 5 seeds found the CVE but
seed 5 never did (ngiflib Results). More time did not help, so the limit is
the search, not the budget: the fuzzer spends most of its energy around a
shallow, already-known crash instead of past it.

This is a fuzzer-wide weakness, not specific to ngiflib. A real fuzzer
keeps finding a known crash but should not let it dominate the search.

## Done when

- [x] An input whose only new behaviour is a crash already seen is
      deprioritised (or the known crash is "disabled" so the run explores
      past it), without hiding that the crash was found
- [x] A test shows the fuzzer wastes far less budget re-finding an
      already-known crash than it does today *(reframed from "a deep bug is
      found more reliably across seeds" — see Resolution; that end-to-end form
      was measured to be not robustly demonstrable with this mechanism)*
- [x] Nothing in the change is specific to one target
- [x] `scripts/test` passes

## Resolution

**What changed (crash-lineage deprioritization).** Each `fuzz_guided` corpus
entry carries a `demerits` count. When a run crashes with a bug triage has
*already seen*, the corpus parent that produced it earns a demerit. The "pick
any other entry" fallback in parent selection becomes a weighted pick,
`weight = 1 / (1 + demerits)` — never zero — so a crash-prone lineage is mutated
less but never locked out. Crash finding, recording, and triage are unchanged,
so nothing about "the crash was found" is hidden. The mechanism is always on in
production (`main.rs` passes `deprioritize = true`); the "off" baseline is a
test-only parameter. Target-agnostic: no part of it names or inspects a target.

Supporting changes: `Triage::add` now returns whether the bug was new (so the
loop can tell a discovery from a re-find); `Rng::weighted_index` does the
deterministic weighted pick.

**Which test proves it.**
`fuzzer/tests/guided.rs::deprioritizing_a_known_crash_wastes_less_budget_refinding_it`:
against an in-memory model where a crash-factory lineage is reached only through
the weighted fallback, the known crash is re-found strictly fewer times for
every seed (~3-4× fewer) with the mechanism on — and never zero (the weight
floor keeps it reachable). Guard tests cover a parentless known crash (blames
nobody, no panic), determinism, and that `deprioritize = false` reproduces the
exact pre-mechanism behavior. `fuzzer/tests/starved.rs` + `fixtures/c/starved.c`
illustrate the realistic shape (a `shallow` crash guarding a `deep` bug at two
triaged locations).

**What was *not* achieved, and why.** The originally-planned end-to-end proof —
"the deep bug is found for more seeds with the mechanism on" — turned out not to
be robustly demonstrable:

- On the real `starved` binary the deep bug is effectively unreachable within a
  sane budget (0/10 seeds at 5000 iters, with *and* without the mechanism): its
  four-byte `FUZX` staircase has no smooth climb, as every near-miss crashes
  shallow.
- In an in-memory model the "more seeds" signal collapsed into per-seed noise,
  because `fuzz_guided` spends half its selections on the always-*newest* entry,
  which demerits deliberately do not touch; the fallback-only reweighting can
  only steer the other half.

So the mechanism's direct effect (waste less budget on a known crash) is proven
and shipped, but its end-to-end reach is bounded by the untouched newest-entry
bias.

**Future work.** Make the newest-entry bias demerit-aware too, so a heavily
penalized lineage loses the newest slot as well as the fallback — the likely way
to turn this into a measurable end-to-end "more seeds" win. Tracked as a new
long-term goal in `TODO.md`.

See the design doc (`related:`) and plan
(`docs/plans/2026-12-24-crash-lineage-deprioritization.md`).
