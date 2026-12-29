<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Structure-Aware Mutation Implementation Plan


**Goal:** Give the guided fuzzer a per-target token dictionary and generic corpus splicing, turned on by `--dict FILE`, so more mutated inputs survive the parser and reach deep code — measurably beating the byte-level baseline.

**Architecture:** All format knowledge lives in an opaque per-target `dict` file; the engine only ever sees a `Vec<Vec<u8>>` of tokens (like `--samples`) plus generic splicing. `--dict` is one switch that enables both token mutation ops and splicing. With no `--dict`, the guided loop draws the same RNG stream and behaves byte-for-byte as today, so the baseline is a true control and all prior results hold.

**Tech Stack:** Rust (one crate, `dumbfuzz`), bash (`scripts/campaign`), the existing `scripts/test` / campaign+baseline harness.

**Spec:** [docs/specs/2026-12-27-structure-aware-mutation-design.md](../specs/2026-12-27-structure-aware-mutation-design.md)

## Global Constraints

- All format-specific logic stays **out** of `fuzzer/src/`; the only per-format artifacts are the `dict` files shipped with each target.
- With no `--dict`, a guided run must draw the same random numbers and behave exactly as today (existing tests pass unchanged with an empty-dict argument).
- Deterministic given a seed. Rust, one crate; mutation lives in the guided loop (only caller of `mutate()`). Dumb mode is untouched.
- Tests go in `fuzzer/tests/<src name>.rs`, never inline in `src/`.
- `scripts/test` is the one test command and must stay green; real campaigns are slow and stay out of CI.
- SPDX header on every new file: `Brody Dugger`, `MIT`.

## Review Focus

- **No-dict stream unchanged** (baseline regression): a guided/mutate run with no dict must be byte-identical to today → Task 3 (existing `mutate` tests pass with `&[]`) and Task 4 (existing `guided` tests pass with empty `Config.dict`).
- **Malformed / empty dict file:** a bad line or an empty file is a clear `--dict FILE: ...` error, not a panic or a silent empty dict → Task 1 tests.
- **Token longer than `max_len`:** overwrite/insert must clamp to `max_len`, never panic or exceed it → Task 3 tests.
- **Binary tokens with `\x00` and high bytes** (GIF markers): `\xHH` decodes to the exact byte, including `\x00` → Task 1 tests.
- **`--dict` without `--guided`:** clear error, since mutation only happens in guided mode → Task 2 tests.

---

### Task 1: Dictionary file loader

**Files:**
- Create: `fuzzer/src/dict.rs`
- Modify: `fuzzer/src/lib.rs` (add `pub mod dict;`)
- Test: `fuzzer/tests/dict.rs`

**Interfaces:**
- Produces: `pub fn load(path: &std::path::Path) -> Result<Vec<Vec<u8>>, String>` — the tokens, in file order. `Err` is a `--dict {path}: ...` message for the user, mirroring `samples::load`.

Parsing (AFL/libFuzzer dictionary subset): read the file as text. For each line, trim; skip if empty or starts with `#`. Otherwise the line is `[name=]"value"`: take the content between the first `"` and the last `"` as the token body (anything before the first `"` is an ignored `name`/`@level`; anything after the last `"` must be blank). Decode escapes in the body: `\xHH` → that byte, `\\` → `\`, `\"` → `"`, `\t` `\n` `\r` → those bytes; every other byte is literal. A line with no surrounding quotes, a bad `\x` escape, or an empty file is an `Err`.

- [ ] **Step 1: Write the failing tests** in `fuzzer/tests/dict.rs`:
  - `parses_names_quotes_and_comments`: a file with `# comment`, a blank line, `kw="{"`, and bare `"true"` → `vec![b"{".to_vec(), b"true".to_vec()]`.
  - `decodes_escapes`: `"\x00\xff\t\\\""` → `vec![vec![0x00, 0xff, b'\t', b'\\', b'"']]` (pins the `\x00`/high-byte Review-Focus item).
  - `empty_file_is_error` and `line_without_quotes_is_error` and `bad_hex_escape_is_error`: each returns `Err` whose message starts with `--dict `.
  - Use a temp file (`std::env::temp_dir()` + the test name) or a fixture under `fuzzer/tests/fixtures/`.
