# Current-cJSON robustness baseline Implementation Plan


**Goal:** Stand up a `targets/cjson-current/` target that fuzzes the current cJSON under ASan + coverage, and record a robustness/coverage baseline (crashes, or a clean run) in its README.

**Architecture:** A new sibling target that mirrors `targets/cjson/` exactly — download+checksum the current source into a git-ignored `vendor/`, reuse the existing `harness.c` and committed sample inputs, build `cjson-current-cov` with the shared runtime — then run a by-hand campaign and write up the numbers. The old `targets/cjson/` target is left untouched. No change to `fuzzer/src`.

**Tech Stack:** C (clang, ASan, SanitizerCoverage), the existing `targets/runtime/` driver + cov runtime, GNU make, and Rust integration tests in `fuzzer/tests/`.

**Spec:** `docs/specs/2026-12-24-cjson-current-baseline-design.md`

## Global Constraints

- cJSON is MIT, but by Brody's explicit choice the source is **not committed**: the Makefile downloads it at a pinned commit, verifies the SHA-256 of `cJSON.c` and `cJSON.h`, and drops them in a git-ignored `vendor/`. A mismatch stops the build. (Consistent with every other target.)
- SPDX headers on every new file: `// SPDX-FileCopyrightText: 2026 Brody Dugger` / `// SPDX-License-Identifier: MIT` (`#` for Makefile/shell).
- Target-agnostic: nothing under `fuzzer/src` is changed; all target code lives under `targets/cjson-current/`.
- `scripts/test` is the one test command and must stay green and fast — no fuzzing campaign runs inside it.
- Only `cJSON.c` is compiled with `$(COV)`, so edge counts describe cJSON alone.
- Deterministic given `--seed`.
- Never edit cJSON itself; the only permitted source edit is a minimal one to `harness.c` if the current API differs, and it is documented.

## Review Focus

