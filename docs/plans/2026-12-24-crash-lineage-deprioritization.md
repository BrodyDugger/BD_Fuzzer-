# Crash-lineage deprioritization Implementation Plan


**Goal:** Stop a shallow, frequent crash from starving deeper bugs by mutating corpus lineages that keep reproducing an already-known crash less often.

**Architecture:** Each corpus entry in `fuzz_guided` gets a `demerits` count. When a run crashes with a bug triage has already seen, the corpus parent that produced it earns a demerit. The "pick any other entry" fallback in parent selection becomes a weighted pick (`weight = 1/(1+demerits)`, never zero), so penalized lineages are mutated less but never excluded. Crash finding, recording, and triage are unchanged, so nothing is hidden.

**Tech Stack:** Rust (the `dumbfuzz` crate), the existing forkserver/coverage runtime, C fixtures built by `fuzzer/tests/fixtures/c/Makefile`.

**Spec:** `docs/specs/2026-12-24-crash-lineage-deprioritization-design.md`

## Global Constraints

- SPDX header on every new file: `// SPDX-FileCopyrightText: 2026 Brody Dugger` / `// SPDX-License-Identifier: MIT` (C uses `//`, Makefile/`#` uses `#`).
- Tests live in `fuzzer/tests/<name>.rs`, never inline in `src/`.
- `scripts/test` is the one test command; it must stay green.
- Deterministic given `--seed`: every random choice draws from the existing `Rng`.
- Target-agnostic: no part of the mechanism names or inspects a specific target.
- No user-facing CLI flag; the mechanism is always on in production. The "off" baseline is an internal, test-only parameter to `fuzz_guided`.
- Mechanism changes are confined to `guided.rs`, `rng.rs`, `triage.rs`; crash reporting/recording is untouched.

## Review Focus

- **Signal-only crash (no source location):** crashes keyed `(bug_type, None)` must still group as one bug, so the second such crash counts as "known" and blames its parent. → Task 1 test `add_reports_known_for_a_repeat_without_a_location`.
- **A random or sample input crashes a known bug:** it has no parent, so no demerit is recorded and nothing panics or underflows. → Task 4 test `a_parentless_known_crash_blames_nobody`.
- **Corpus of one / all-equal weights:** the weighted pick returns a valid index with a single entry and with equal weights, never panicking or dividing by zero. → Task 2 test `weighted_index_handles_one_and_equal_weights`.
- **The weight floor:** a heavily penalized entry is still chosen sometimes (the deep bug behind a crash-prone lineage stays reachable). → Task 2 test `weighted_index_never_starves_a_small_weight`.
- **Determinism with the mechanism on:** the same seed yields the identical result run to run. → Task 4 test `starved_run_is_deterministic`.

---

### Task 1: `Triage::add` reports whether the bug was new

**Files:**
- Modify: `fuzzer/src/triage.rs` (the `add` method, ~lines 35-56)
- Test: `fuzzer/tests/triage.rs`

**Interfaces:**
- Produces: `Triage::add(&mut self, run: u64, input: &[u8], report: &str) -> bool` — returns `true` the first time a bug `(bug_type, crash location)` is seen, `false` for every later crash of that same bug.

- [ ] **Step 1: Write the failing tests** in `fuzzer/tests/triage.rs`

```rust
#[test]
fn add_reports_a_new_bug_then_a_repeat() {
    let mut triage = Triage::default();
    let report = /* a report fixture that yields a bug_type + a .c location */;
    assert!(triage.add(1, b"a", report));   // first time: new
    assert!(!triage.add(2, b"b", report));  // same bug: known
}

#[test]
fn add_reports_known_for_a_repeat_without_a_location() {
    // A signal-only report (no ASan stack) has location None; two of them are
    // still the same bug.
    let mut triage = Triage::default();
    let report = /* signal-only report, e.g. "killed by signal 11\n" */;
    assert!(triage.add(1, b"a", report));
    assert!(!triage.add(2, b"b", report));
}
```

Reuse an existing report fixture/style already present in `fuzzer/tests/triage.rs` or `tests/reports/` for the located case.

- [ ] **Step 2: Run to verify they fail**

Run: `cargo test --manifest-path fuzzer/Cargo.toml --test triage -v`
Expected: FAIL — `add` returns `()`, not `bool`.

- [ ] **Step 3: Change `add` to return `bool`** in `fuzzer/src/triage.rs`

