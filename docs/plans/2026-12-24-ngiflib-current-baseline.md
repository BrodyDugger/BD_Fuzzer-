# Current-ngiflib robustness baseline Implementation Plan


**Goal:** Stand up a `targets/ngiflib-current/` target that fuzzes the current ngiflib under ASan + coverage, and record a robustness/coverage baseline (crashes, or a clean run) in its README.

**Architecture:** A new sibling target that mirrors `targets/ngiflib/` exactly — download+checksum the current source into a git-ignored `vendor/`, reuse the existing `harness.c` and sample GIFs, build `ngiflib-current-cov` with the shared runtime — then run a by-hand campaign and write up the numbers. The old `targets/ngiflib/` target is left untouched. No change to `fuzzer/src`.

**Tech Stack:** C (clang, ASan, SanitizerCoverage), the existing `targets/runtime/` driver + cov runtime, GNU make, a small Python sample generator, and Rust integration tests in `fuzzer/tests/`.

**Spec:** `docs/specs/2026-12-24-ngiflib-current-baseline-design.md`

## Global Constraints

- ngiflib has **no license**; its source is **never committed**. The Makefile downloads it at a pinned commit, verifies the SHA-256 of `ngiflib.c` and `ngiflib.h`, and drops them in a git-ignored `vendor/`. A mismatch stops the build.
- SPDX headers on every new file: `// SPDX-FileCopyrightText: 2026 Brody Dugger` / `// SPDX-License-Identifier: MIT` (`#` for Makefile/shell/Python).
- Target-agnostic: nothing under `fuzzer/src` is changed; all target code lives under `targets/ngiflib-current/`.
- `scripts/test` is the one test command and must stay green and fast — no fuzzing campaign runs inside it.
- Only `ngiflib.c` is compiled with `$(COV)`, so edge counts describe ngiflib alone.
- Deterministic given `--seed`.
- Never edit ngiflib itself; the only permitted source edit is a minimal one to `harness.c` if the current API differs, and it is documented.

## Review Focus

- **ngiflib API drift:** current `ngiflib.h` may have renamed a `struct ngiflib_gif` field, a mode flag, or `LoadGif`'s signature; the harness must still drive the decoder correctly, not just compile. → Task 1 build + Task 3 `samples_run_clean_in_both_modes` (gross misbehaviour shows as a crash or non-clean decode).
- **The screen-size cap boundary:** a GIF exactly at `CAP_PIXELS` must still decode; one over it must be skipped whole (never padded/copied). → Task 4 `test.sh` cap cases.
- **Truncated / tiny input:** an input too short to carry a screen size (under 10 bytes) must still reach the decoder without the harness itself faulting. → Task 4 `test.sh` `header_only`/empty cases.
- **The old known-bug triggers on current code:** the four 2018 triggers should now decode without crashing (the point of "current"); if any still crashes, that is a finding to record, not an assertion to force. → Task 4 verify-then-assert step.
- **Guided path determinism:** a short guided run on this target is reproducible and covers a stable floor of edges, not a brittle exact count. → Task 3 `a_short_guided_run_covers_a_floor`.

---

### Task 1: The `ngiflib-current` target builds

**Files:**
- Create: `targets/ngiflib-current/Makefile`
- Create: `targets/ngiflib-current/harness.c` (copied from `targets/ngiflib/harness.c`)
- Create: `targets/ngiflib-current/README.md` (everything but the Results section, filled in Task 5)
- Modify: `.gitignore` (ignore the new build artifacts and `vendor/`)

**Interfaces:**
- Produces: a binary `targets/ngiflib-current/ngiflib-current-cov`, built by `make -C targets/ngiflib-current`, that reads a mode byte + GIF from stdin and runs under `ForkserverTarget`/`ProcessTarget`.

- [ ] **Step 1: Pick the commit and compute hashes.** Resolve current ngiflib master to a full 40-char commit SHA (prefer the latest; `cfbedec…`, 2025-03-16, is the floor). Download `ngiflib.c` and `ngiflib.h` at that commit once and compute each file's SHA-256 for the Makefile.

- [ ] **Step 2: Write the Makefile** by copying `targets/ngiflib/Makefile` and changing only `COMMIT`, `NGIFLIB_C_SHA256`, `NGIFLIB_H_SHA256`, and the output name `ngiflib-current-cov` (and its `clean` entry). Keep the download/retry/checksum rule, the `-w` on `ngiflib.o`, and the `$(COV)`-only-on-ngiflib.c structure identical.