- **cJSON API drift:** current `cJSON.h` is expected unchanged, but a renamed/removed function or changed signature (`cJSON_Parse`, `cJSON_Print*`, `cJSON_PrintBuffered`, `cJSON_Minify`, `cJSON_Duplicate`, `cJSON_GetObjectItem`, …) would break the harness; it must still drive the parser correctly, not just compile. → Task 1 build + Task 2 `the_samples_run_clean_in_both_modes` (gross misbehaviour shows as a crash or non-clean decode).
- **The old known-bug triggers on current code:** the four 2016-era triggers (`0"\`, `1"`, `1/*`, `1"\`) should now run without crashing (the point of "current"); if any still crashes, that is a finding to record, not an assertion to force. → Task 3 verify-then-assert step.
- **Empty / mode-only input:** an empty input and a bare mode byte (`0`, `1`) must reach the parser/minifier without the harness itself faulting. → Task 3 `test.sh` benign cases.
- **Minify in place on a NUL-terminated copy:** the harness hands `cJSON_Minify` a heap copy sized exactly `size` with `text[size-1]='\0'`; a minify input that reads past the terminator would be an ASan hit. → Task 3 `test.sh` minify cases + Task 2 odd-mode sample replays.
- **Guided path determinism:** a short guided run on this target is reproducible and covers a stable floor of edges, not a brittle exact count. → Task 2 `a_short_guided_run_covers_a_floor`.

---

### Task 1: The `cjson-current` target builds (with samples)

**Files:**
- Create: `targets/cjson-current/Makefile`
- Create: `targets/cjson-current/harness.c` (copied from `targets/cjson/harness.c`)
- Create: `targets/cjson-current/samples/*` (copied verbatim from `targets/cjson/samples/`)
- Create: `targets/cjson-current/README.md` (everything but the Results section, filled in Task 4)
- Modify: `.gitignore` (ignore the new build artifacts and `vendor/`)

**Interfaces:**
- Produces: a binary `targets/cjson-current/cjson-current-cov`, built by `make -C targets/cjson-current`, that reads a mode byte + text from stdin (even = parse+use, odd = minify) and runs under `ForkserverTarget`/`ProcessTarget`.
- Produces: `targets/cjson-current/samples/` — the eight committed seeds for `dumbfuzz --samples`, each already carrying its mode byte.

- [ ] **Step 1: Pick the commit and compute hashes.** Resolve current cJSON master to a full 40-char commit SHA (prefer the latest release/tag). Download `cJSON.c` and `cJSON.h` at that commit once and compute each file's SHA-256 for the Makefile.

- [ ] **Step 2: Write the Makefile** by copying `targets/cjson/Makefile` and adding the download/retry/checksum rule modelled on `targets/ngiflib/Makefile` (cJSON's old Makefile has no download rule — it assumed a committed `vendor/`; the current target must fetch like ngiflib does). Set `COMMIT`, `CJSON_C_SHA256`, `CJSON_H_SHA256`, and the output name `cjson-current-cov` (and its `clean`/`distclean` entries). Keep `-w` on `cJSON.o`, the `$(COV)`-only-on-`cJSON.c` structure, and the `-lm` link identical.

- [ ] **Step 3: Copy `harness.c` verbatim** from `targets/cjson/harness.c`.

- [ ] **Step 4: Copy the samples verbatim.** `cp targets/cjson/samples/* targets/cjson-current/samples/`.

- [ ] **Step 5: Build it.** Run `make -C targets/cjson-current`.
Expected: downloads, checksums pass, and `cjson-current-cov` links.
If it fails to compile, the API drifted: inspect current `vendor/cJSON.h`, make the **minimal** edit to `harness.c` (function/field names or a changed signature only), note it in the README, and rebuild to green.

- [ ] **Step 6: Smoke it by hand.** Pipe `0{"a":[1,true,null]}` (parse) and `1{"a": [1, 2]}` (minify) into `cjson-current-cov`.
Expected: exit 0, no ASan output.

- [ ] **Step 7: Update `.gitignore`** with three lines mirroring the ngiflib-current target:
```
targets/cjson-current/cjson-current-cov
targets/cjson-current/*.o
targets/cjson-current/vendor/
```

- [ ] **Step 8: Write the README** (all but Results): version (commit + date + "MIT, downloaded not committed, for fuzzing only"), build/run commands, the mode-byte input convention, a note that this is the *current* code for a robustness baseline (contrast with the old target, whose known bugs are fixed here), a Samples section, and any harness edit made in Step 5. Leave a `## Results` heading with a "filled in Task 4" placeholder.

- [ ] **Step 9: Commit**
```bash
git add targets/cjson-current/Makefile targets/cjson-current/harness.c targets/cjson-current/samples targets/cjson-current/README.md .gitignore
git commit -m "cjson-current target: build current cJSON under ASan+coverage with samples"
```

---

### Task 2: Fast Rust tests

**Files:**
- Create: `fuzzer/tests/cjson_current.rs` (uses `mod common;`)

**Interfaces:**
- Consumes: `cjson-current-cov` + `samples/` (Task 1), `dumbfuzz::forkserver::ForkserverTarget`, `dumbfuzz::fuzz::Config`, `dumbfuzz::guided::fuzz_guided`, `dumbfuzz::samples::load`. Mirror the exact shape of `fuzzer/tests/ngiflib_current.rs` (same helpers, same `Config { seed, iterations, duration, max_len, out, samples }` fields, same `fuzz_guided(&mut t, &cfg, true, &mut |_, _| {})` call — `true` = production deprioritize).

- [ ] **Step 1: Write the tests.** Three tests, modelled on `ngiflib_current.rs` but pointed at `cjson-current` and cJSON's parse/minify modes:

```rust
// Every committed sample runs cleanly in both modes (mode byte forced to 0
// = parse, 1 = minify): a sample must never be a self-crashing seed.
#[test]
fn the_samples_run_clean_in_both_modes() { /* load(samples,64); for each, set input[0]=0 then 1; replay; assert exit ok && no "AddressSanitizer" && no "runtime error" */ }

// The committed set carries both a parse-mode and a minify-mode seed.
#[test]
fn the_set_covers_both_modes() { /* assert samples.iter().any(|s| s[0]%2==0) && any(|s| s[0]%2==1) */ }