Return `true` in the `None` arm (a new bug was pushed), `false` in the `Some(bug)` arm (an existing bug was incremented).

- [ ] **Step 4: Run to verify they pass**

Run: `cargo test --manifest-path fuzzer/Cargo.toml --test triage -v`
Expected: PASS. (The one caller, `guided.rs:167`, ignores the return for now — still compiles.)

- [ ] **Step 5: Commit**

```bash
git add fuzzer/src/triage.rs fuzzer/tests/triage.rs
git commit -m "Crash-lineage: Triage::add reports whether the bug was new (ISSUE-0013)"
```

---

### Task 2: `Rng::weighted_index`

**Files:**
- Modify: `fuzzer/src/rng.rs`
- Test: `fuzzer/tests/rng.rs`

**Interfaces:**
- Consumes: `Rng::next_u64`.
- Produces: `Rng::weighted_index(&mut self, weights: &[f64]) -> usize` — returns an index in `0..weights.len()` with probability proportional to its weight. `weights` is non-empty; weights are finite and `>= 0` with a positive sum.

- [ ] **Step 1: Write the failing tests** in `fuzzer/tests/rng.rs`

```rust
#[test]
fn weighted_index_handles_one_and_equal_weights() {
    let mut rng = Rng::new(1);
    assert_eq!(rng.weighted_index(&[1.0]), 0); // single entry
    // equal weights: both indices appear over many draws, none panics
    let mut seen = [0u32; 2];
    for _ in 0..1000 { seen[rng.weighted_index(&[1.0, 1.0])] += 1; }
    assert!(seen[0] > 300 && seen[1] > 300, "{seen:?}");
}

#[test]
fn weighted_index_is_proportional() {
    let mut rng = Rng::new(1);
    let mut seen = [0u32; 2];
    for _ in 0..4000 { seen[rng.weighted_index(&[3.0, 1.0])] += 1; }
    // ~75% index 0; generous bounds, deterministic for this seed
    assert!((2700..=3300).contains(&seen[0]), "{seen:?}");
}

#[test]
fn weighted_index_never_starves_a_small_weight() {
    // The demerit floor: 1/(1+d) is never 0, so a penalized entry is still
    // reachable. A tiny weight must still be picked at least once.
    let mut rng = Rng::new(1);
    let mut picked_small = false;
    for _ in 0..5000 { if rng.weighted_index(&[0.01, 1.0]) == 0 { picked_small = true; break; } }
    assert!(picked_small);
}
```

- [ ] **Step 2: Run to verify they fail**

Run: `cargo test --manifest-path fuzzer/Cargo.toml --test rng -v`
Expected: FAIL — `weighted_index` does not exist.

- [ ] **Step 3: Implement `weighted_index`** in `fuzzer/src/rng.rs`

Sum the weights, draw a fraction of the sum from `next_u64` (e.g. `(next_u64 >> 11) as f64 / (1u64 << 53) as f64`), and walk the cumulative weights to the chosen index. Return the last index if floating-point drift overshoots.

- [ ] **Step 4: Run to verify they pass**

Run: `cargo test --manifest-path fuzzer/Cargo.toml --test rng -v`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add fuzzer/src/rng.rs fuzzer/tests/rng.rs
git commit -m "Crash-lineage: Rng::weighted_index for demerit-weighted selection (ISSUE-0013)"
```

---

### Task 3: the `starved` fixture

**Files:**
- Create: `fuzzer/tests/fixtures/c/starved.c`
- Modify: `fuzzer/tests/fixtures/c/Makefile` (add `starved` to `FIXTURES`)
- Test: `fuzzer/tests/starved.rs` (new; uses `mod common; use common::c_fixture;`)

**Interfaces:**
- Produces: a C fixture `starved` with its own `main`, built with coverage + the runtime (the `FIXTURES` rule), that runs under `ForkserverTarget` and `ProcessTarget`.

**Behavior the fixture must have:**
- A *shallow* crash most inputs hit: e.g. any input shorter than a few bytes, or failing an easy early check, aborts/overflows at one location (the "bug 4" analogue).
- A *deep* crash behind a few progressive byte checks (e.g. `in[0]=='F'`, then `in[1]=='U'`, then `in[2]=='Z'`, each its own `if` so coverage guidance earns a distinct edge per step), reached only when all pass and then a final condition triggers a crash at a *different* location (the "CVE" analogue). The staircase is what gives the fuzzer several corpus footholds; the final crash is the deep bug.

- [ ] **Step 1: Write the failing fixture sanity test** in `fuzzer/tests/starved.rs`

```rust
// shallow path: a short/trivial input crashes at the shallow location
#[test]
fn a_shallow_input_crashes_shallow() {
    let mut t = ForkserverTarget::start(vec![c_fixture("starved").display().to_string()], T, None).unwrap();
    match t.run(b"").unwrap() {
        Outcome::Crash { report } => assert!(report.contains("<shallow-marker>"), "{report}"),
        other => panic!("expected Crash, got {other:?}"),
    }
}