- [ ] **Step 2: Run to verify they fail** — `cargo test --manifest-path fuzzer/Cargo.toml --test dict` → FAIL (module `dict` not found).
- [ ] **Step 3: Implement** `load` in `fuzzer/src/dict.rs` per the parsing rules above, and add `pub mod dict;` to `fuzzer/src/lib.rs`.
- [ ] **Step 4: Run to verify they pass** — same command → PASS.
- [ ] **Step 5: Commit** (`feat: --dict file loader (AFL dictionary subset)`).

---

### Task 2: `--dict` CLI flag and `Config.dict` plumbing

**Files:**
- Modify: `fuzzer/src/cli.rs` (add `dict: Option<PathBuf>`, parse `--dict`, validate, USAGE line)
- Modify: `fuzzer/src/fuzz.rs` (add `pub dict: Vec<Vec<u8>>` to `Config`)
- Modify: `fuzzer/src/main.rs` (load via `dict::load` when given; set `Config.dict`)
- Test: `fuzzer/tests/cli.rs`

**Interfaces:**
- Consumes: `dict::load` (Task 1).
- Produces: `Options.dict: Option<std::path::PathBuf>`; `Config.dict: Vec<Vec<u8>>` (empty when `--dict` absent).

`--dict` mirrors `--samples`: a valued flag, and it requires `--guided` (same check and error shape as the existing `--samples needs --guided`). Every `Config { .. }` literal (in `main.rs` and test helpers) gains `dict: Vec::new()` by default.

- [ ] **Step 1: Write the failing tests** in `fuzzer/tests/cli.rs`:
  - `dict_flag_parses`: `parse(["--guided", "--dict", "d", "--", "p"])` → `opts.dict == Some(PathBuf::from("d"))`.
  - `dict_without_guided_is_error`: `parse(["--dict", "d", "--", "p"])` → `Err` mentioning `--dict` and `--guided`.
- [ ] **Step 2: Run to verify they fail** — `cargo test --manifest-path fuzzer/Cargo.toml --test cli` → FAIL.
- [ ] **Step 3: Implement** the `dict` field + parsing + `--guided` validation + a `--dict FILE` line in `USAGE` in `cli.rs`; add `Config.dict` in `fuzz.rs`; in `main.rs` call `dict::load` when `opts.dict` is `Some` (propagating its `Err` like `samples`) and store the result, else leave empty. Update all `Config` literals to default `dict`.
- [ ] **Step 4: Run to verify they pass** — the `cli` test plus `cargo test --manifest-path fuzzer/Cargo.toml` building clean → PASS.
- [ ] **Step 5: Commit** (`feat: --dict flag wired into Config`).

---

### Task 3: Dictionary mutation ops in `mutate()`

**Files:**
- Modify: `fuzzer/src/mutate.rs` (add `dict` param + two ops)
- Modify: `fuzzer/src/guided.rs` (pass `&cfg.dict` at the `mutate` call)
- Test: `fuzzer/tests/mutate.rs`

**Interfaces:**
- Produces: `pub fn mutate(rng: &mut Rng, input: &[u8], max_len: usize, dict: &[Vec<u8>]) -> Vec<u8>` (adds the `dict` parameter).

When `dict.is_empty()` the op selector stays `rng.range_inclusive(0, 3)` and the four existing ops are unchanged — so the RNG stream and output are identical to today. When `dict` is non-empty the selector is `rng.range_inclusive(0, 5)`, adding:

