<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# ngiflib Target, Milestone 1 (Tiny GIFs): Plan


**Goal:** an old ngiflib as a third target, fed from tiny hand-made GIFs;
5 of 5 seeds find CVE-2019-16346, and the Results count bugs 1 to 4.

**Architecture:** a new `targets/ngiflib/` folder like `targets/cjson/`: a
Makefile that downloads and checks ngiflib at `3bb9980`, a harness on the
shared driver, committed samples written by a script. The fuzzer, driver
and runtime do not change.

**Spec:** [`2026-12-21-ngiflib-target-design.md`](../specs/2026-12-21-ngiflib-target-design.md)
(the bug table, the sample rule and the cap are there; this plan does not
repeat them).

## Constraints

- **ngiflib's code is never committed.** `vendor/` and the download are
  ignored (root `.gitignore`, next to the cJSON lines: the repo keeps its
  ignore rules there, not in a per-target `.gitignore` as the spec's layout
  sketched).
- Commit: `3bb9980edf43087335058e2a3a66a25eed185859`. URL:
  `https://github.com/miniupnp/ngiflib/archive/3bb9980edf43087335058e2a3a66a25eed185859.tar.gz`.
- `fuzzer/src/`, `targets/runtime/`, `mutate.rs` do not change; nothing in
  them names ngiflib (`nothing_shared_mentions_a_target` already checks).
- Input = 1 mode byte (even indexed, odd true colour) + the GIF.
- Cap: skip when width × height > 1,000,000; GIF shorter than 10 bytes
  (after the mode byte) is never skipped.
- Every sample ≤ 64 bytes including the mode byte; not interlaced; screen
  ≥ 8 rows; every image at row 0; ends with `;`; no crash in either mode.
- `invalid_gif/` files from the library are never used, anywhere.
- `ASAN_OPTIONS=detect_leaks=0` in every check, as for cJSON.
- Every Rust test is in `fuzzer/tests/`.

---

### 1. The target builds, and its four bugs are pinned

**Files:** `targets/ngiflib/{Makefile,harness.c,test.sh,README.md}` (new),
`.gitignore`, `scripts/test`.

**Gives:** `targets/ngiflib/ngiflib-cov` (built by `make -C targets/ngiflib`);
`targets/ngiflib/vendor/{ngiflib.c,ngiflib.h}`.

- [ ] **Confirm the CVE by hand first** (spec: before anything depends on
  it). Build a throwaway ASan binary of `3bb9980` with a 10-line harness in
  the scratchpad, feed it the 2×2 interlaced GIF in indexed mode, and see a
  heap-buffer-overflow WRITE in `WritePixel` or `WritePixels`. If it does
  not crash, stop and bring it to Brody: the spec's reading is wrong.
- [ ] `Makefile`: as cJSON's (`-O0 -g -fsanitize=address`, `-w` and `$(COV)`
  on `ngiflib.c` only, `driver.o`, `cov_runtime.o`), plus a `vendor/` rule:
  `curl -fsSL` to a temp dir, `tar` out only `*/ngiflib.c` and
  `*/ngiflib.h`, `sha256sum -c` against `NGIFLIB_C_SHA256` and
  `NGIFLIB_H_SHA256` (variables, so they can be overridden to test the
  failure), then move into `vendor/`. On any failure: delete the temp dir,
  leave no `vendor/`, and print
  `ngiflib: download or checksum failed for <file>; delete targets/ngiflib/vendor and run make again, or check the commit in the Makefile`.
  `clean` removes objects and the binary, not `vendor/`; `distclean` also
  removes `vendor/`.
- [ ] `harness.c`: `LLVMFuzzerTestOneInput(data, size)`: size 0 → return;
  mode from `data[0] & 1` (1 → `NGIFLIB_MODE_FROM_MEM` only, 0 →
  `NGIFLIB_MODE_FROM_MEM | NGIFLIB_MODE_INDEXED`); the GIF is `data + 1`,
  never copied; the cap reads bytes 6–9 of the GIF when it is at least 10
  bytes long; zeroed `struct ngiflib_gif` on the stack, `log` NULL;
  `while (LoadGif(&gif) == 1) {}`; `GifDestroy(&gif)`... **check first**
  whether `GifDestroy` frees the struct itself; if so, allocate it with
  `calloc`. A header comment like cJSON's, with how to run one by hand.
- [ ] `test.sh`, in cJSON's style (`fail`, an `overflows`-like helper that
  checks exit code, `ERROR: AddressSanitizer: <kind>`, READ/WRITE and the
  function in the stack). Inputs written with `printf` and `\x` escapes,
  each in a named shell variable with a one-line comment of what its bytes
  are. Base: a valid 2×8 one-image GIF89a (global 2-colour palette, LZW
  code size 2), used for the near misses below.
  - exit 0: empty input; `0`+`hello!` (not a GIF); the base GIF in both
    modes; the base GIF with screen 1,000×1,000 in true colour (at the
    cap, decoded); screen 1,001×1,000 in true colour (over the cap,
    skipped; must finish in under 1 s).
  - bug 1: `0` + 2×2 screen, 2×2 interlaced image → WRITE in
    `WritePixel|WritePixels`. Also in true colour (`1` + same).
  - bug 4: the base GIF without its `;` and last data block → READ in
    `GetByte|GetByteStr`; and `0GIF89a` (header only, under 10 bytes, so
    never capped) → READ in `GetByte|GetByteStr`.
  - bug 2: `1` + 2-colour palette, a pixel of index 3 → READ in
    `GifIndexToTrueColor`. The same input with `0` exits 0 (indexed mode
    never looks the colour up).
  - bug 3: `1` + no global palette, no local palette → `SEGV` with
    `GifIndexToTrueColor` or `FillGifBackGround` in the stack.