// deep path: the staircase input reaches the deep crash, a different location
#[test]
fn the_trigger_input_crashes_deep() {
    let mut t = ForkserverTarget::start(vec![c_fixture("starved").display().to_string()], T, None).unwrap();
    match t.run(b"<trigger-bytes>").unwrap() {
        Outcome::Crash { report } => assert!(report.contains("<deep-marker>"), "{report}"),
        other => panic!("expected Crash, got {other:?}"),
    }
}
```

`<shallow-marker>`/`<deep-marker>` are the two distinct crash locations/functions (e.g. the function names `shallow`/`deep`); `<trigger-bytes>` is the staircase that satisfies every progressive check.

- [ ] **Step 2: Run to verify they fail**

Run: `cargo test --manifest-path fuzzer/Cargo.toml --test starved -v`
Expected: FAIL — `starved` does not build / fixture missing.

- [ ] **Step 3: Write `starved.c` and add `starved` to `FIXTURES`** in the Makefile

Give the two crashes distinct functions so their crash locations differ (triage keys on location). Keep allocations tiny — this is a logic fixture, not a memory test.

- [ ] **Step 4: Run to verify they pass**

Run: `cargo test --manifest-path fuzzer/Cargo.toml --test starved -v`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add fuzzer/tests/fixtures/c/starved.c fuzzer/tests/fixtures/c/Makefile fuzzer/tests/starved.rs
git commit -m "Crash-lineage: starved fixture, a shallow crash guarding a deep bug (ISSUE-0013)"
```

---

### Task 4: demerits, blame, and weighted selection in `fuzz_guided`

**Files:**
- Modify: `fuzzer/src/guided.rs` (`fuzz_guided`: signature, selection ~lines 114-128, corpus push ~line 148, crash handling ~lines 162-174)
- Modify: `fuzzer/src/main.rs:189,208` (pass `true`)
- Test: `fuzzer/tests/guided.rs` (parentless-blame + determinism, fake targets) and `fuzzer/tests/starved.rs` (end-to-end)

**Interfaces:**
- Consumes: `Triage::add -> bool` (Task 1); `Rng::weighted_index` (Task 2); the `starved` fixture (Task 3).
- Produces: `fuzz_guided(target: &mut dyn CoverageTarget, cfg: &Config, deprioritize: bool, on_run: &mut dyn FnMut(&GuidedStats, &RunView)) -> io::Result<GuidedStats>`. `deprioritize == false` reproduces today's behavior exactly (uniform fallback, no demerits). Production always passes `true`.

- [ ] **Step 1: Thread the `deprioritize` parameter** through `fuzz_guided` and its callers

Add `deprioritize: bool` before `on_run`. Update `main.rs:189` and `main.rs:208` to pass `true`, and the `guided()` helper (`tests/guided.rs:21`) plus the three direct `fuzz_guided(...)` calls in `tests/guided.rs` to pass `true`. No behavior yet — the parameter is unused.

- [ ] **Step 2: Run the suite to confirm it still builds and passes**

Run: `scripts/test`
Expected: `All tests pass` (pure signature threading).

- [ ] **Step 3: Write the failing end-to-end test** in `fuzzer/tests/starved.rs`

```rust
// Run guided on `starved` across a fixed seed set for a short budget, with the
// mechanism off (baseline) and on. The deep bug must be found for strictly more
// seeds with it on.
#[test]
fn deprioritizing_known_crashes_finds_the_deep_bug_for_more_seeds() {
    let seeds = 1..=8;            // fixed set
    let iters = /* small budget, tuned */;
    let off = deep_hits(seeds.clone(), iters, false);
    let on  = deep_hits(seeds,         iters, true);
    assert!(on > off, "deep found on={on} off={off}");
}
```

`deep_hits(seeds, iters, deprioritize)` counts, over the seed set, how many seeds' guided runs hit the deep crash location at least once, running `fuzz_guided` on a fresh `ForkserverTarget("starved")` per seed. Put the helper in `tests/starved.rs`.