```rust
// 4: overwrite a span with a dictionary token
let t = &dict[rng.range_inclusive(0, dict.len() - 1)];
let at = rng.range_inclusive(0, out.len()); // out may be empty
let end = (at + t.len()).min(out.len());
out.splice(at..end, t.iter().copied());
out.truncate(max_len);
// 5: insert a dictionary token
let t = &dict[rng.range_inclusive(0, dict.len() - 1)];
let at = rng.range_inclusive(0, out.len());
out.splice(at..at, t.iter().copied());
out.truncate(max_len);
```

- [ ] **Step 1: Update existing tests and write new ones** in `fuzzer/tests/mutate.rs`:
  - Add `, &[]` to every existing `mutate(...)` call. These (esp. `same_seed_same_output`, `can_reach_every_kind_of_edit`) must still pass — this is the no-dict-stream-unchanged proof.
  - New `token_op_can_insert_a_token`: with a fixed seed and `dict = &[b"ABCD".to_vec()]`, over many calls on `b"xx"` at least one output contains the subslice `ABCD`.
  - New `token_longer_than_max_len_is_clamped`: `dict = &[b"ABCDEFGH".to_vec()]`, `max_len = 4` → every output `len() <= 4`, no panic (pins the Review-Focus clamp item).
- [ ] **Step 2: Run to verify** — `cargo test --manifest-path fuzzer/Cargo.toml --test mutate` → the new tests FAIL to compile/pass; the updated old ones still pass.
- [ ] **Step 3: Implement** the `dict` param and ops 4/5 in `mutate.rs`; update the `mutate(&mut rng, &corpus[chosen], cfg.max_len)` call in `guided.rs` to pass `&cfg.dict`.
- [ ] **Step 4: Run to verify they pass** — `--test mutate` and the whole `cargo test` build → PASS.
- [ ] **Step 5: Commit** (`feat: dictionary token mutation ops`).

---

### Task 4: Generic corpus splicing in the guided loop

**Files:**
- Modify: `fuzzer/src/mutate.rs` (add `splice` helper)
- Modify: `fuzzer/src/guided.rs` (splice branch on the `--dict` path; `SPLICE_EVERY` const)
- Test: `fuzzer/tests/mutate.rs`, `fuzzer/tests/guided.rs`

**Interfaces:**
- Produces: `pub fn splice(rng: &mut Rng, a: &[u8], b: &[u8], max_len: usize) -> Vec<u8>` — `a[..i] ++ b[j..]` for random `i in 0..=a.len()`, `j in 0..=b.len()`, truncated to `max_len`.

In `guided.rs`, in the mutation branch (after `chosen` is picked, `parent = Some(chosen)`), gate splicing so no extra RNG draw happens off the `--dict` path:

```rust
if !cfg.dict.is_empty() && corpus.len() >= 2 && rng.range_inclusive(1, SPLICE_EVERY) == 1 {
    let b = rng.range_inclusive(0, corpus.len() - 1);
    splice(&mut rng, &corpus[chosen], &corpus[b], cfg.max_len)
} else {
    mutate(&mut rng, &corpus[chosen], cfg.max_len, &cfg.dict)
}
```

`SPLICE_EVERY` starts at `3`. Because `!cfg.dict.is_empty()` is checked first, an empty dict never draws the splice die and never splices.

- [ ] **Step 1: Write the failing tests:**
  - `fuzzer/tests/mutate.rs` `splice_is_prefix_of_a_plus_suffix_of_b`: for a fixed seed, `splice(&mut rng, b"AAAA", b"BBBB", 64)` is some `A`-prefix followed by a `B`-suffix and `len() <= 64`; and `splice(.., .., 3).len() <= 3` (clamp).
  - `fuzzer/tests/guided.rs`: update any `Config` literal to include `dict: Vec::new()`; existing guided tests must still pass unchanged (no-dict-stream proof at the loop level). Add `empty_dict_never_splices` if feasible: a guided run with `dict` empty produces the same `GuidedStats` as before the change for a fixed seed (or assert behavior via an existing deterministic guided test still passing).