// A short guided run on the real forkserver is reproducible and covers at
// least a conservative floor of edges — a floor, not a pinned count, so an
// rng-path change cannot make it flaky (the ISSUE-0013 lesson).
#[test]
fn a_short_guided_run_covers_a_floor() {
    // ForkserverTarget::start([cjson_current_cov], 5s, None); seed 1;
    // Config { seed:1, iterations:~1500, duration:None, max_len:512, out, samples:load(samples/,512) }.
    // let g = fuzz_guided(&mut t, &cfg, true, &mut |_, _| {}).unwrap();
    // assert g.stats.execs > 0 && g.edges_covered >= FLOOR.
}
```
Note: cJSON's samples already carry a mix of mode bytes, so `the_set_covers_both_modes` should pass as-is; if the copied set happens to be all one parity, add one seed of the other mode in Task 1 and note it.

- [ ] **Step 2: Run them to watch them fail first** (no binary / no floor yet):
Run: `cargo test --manifest-path fuzzer/Cargo.toml --test cjson_current -v`
Expected: fails before the assertions are satisfied (build runs, floor unset/too high) — then passes once the target and a real floor are in place.

- [ ] **Step 3: Set `FLOOR`** by running the guided test once, reading the real `edges_covered`, and hard-coding a comfortably lower round number (e.g. roughly half). Record the observed value and date in a comment (as `ngiflib_current.rs` does).

- [ ] **Step 4: Run to green**
Run: `cargo test --manifest-path fuzzer/Cargo.toml --test cjson_current -v`
Expected: PASS (all three).

- [ ] **Step 5: Commit**
```bash
git add fuzzer/tests/cjson_current.rs
git commit -m "cjson-current target: fast sanity + guided-floor tests"
```

---

### Task 3: `test.sh` — benign inputs and the old bugs on current code

**Files:**
- Create: `targets/cjson-current/test.sh` (executable)

**Interfaces:**
- Consumes: `cjson-current-cov`. Reuses the input fixtures from `targets/cjson/test.sh`.

- [ ] **Step 1: Write `test.sh`** from the old target's, keeping the `set -euo pipefail`, `cd`, `make -s all`, `ASAN_OPTIONS=detect_leaks=0` preamble and the `fail` helper. Assert as benign (exit 0): the empty input, `0`, `1`, and the old benign set (`0{"a":[1,true,null]}`, `0"`, `0\`, `0"a"`, `0"\""`, `0[1,"a",{"b":null}]`, `1{"a": [1, 2]}`, `1/* closed */ 1`, `1// to the end`), plus a loop asserting every `samples/*` decodes clean. End with `chmod +x` done (the file is created executable) and an `echo "cjson-current-cov: ok"`.

- [ ] **Step 2: Verify the old known-bug triggers on current code.** Run the four old triggers against `cjson-current-cov` by hand and record each outcome:
  - `0"\`  (was CVE-2016-10749 in `parse_string`)
  - `1"`   (was an overflow in `cJSON_Minify`)
  - `1/*`  (was an overflow in `cJSON_Minify`)
  - `1"\`  (was an overflow in `cJSON_Minify`)
Expected (the hypothesis): they no longer crash (fixed upstream).
- For each that now runs clean, add an `ok` assertion with a comment naming the old bug it used to trigger.
- If any **still crashes**, do **not** force a clean assertion: record it in the README as a live crash on current code (a real finding), flag it for Brody, and assert its actual observed behaviour instead.

- [ ] **Step 3: Run it**
Run: `targets/cjson-current/test.sh`
Expected: `cjson-current-cov: ok`.

- [ ] **Step 4: Commit**
```bash
git add targets/cjson-current/test.sh
git commit -m "cjson-current target: test.sh (benign, old bugs now fixed)"
```

---

### Task 4: The baseline campaign + Results + TODO

**Files:**
- Modify: `targets/cjson-current/README.md` (fill in `## Results`)
- Modify: `TODO.md`

- [ ] **Step 1: Run the campaign.** For each seed in 1..=5, run
`dumbfuzz --guided --samples targets/cjson-current/samples --seed S --duration 300 --out <scratch>/s<S> -- targets/cjson-current/cjson-current-cov`,
capturing each run's `summary.json` (edges covered/total, corpus, execs, execs/sec, first_crash, bug_types) and the `crashes/` dir. (~25 min total; may run in the background or be handed to Brody — note which in the writeup.)

- [ ] **Step 2: Triage any crashes.** For each distinct crash, record kind + function + minimized input, and whether it matches a known/old bug or looks new. Flag new-looking crashes for Brody (disclosure is his call; out of scope here).

- [ ] **Step 3: Write `## Results`** in the README: a per-seed table (edges/total, corpus, execs, execs/sec, crashes) and a one-paragraph read — did current cJSON hold up, what coverage was reached, and the exact budget so it reproduces. State plainly whether anything crashed.

- [ ] **Step 4: Update `TODO.md`:** add a Done entry dated 2026-12-24 for the current-cJSON baseline, linking the spec, plan, and the target README; and mark the "current versions of both" long-term item complete (both current ngiflib and current cJSON now done).

- [ ] **Step 5: Verify** `scripts/test` → `All tests pass` (nothing regressed; the campaign itself is not in CI).

- [ ] **Step 6: Commit**
```bash
git add targets/cjson-current/README.md TODO.md
git commit -m "cjson-current target: baseline campaign results"
```