- [ ] **Step 4: Run to verify it fails**

Run: `cargo test --manifest-path fuzzer/Cargo.toml --test starved deprioritizing_known_crashes -v`
Expected: FAIL — with the parameter still inert, `on == off`.

- [ ] **Step 5: Implement the mechanism** in `fuzzer/src/guided.rs`

- Keep a `demerits: Vec<u64>` index-aligned with `corpus`; push `0` whenever a corpus entry is pushed.
- Track the parent chosen this run as `let mut parent: Option<usize>`: set it to the index in both mutate branches (newest-bias and fallback), leave `None` for random and sample inputs.
- When `deprioritize` is true, the "any other entry" fallback uses `rng.weighted_index(&weights)` where `weights[i] = 1.0 / (1 + demerits[i]) as f64`; when false, keep today's `rng.range_inclusive(0, corpus.len()-1)`. The newest-bias branch and the 1-in-`RANDOM_EVERY` random branch are unchanged.
- After the existing coverage/corpus bookkeeping, capture `let was_new = ...` from `triage.add(...)` for a crash (and keep calling it exactly where it is called today). When `deprioritize` is true and the outcome is a crash and `!was_new` and `parent` is `Some(i)`, do `demerits[i] += 1`.
- `record_outcome`, crash-file writing, and `guided.crashes` stay exactly as they are.

- [ ] **Step 6: Run the end-to-end test to verify it passes**

Run: `cargo test --manifest-path fuzzer/Cargo.toml --test starved deprioritizing_known_crashes -v`
Expected: PASS (`on > off`).

- [ ] **Step 7: Add the guard tests** (they pass now and protect the Review-Focus edges)

In `fuzzer/tests/guided.rs`, using fake `CoverageTarget`s:

```rust
// A random/sample-sourced known crash has no parent: no panic, run completes,
// crashes are still counted. (Guards against blaming a nonexistent parent.)
#[test]
fn a_parentless_known_crash_blames_nobody() {
    // Fake target: every input crashes with the same bug and reaches no new
    // edge, so the corpus stays at the initial empty entry and inputs come
    // from the random/newest paths, never a mutated distinct parent.
    // Run with deprioritize=true; assert Ok and stats.crashes > 0.
}

// Guards against the mechanism introducing nondeterminism.
#[test]
fn a_guided_run_is_deterministic_with_deprioritize_on() {
    // Same seed, deprioritize=true, run twice; assert identical execs and
    // crash counts.
}
```

- [ ] **Step 8: Run the guided tests, then the whole suite**

Run: `cargo test --manifest-path fuzzer/Cargo.toml --test guided -v`
Expected: PASS (guards green).
Run: `scripts/test`
Expected: `All tests pass` (existing guided/toy/cJSON/ngiflib results intact).

- [ ] **Step 9: Commit**

```bash
git add fuzzer/src/guided.rs fuzzer/src/main.rs fuzzer/tests/guided.rs fuzzer/tests/starved.rs
git commit -m "Crash-lineage: deprioritize parents that re-find a known crash (ISSUE-0013)"
```

---

### Task 5: close out ISSUE-0013

**Files:**
- Modify: `issues/open/0013-shallow-crash-starves-deep-bugs.md` → move to `issues/closed/`
- Modify: `TODO.md`
- Modify: `docs/specs/2026-12-24-crash-lineage-deprioritization-design.md` (if any builder question was settled during work, record it)

- [ ] **Step 1: Fill in the issue** — check the four "Done when" boxes; write the Resolution (what changed: demerits + weighted fallback + `Triage::add` bool; the `starved` fixture and the on-vs-off end-to-end test that proves it); set `status: closed` and `closed: 2026-12-24`; point `related:` at the design doc.

- [ ] **Step 2: Move the issue** `git mv issues/open/0013-... issues/closed/0013-...` (or plain `mv`; Brody commits).

- [ ] **Step 3: Add a Done entry to `TODO.md`** dated 2026-12-24, linking the spec, plan, and closed issue.

- [ ] **Step 4: Verify** `scripts/test` → `All tests pass` (docs-only; confirms nothing regressed).

- [ ] **Step 5: Commit**

```bash
git add -A issues/ TODO.md docs/specs/2026-12-24-crash-lineage-deprioritization-design.md
git commit -m "Crash-lineage: close ISSUE-0013"
```