- [ ] **Step 2: Run to verify** — `cargo test --manifest-path fuzzer/Cargo.toml --test mutate --test guided` → new FAIL, old PASS.
- [ ] **Step 3: Implement** `splice` in `mutate.rs` and the gated branch + `SPLICE_EVERY` in `guided.rs`.
- [ ] **Step 4: Run to verify they pass** — same command, plus full `cargo test` → PASS.
- [ ] **Step 5: Commit** (`feat: generic corpus splicing on the --dict path`).

---

### Task 5: Per-target dictionaries and campaign wiring

**Files:**
- Create: `targets/cjson/dict`, `targets/cjson-current/dict` (identical JSON tokens), `targets/ngiflib/dict`, `targets/ngiflib-current/dict` (identical GIF tokens)
- Modify: `scripts/campaign` (auto-pass `--dict targets/<t>/dict` when present)
- Test: `fuzzer/tests/dict.rs`

JSON `dict` starter tokens (one `"..."` per line): `{` `}` `[` `]` `:` `,` `"` `true` `false` `null` `0` `-1` `1e9` `""` `\\u0041`. GIF `dict` starter tokens: `GIF89a` `GIF87a` `\x2c` (image separator) `\x3b` (trailer) `\x00` (block terminator) `\x21\xf9\x04` (graphic control) `\x21\xff` (application ext) `\x21\xfe` (comment ext).

In `scripts/campaign`'s run path, alongside `sample_args`, add a `dict_args` that is `(--dict "targets/$target/dict")` when that file exists and `CAMPAIGN_NO_DICT` is unset (the A/B control disables it). Add both to the `dumbfuzz` invocation.

- [ ] **Step 1: Write the failing test** in `fuzzer/tests/dict.rs` `committed_target_dicts_parse`: for each of the four `../targets/<t>/dict` paths, `dict::load` returns `Ok` with a non-empty vec. (Tests run with CWD = `fuzzer/`, so the path prefix is `../targets/`.)
- [ ] **Step 2: Run to verify it fails** — `cargo test --manifest-path fuzzer/Cargo.toml --test dict` → FAIL (files absent).
- [ ] **Step 3: Implement** — write the four `dict` files (SPDX header as a `#` comment line) and the `dict_args` wiring in `scripts/campaign`.
- [ ] **Step 4: Run to verify** — the `dict` test passes; `scripts/campaign --format scripts/testdata/campaign/clean` still matches (wiring didn't disturb the formatter); `scripts/test` green.
- [ ] **Step 5: Commit** (`feat: target dictionaries + campaign --dict wiring`).

---

### Task 6: A/B study — prove it, record honestly

**Files:**
- Modify: the spec's Results, each affected `targets/<t>/README.md`, `TODO.md` (check off + Done entry)

No new code; this is the done-bar measurement. For each target, run two campaigns with the same seeds and duration — structure-aware (`scripts/campaign <t>`) and control (`CAMPAIGN_NO_DICT=1 scripts/campaign <t>`) — and compare:
- **cjson-current:** edges covered (does it pass the ~35% / 282–311 baseline?).
- **cjson (old):** execs/time to first crash; bugs found.
- **ngiflib (old):** how many of the 5 seeds reach the CVE (baseline 4/5).

Campaigns are slow; run them in the background. Use the same params on both arms per target (match the recorded baselines where they exist).

- [ ] **Step 1:** Run the control and dict campaigns per target (background), collecting each `summary.json` / table.
- [ ] **Step 2:** Record the A/B numbers in the spec's new **Results** section and the targets' READMEs — truthfully, including any target that does not improve.
- [ ] **Step 3:** Update `TODO.md`: check off the structure-aware item and add a dated **Done** entry linking spec, plan, and `scripts/campaign`.
- [ ] **Step 4: Verify** — `scripts/test` green; the recorded numbers are present and sourced.
- [ ] **Step 5: Commit** (`docs: structure-aware mutation A/B results`).