- [ ] **Step 3: Copy `harness.c` verbatim** from `targets/ngiflib/harness.c`.

- [ ] **Step 4: Build it.** Run `make -C targets/ngiflib-current`.
Expected: downloads, checksums pass, and `ngiflib-current-cov` links.
If it fails to compile, the API drifted: inspect current `vendor/ngiflib.h`, make the **minimal** edit to `harness.c` (field/flag/function names only), note it in the README, and rebuild to green.

- [ ] **Step 5: Smoke it by hand.** Pipe a known-good GIF (the `base` hex from `targets/ngiflib/test.sh`, mode `00`) into `ngiflib-current-cov`.
Expected: exit 0, no ASan output.

- [ ] **Step 6: Update `.gitignore`** with the three lines mirroring the old target:
```
targets/ngiflib-current/ngiflib-current-cov
targets/ngiflib-current/*.o
targets/ngiflib-current/vendor/
```

- [ ] **Step 7: Write the README** (all but Results): version (commit + date + "all rights reserved, downloaded not committed"), build/run commands, the mode-byte input convention, the `CAP_PIXELS` cap, a note that this is the *current* code for a robustness baseline (contrast with the old target), and any harness edit made in Step 4. Leave a `## Results` heading with a "filled in Task 5" placeholder.

- [ ] **Step 8: Commit**
```bash
git add targets/ngiflib-current/Makefile targets/ngiflib-current/harness.c targets/ngiflib-current/README.md .gitignore
git commit -m "ngiflib-current target: build current ngiflib under ASan+coverage"
```

---

### Task 2: The samples

**Files:**
- Create: `targets/ngiflib-current/make_samples.py` (copied from `targets/ngiflib/make_samples.py`)
- Create: `targets/ngiflib-current/samples/*.gif` (generated, committed)

**Interfaces:**
- Consumes: `ngiflib-current-cov` (Task 1).
- Produces: a `samples/` dir of mode-byte + valid-GIF seeds for `dumbfuzz --samples`.

- [ ] **Step 1: Copy `make_samples.py` verbatim** from the old target.

- [ ] **Step 2: Generate the samples.** Run the script to write `targets/ngiflib-current/samples/`.
Expected: the same eight `*.gif` files as the old target (the generator is deterministic and byte-for-byte reproducible).

- [ ] **Step 3: Confirm every sample decodes cleanly** in both modes by hand: for each `samples/*.gif`, pipe it with a `\x00` and a `\x01` mode byte into `ngiflib-current-cov`.
Expected: exit 0, no ASan report, for all of them. (If a sample crashes on current code, that is a finding — record it in the README and stop to tell Brody; a sample must not be a self-crashing seed.)

- [ ] **Step 4: Commit**
```bash
git add targets/ngiflib-current/make_samples.py targets/ngiflib-current/samples
git commit -m "ngiflib-current target: sample GIF seeds"
```

---

### Task 3: Fast Rust tests

**Files:**
- Create: `fuzzer/tests/ngiflib_current.rs` (uses `mod common;`)

**Interfaces:**
- Consumes: `ngiflib-current-cov` (Task 1), `samples/` (Task 2), `dumbfuzz::forkserver::ForkserverTarget`, `dumbfuzz::guided::fuzz_guided`, `dumbfuzz::fuzz::Config`, `dumbfuzz::samples::load`.

- [ ] **Step 1: Write the tests.** Model the build/`replay` helpers on `fuzzer/tests/ngiflib.rs` (point them at `ngiflib-current`). Three tests:

```rust
// Every committed sample decodes cleanly in both colour modes (mode byte
// forced to 0 and 1): a sample must never be a self-crashing seed.
#[test]
fn the_samples_run_clean_in_both_modes() { /* load(samples,64); replay each; assert exit ok, no "AddressSanitizer"/"runtime error" */ }

// The set exercises both colour modes.
#[test]
fn the_set_covers_both_modes() { /* assert some sample[0]%2==0 and some ==1 */ }

// A short guided run on the real forkserver is reproducible and covers at
// least a conservative floor of edges — a floor, not a pinned count, so an
// rng-path change cannot make it flaky (the ISSUE-0013 lesson).
#[test]
fn a_short_guided_run_covers_a_floor() {
    // ForkserverTarget::start([ngiflib_current_cov], 5s, None); seed 1;
    // Config { iterations: ~1500, max_len: 512, samples: load(samples/), .. }.
    // let g = fuzz_guided(&mut t, &cfg, true, &mut |_, _| {})?;  // true = production
    // assert g.edges_covered >= FLOOR && g.stats.execs > 0.
}
```