- [ ] `scripts/test`: run `targets/ngiflib/test.sh` after cJSON's, the same
  way.
- [ ] `README.md`: source, commit, why it is downloaded (the license), the
  four bugs with the `test.sh` input that pins each, bugs 5 and 6 as "not
  separable" with the one-line reason, the cap, how to replay a crash
  (`./ngiflib-cov < file`), and how to pick the mode by hand.
- [ ] `.gitignore`: `targets/ngiflib/vendor/`, `targets/ngiflib/*.o`,
  `targets/ngiflib/ngiflib-cov`.
- [ ] By hand, once: `make -C targets/ngiflib distclean && make -C
  targets/ngiflib NGIFLIB_C_SHA256=0000` fails with the message and leaves
  no `vendor/`; then a plain `make` succeeds.
- [ ] Check: `scripts/test`.

### 2. The samples

**Files:** `targets/ngiflib/{make_samples.py,samples/}` (new),
`fuzzer/tests/ngiflib.rs` (new), `targets/ngiflib/{test.sh,README.md}`.

**Uses:** `ngiflib-cov` from Task 1; `dumbfuzz::samples::load`.

- [ ] Tests (`tests/ngiflib.rs`), with the helpers of `tests/cjson.rs`
  (build with `make -s -C`, `replay`):
  - `every_sample_keeps_the_rule`: `load(.., 64)` succeeds (so each is ≤ 64
    bytes); there are at least 8; a small walker over the GIF blocks
    (header, screen, palettes, extensions, image descriptors, data
    sub-blocks, trailer) finds for each: signature `GIF87a` or `GIF89a`,
    screen height ≥ 8, every image descriptor with top row 0 and the
    interlaced bit (`0x40`) clear, and `;` as the last byte with nothing
    after it. A walker that runs off the end fails the test.
  - `the_set_covers_both_modes_and_both_versions`: some sample starts with
    an even byte and some with an odd one; some has `GIF87a` and some
    `GIF89a`; some has two images.
  - `the_samples_run_clean_in_both_modes`: each sample, with its first
    byte set to `0` and to `1`, exits 0 with no ASan report.
  - Red: the folder does not exist yet.
- [ ] `make_samples.py`: one function per sample, each a `bytes` built
  from named parts (header, screen, palette, GCE, descriptor, LZW data,
  trailer) with a comment saying why that sample exists. It writes
  `samples/NN-name.gif` and checks the rule itself before writing (the
  spec leaves that to the builder: yes, since it is cheap and fails
  earlier). LZW data is written by hand or by a ~20-line encoder in the
  script; either way, every sample must decode (the Rust test proves it).
  The list is the spec's (1×1; 8×8 global palette; local palette only; two
  images with a GCE; transparent colour; image smaller than the screen;
  `GIF87a`; code sizes 2 and ≥ 3).
- [ ] `test.sh`: add "every file in `samples/` exits 0 in both modes".
- [ ] Reproducible: `python3 targets/ngiflib/make_samples.py && git status
  --short targets/ngiflib/samples` shows nothing after a second run.
- [ ] By hand, once (scratchpad script, not committed): every single edit
  of every sample (8 bit flips and 255 other values per byte, an insert of
  each of 256 values at each position, a delete at each position) run
  through `ngiflib-cov`; count those that crash with bug 1 (WRITE in
  `WritePixel(s)`). Must be 0. Record the totals and the date in the
  README.
- [ ] Check: `scripts/test`.

### 3. The runs (Brody)

- [ ] `make -C targets/ngiflib`, then seeds 1 to 5:
  `cargo run --release --manifest-path fuzzer/Cargo.toml -- --guided --seed $s --samples targets/ngiflib/samples --duration 99 --out out/ngiflib-samples-$s -- targets/ngiflib/ngiflib-cov`.
- [ ] Comparison only: the same five without `--samples`, to
  `out/ngiflib-bare-$s`.
- [ ] Read the folders and fill in the spec's **Results**: per
  seed, edges and functions, runs/sec, the run of the first bug 1, which of
  bugs 1 to 4 were found (each stored crash classified by type, READ/WRITE,
  function and mode, per the spec), and any "unknown" crash investigated.
  Then `TODO.md`.

## Review Focus

1. **An input of just the mode byte, or a header cut short** (`0`,
   `0GIF89a`): bug 4, not a hang and not skipped by the cap (Task 1,
   `0GIF89a` in `test.sh`).
2. **A screen exactly at the cap**: decoded, not skipped; one over:
   skipped at once (Task 1, the 1,000×1,000 and 1,001×1,000 inputs).
3. **The download failing or changing**: `make` stops with a message and
   no half-made `vendor/` (Task 1, the by-hand step).
4. **Indexed mode with a pixel past the palette**: not a crash, so bug 2
   is only claimed in true colour (Task 1, the same input with `0`).
5. **A sample edited in a hex editor and left without its trailer**: the
   test names the file, rather than the fuzzer meeting a sample that
   crashes (Task 2, `every_sample_keeps_the_rule`).

## Done when

- [x] `scripts/test` passes locally and in CI.
- [~] Seeds 1 to 5 each find bug 1 (Task 3). **4 of 5** do; seed 5 missed
      the CVE at 99 s and again at 300 s. Recorded as the result (Brody,
      2026-12-22), with the cause logged as
      [ISSUE-0013](../../issues/open/0013-shallow-crash-starves-deep-bugs.md).
- [x] **Results** are filled in.