- [ ] **Step 2: Run them to watch them fail first** (no binary / no floor yet is fine to observe):
Run: `cargo test --manifest-path fuzzer/Cargo.toml --test ngiflib_current -v`
Expected: they fail (or the build step runs) before the assertions are satisfied — then pass once the target and a real floor are in place.

- [ ] **Step 3: Set `FLOOR`** by running the guided test once, reading the real `edges_covered`, and hard-coding a comfortably lower round number (e.g. half). Record the observed value in a comment.

- [ ] **Step 4: Run to green**
Run: `cargo test --manifest-path fuzzer/Cargo.toml --test ngiflib_current -v`
Expected: PASS (all three).

- [ ] **Step 5: Commit**
```bash
git add fuzzer/tests/ngiflib_current.rs
git commit -m "ngiflib-current target: fast sanity + guided-floor tests"
```

---

### Task 4: `test.sh` — benign, cap, and the old bugs on current code

**Files:**
- Create: `targets/ngiflib-current/test.sh` (executable)

**Interfaces:**
- Consumes: `ngiflib-current-cov`. Reuses the hex GIF fixtures from `targets/ngiflib/test.sh`.

- [ ] **Step 1: Write `test.sh`** from the old target's, keeping the `emit`/`ok`/structure and the `set -euo pipefail`, `cd`, `make -s all`, `ASAN_OPTIONS=detect_leaks=0` preamble. Assert:
  - empty input, `base` (both modes), `not_a_gif`, `cap_1000x1000` (at the cap), `cap_1001x1000` (over the cap) all exit 0;
  - every `samples/*.gif` decodes clean in both modes;
  - a `chmod +x`.

- [ ] **Step 2: Verify the old known-bug triggers on current code.** Run `cve_interlaced`, `base_no_trailer`, `header_only`, `palette_idx3`, `no_palette` (the hex fixtures, in their modes) against `ngiflib-current-cov` by hand and record each outcome.
Expected (the hypothesis): they no longer crash in their old functions (the bugs are fixed upstream).
- For each that now decodes clean, add an `ok` assertion with a comment naming the old bug it used to trigger.
- If any **still crashes**, do **not** force a clean assertion: record it in the README as a live crash on current code (a real finding) and flag it for Brody; assert its actual observed behaviour instead.

- [ ] **Step 3: Run it**
Run: `targets/ngiflib-current/test.sh`
Expected: `ngiflib-current-cov: ok`.

- [ ] **Step 4: Commit**
```bash
git add targets/ngiflib-current/test.sh
git commit -m "ngiflib-current target: test.sh (benign, cap, old bugs now fixed)"
```

---

### Task 5: The baseline campaign + Results + TODO

**Files:**
- Modify: `targets/ngiflib-current/README.md` (fill in `## Results`)
- Modify: `TODO.md`

- [ ] **Step 1: Run the campaign.** For each seed in 1..=5, run
`dumbfuzz --guided --samples targets/ngiflib-current/samples --seed S --duration 300 --out <scratch>/s<S> -- targets/ngiflib-current/ngiflib-current-cov`,
capturing the end-of-run summary (edges covered/total, corpus, execs, execs/sec, first_crash, bug_types) and the `crashes/` dir. (~25 min total; may run in the background or be handed to Brody — note which in the writeup.)

- [ ] **Step 2: Triage any crashes.** For each distinct crash, record kind + function + minimized input, and whether it matches a known/old bug or looks new. Flag new-looking crashes for Brody (disclosure is his call; out of scope here).

- [ ] **Step 3: Write `## Results`** in the README: a per-seed table (edges/total, corpus, execs, execs/sec, crashes) and a one-paragraph read — did current ngiflib hold up, what coverage was reached, and the exact budget so it reproduces. State plainly whether anything crashed.

- [ ] **Step 4: Add a `TODO.md` Done entry** dated 2026-12-24 for the current-ngiflib baseline, linking the spec, plan, and the target README; and note cJSON-current remains the next rung.

- [ ] **Step 5: Verify** `scripts/test` → `All tests pass` (nothing regressed; the campaign itself is not in CI).

- [ ] **Step 6: Commit**
```bash
git add targets/ngiflib-current/README.md TODO.md
git commit -m "ngiflib-current target: baseline campaign results"
```
