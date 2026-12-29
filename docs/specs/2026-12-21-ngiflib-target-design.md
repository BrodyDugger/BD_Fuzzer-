<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Second Real Target: ngiflib, from Tiny GIFs: Design

Date: 2026-12-21
Status: Approved (Brody, 2026-12-21)
Builds on: [`2026-12-18-cjson-target-design.md`](2026-12-18-cjson-target-design.md),
[`2026-12-18-cjson-harness-design.md`](2026-12-18-cjson-harness-design.md),
[`2026-12-20-sample-files-design.md`](2026-12-20-sample-files-design.md).

Decisions marked **(Brody)** are Brody's; the rest are the designer's calls.

## Purpose

The ladder of real targets is toy, cJSON, ngiflib, then the current
versions of both **(Brody)**. cJSON is done as far as its harness allows.
ngiflib is a GIF decoder: a binary format, where sizes and positions in the
file decide where pixels are written, and where the known bug is a write
past the end of a buffer.

ngiflib comes in two milestones **(Brody)**:

1. **This document: tiny GIFs.** Hand-made samples of at most 64 bytes,
   with the fuzzer as it is. It tells us whether one- and two-byte edits are
   enough on a binary format.
2. **Later, its own design: the library's real GIFs** (1.5 to 4 KB), which
   need long inputs and edits to whole blocks.

The bug is found **from ordinary GIFs, never from the author's crash
files** **(Brody, October)**.

## The target

- ngiflib at commit `3bb9980` (2018-12-15, "add POC for issue #9"), the
  parent of the fix `37d939a` (2019-04-16). `ngiflib.c` (903 lines) and
  `ngiflib.h`, unmodified. Only these two files are used; the SDL viewer
  and the command-line tools are not.
- **License:** none. The files say "All rights reserved" and the readme
  asks anyone using the library to contact the author. So its code is
  **never committed**: `make` downloads it **(Brody)** (see Building).

### The known bug: CVE-2019-16346 (issue #12)

An interlaced GIF stores its rows in four passes: every 8th row from row 0,
every 8th from row 4, every 4th from row 2, every 2nd from row 1. In
`WritePixel` and `WritePixels`, when a pass runs off the bottom of the
**screen**, the next pass starts at the image's top row + 4 (or + 2, + 1)
**without checking that this row is on the screen**. If the image's top row
+ 4 is at or past the screen's height and pixels remain, the decoder writes
past the end of the frame buffer (screen width × height bytes, or 4× that in
true colour).

For example: screen 2×2, image 2×2 at row 0, interlaced. Row 0 is written;
the next row would be 8, so pass 2 starts at row 4, which is past the
2-row buffer.

Worked out by reading the code, **not yet confirmed by running it**.
Confirming it by hand is the first step of the build.

### The count: six known bugs, four separable (Brody: count them)

Six later commits to `ngiflib.c` fix bugs present at `3bb9980`. Read from
the diffs (confirmed in the builder check; not yet run):

| # | Fix | Date | What | Crash at `3bb9980`, with this harness |
|---|---|---|---|---|
| 1 | `37d939a` | 2019-04-16 | **The CVE above** (issue #12) | heap-buffer-overflow **write** in `WritePixel` / `WritePixels` |
| 2 | `5bad360` | 2019-10-14 | Pixel index past the palette (issue #15) | heap-buffer-overflow **read** in `GifIndexToTrueColor`; true colour only |
| 3 | `0245fd4` | 2019-11-09 | True colour with no palette at all | SEGV on a null palette in `GifIndexToTrueColor` (or `FillGifBackGround`); true colour only |
| 4 | `19913ae` | 2021-08-11 | Read-from-memory mode has no length (issue #18) | heap-buffer-overflow **read** in `GetByte` / `GetByteStr` |
| 5 | `fb2713a` | 2023-06-29 | Pixel total miscounted | **same as 4:** every write is already guarded, so the miscount only keeps the decoder reading past the input |
| 6 | `de0f820` | 2023-11-26 | Extension read not checked for end of file | **same as 4:** in this version memory reads cannot fail, so the extension loop just reads past the input |

**So the count is of bugs 1 to 4.** Bugs 5 and 6 cannot be told apart from
bug 4 with any harness for this version: in file mode they would read
garbage or leave stack memory unset, which ASan does not see either. The
Results list them as "not separable", never as found or missed.

**Bug 4 will dominate.** In memory mode this version has no input length:
any input that stops early is read past its end, and ASan catches it at
once because the driver passes exactly `size` bytes. So most crashes in
every run will be bug 4. It is a real, known bug, and hiding it (padding
the input) would hide overflows from ASan, which the cJSON design made an
anti-goal. It stays visible.

## Goals

1. Guided runs with `--samples` find the CVE in **5 of 5 seeds** **(Brody)**.
2. The Results record **which of the four separable known bugs each seed
   found**
   **(Brody: the count; four, not six, after the builder check)**,
   giving milestone 2 a number to beat.
3. Adding the target needs no change to the fuzzer, the shared driver or
   the runtime: only a new folder under `targets/`.

**Non-goals:** the library's real GIFs, inputs over 64 bytes, block edits
(all milestone 2); the current version of ngiflib (step 4 of the ladder);
the SDL viewer and command-line tools; any GIF-aware mutation.

**Anti-goals: it fails even if it works, if...**
- any sample crashes, or any sample is **one edit** from the CVE **(Brody)**;
- the fuzzer, driver or runtime gain anything specific to GIFs or ngiflib;
- a crash file from the library's `invalid_gif/` folder, or anything built
  from one, is used as a sample;
- the harness hides overflows from ASan (bug 4 included);
- ngiflib's code is committed to the repository;
- the CVE is found by one lucky seed only.

## Approaches

How ngiflib gets into the build (its license rules out committing it):

| | How | Trade-off |
|---|---|---|
| **1 (chosen, Brody)** | The Makefile downloads GitHub's archive of `3bb9980`, checks it, and unpacks it into a git-ignored `vendor/` | Nothing outside `targets/ngiflib/` changes; CI, Codespaces and local Docker already run `make` and have network access. Needs the network once per fresh checkout. |
| 2 | A git submodule fixed at `3bb9980` | Git records the version, but every clone needs `--recurse-submodules`, the CI checkout must change, possibly the dev container too (the invariants), and a forgotten flag gives confusing build errors. |
| — | Committing the code with its notice | Ruled out: the author asks to be contacted first. |

What counts as an ordinary GIF:

| | Samples | Trade-off |
|---|---|---|
| **A (chosen, Brody: first)** | Tiny hand-made GIFs, at most 64 bytes | Works with the fuzzer as it is; tests whether small edits are enough. Any tiny GIF is near the CVE, hence the rule below. |
| B (Brody: next) | The library's real GIFs | Real-world, but needs long inputs and block edits first: milestone 2. |

What counts as success:

| | Rule | Trade-off |
|---|---|---|
| 1 | 5 of 5 seeds find the CVE | Easy to pass; mostly proves the setup. |
| **2 (chosen, Brody)** | 1, from samples at least two edits from the CVE, plus the count of known bugs per seed | Says more about the fuzzer, and gives milestone 2 a baseline. |

## Design

### Layout

```
targets/ngiflib/
  Makefile          downloads, checks and builds ngiflib-cov
  harness.c         LLVMFuzzerTestOneInput for ngiflib
  make_samples.py   writes samples/, byte by byte
  samples/          the tiny GIFs (committed; our own files)
  README.md         source, commit, the known bugs, how to replay a crash
  test.sh           checks the target without the fuzzer
  .gitignore        vendor/, the download, objects, ngiflib-cov
fuzzer/tests/ngiflib.rs   checks of the samples, as cjson.rs does for cJSON
```

`scripts/test` runs `targets/ngiflib/test.sh` beside the other two targets.

### Building

- `make` downloads
  `https://github.com/miniupnp/ngiflib/archive/<full 3bb9980 hash>.tar.gz`
  with `curl`, unpacks only `ngiflib.c` and `ngiflib.h` into `vendor/`, and
  checks **the SHA-256 of those two files** (not of the archive: GitHub does
  not promise archives stay byte-identical). The two hashes are written in
  the Makefile. On a mismatch or a failed download, `make` stops with a
  message naming the file and what to do, and leaves no half-unpacked
  `vendor/`.
- After that the build is as cJSON's: ASan, `-O0 -g`, `-w` for the old
  code, coverage **only on `ngiflib.c`**, the shared `driver.c` and
  `cov_runtime.c`. One binary, `ngiflib-cov`.
- No `-D` options: the library is built as it ships by default (with file
  support compiled in, though the harness never uses files; without
  `DEBUG`).

### The harness (`targets/ngiflib/harness.c`)

- **The first byte picks the colour mode**, as the first byte picks
  parse or minify in cJSON: even → indexed (`NGIFLIB_MODE_INDEXED`), odd →
  true colour. The rest of the input is the GIF. Both modes are needed:
  bug 3 is true colour only, and the frame buffer is 4× larger in true
  colour, so the two modes overflow differently.
- An input of 0 bytes returns at once.
- **Screen size cap (Brody).** Before decoding, the harness reads the
  screen's width and height (bytes 6 to 9 of the GIF, little-endian) and
  returns at once if width × height is over **1,000,000 pixels** (4 MB in
  true colour). Without it, two byte edits make true colour allocate and
  fill up to about 17 GB, which gets runs, or the whole Codespace, killed.
  The cap skips inputs; it does not pad or copy them, so ASan still sees
  every access. A GIF shorter than 10 bytes is passed on uncapped (bug 4
  must stay reachable). The cost: a bug that needs a huge screen cannot be
  found; none of bugs 1 to 4 does. A general memory limit in the fuzzer is
  [ISSUE-0012](../../../issues/open/0012-no-memory-limit-per-run.md), for
  later.
- It zeroes a `struct ngiflib_gif`, sets the mode to
  `NGIFLIB_MODE_FROM_MEM` plus the colour mode, points `input.bytes` at the
  GIF **inside the driver's exact-size buffer** (no copy, no padding), and
  leaves `log` NULL so nothing is printed.
- It calls `LoadGif` until it returns anything but 1 (0 is the end of the
  file, negative an error), then `GifDestroy`. Every image of an animated
  GIF is decoded.
- An input that does not start with `GIF87a` or `GIF89a` is still passed
  on: rejecting it is the library's job, and its checks are part of what is
  measured.

### The samples (`targets/ngiflib/samples/`)

Written by `make_samples.py` from explicit bytes (header, screen, palette,
image descriptor, LZW data, trailer), so every byte can be read in the
script, and committed. Its output is reproducible: running it again gives
identical files.

**The rule (Brody: at least two edits from the CVE):**

- no image is interlaced;
- every screen is **at least 8 rows tall**;
- every image starts at **row 0**.

An **edit** is one byte changed, bit flipped, byte inserted or byte
deleted. One call to `mutate()` may stack two edits, so a single mutation
can, rarely, make both; the rule is about the samples, not about the
fuzzer's steps. Reaching the CVE takes at least two edits: set the interlaced bit, and
either move the image down (top row + 4 at or past the screen's height) or
shrink the screen to 4 rows or fewer.

**Every sample also:** is at most 64 bytes including the mode byte; decodes
without a crash in both modes; and ends with the GIF trailer (`;`), so it
does not trigger bug 4 on its own.

**About eight samples**, each with a reason to exist, in both colour modes
across the set: a 1×1 image; an 8×8 image with a global palette; one with a
local palette and no global one; two images (an animation) with a Graphic
Control Extension; a transparent colour; an image smaller than its screen;
`GIF87a` as well as `GIF89a`; minimum code sizes 2 and 3 or more. The exact
list is the builder's, within these.

### Classifying crashes

Each distinct crash the fuzzer stores (one per triage group, not per crash
file) is given one of bugs 1 to 4, or "unknown", from its type, access
(read or write), function and colour mode, using the table above. No replay
against fixed versions is needed: the four bugs differ in at least one of
those, and `test.sh` pins each of them with an input of its own (Testing).
An "unknown" crash is investigated before the Results are written.

## Testing

`targets/ngiflib/test.sh`, without the fuzzer (`ASAN_OPTIONS=detect_leaks=0`
as for cJSON):

- every sample, in both modes, exits 0;
- a hand-written CVE input (the 2×2 interlaced example; written in the
  script, never in `samples/`) crashes with a heap-buffer-overflow **write**
  in `WritePixel` or `WritePixels` (bug 1);
- a sample with its trailer cut off crashes with a read overflow in
  `GetByte` or `GetByteStr` (bug 4);
- a true-colour input with a pixel index past a 2-colour palette crashes
  with a read overflow in `GifIndexToTrueColor` (bug 2);
- a true-colour input with no palette at all crashes in
  `GifIndexToTrueColor` or `FillGifBackGround` (bug 3);
- the empty input and a non-GIF input exit 0;
- a sample with its screen set to 1,001×1,000, in true colour, exits 0
  at once (the cap).

`fuzzer/tests/ngiflib.rs`:

- every sample is at most 64 bytes and keeps the rule above: parsed from
  its bytes, no image descriptor has the interlaced bit set, the screen is
  at least 8 rows tall, and every image's top row is 0;
- running every sample through `ngiflib-cov` crashes none of them.

Once by hand, recorded in the README: every single edit of every sample
(each bit flip, each byte set to each value, each insert, each delete) is
run through `ngiflib-cov`, and none may crash with bug 1. Too slow for
`scripts/test` (about 30,000 runs per sample); the structural check above
stands in for it there.

The library's `invalid_gif/` crash files are not used at all.

## Success criteria

- `scripts/test` passes locally and in CI.
- **5 of 5 seeds** (1 to 5) find the CVE with
  `--guided --samples targets/ngiflib/samples --duration 99`
  **(Brody's rule; the 99 s is the designer's call, the same as cJSON's)**.
- The Results give, per seed: edges and functions covered, runs/sec, the
  run at which the CVE was first found, and **which of bugs 1 to 4 were
  found**.
- For comparison only, not a rule: the same five seeds **without**
  samples. Expected: bug 4 at most, since random bytes rarely form a GIF
  header.

## Left to the builder

- The exact samples, within the rule and the list above.
- The SHA-256 values, taken once from the download and written into the
  Makefile.
- How `test.sh` writes binary inputs (for example `printf` with `\x`
  escapes).
- Whether `make_samples.py` also checks the rule itself (the Rust test
  checks it regardless).

## Results

Measured 2026-12-22, `--guided --samples targets/ngiflib/samples` on
`ngiflib-cov`, seeds 1 to 5. Run first at `--duration 99`, then again at
`--duration 300`; both gave the same outcome, so the 300 s campaign is
below. Each stored crash is classified by kind, READ/WRITE and the first
`ngiflib.c` function in its stack (a SEGV in `WritePixel`/`WritePixels` is
the CVE write landing in unmapped memory, so it counts as bug 1).

**The pass rule is not fully met: the CVE is found in 4 of 5 seeds, not 5.**
Seed 5 missed it at both 99 s and 300 s. See below; by Brody's call
(2026-12-22) this is recorded as the result rather than chased further.

| Seed | Edges of 220 | CVE (b1) | b2 | b3 | b4 | Bugs found |
|---|---|---|---|---|---|---|
| 1 | 150 | 13 | 25 | 1 | 175 | 1, 2, 3, 4 |
| 2 | 147 | 9 | 34 | 5 | 156 | 1, 2, 3, 4 |
| 3 | 146 | 6 | 45 | 2 | 133 | 1, 2, 3, 4 |
| 4 | 144 | 11 | 35 | 2 | 137 | 1, 2, 3, 4 |
| 5 | 145 | **0** | 38 | 3 | 153 | 2, 3, 4 |

Without samples, for comparison: every seed reaches only **16 of 220**
edges and finds **bug 4 only** (2 to 5 crashes each). Random bytes rarely
form a GIF header, so the decoder bails almost at once.

What this shows:

- **Samples are decisive.** They lift coverage from 16 to about 146 edges
  (9x), and they are the only reason bugs 1, 2 and 3 are found at all.
- **Four of five seeds find the CVE**, several times each (6 to 13), so for
  those seeds it is not a fluke.
- **Seed 5 never lands it**, at 99 s or 300 s. It is not stuck — it reaches
  the same ~145 edges and finds bug 3, which it missed at 99 s. It simply
  never makes the two coordinated edits the CVE needs (set the interlace
  bit and shrink the image) before the clock runs out.
- **Why one seed falls short:** bug 4 crashes on almost any truncated input,
  so the corpus floods with those, and the rare two-edit path to the CVE
  depends on a seed's own random trajectory. More time did not help, which
  says the limit is the search, not the budget. The fix is a fuzzer change,
  not a target one: see
  [ISSUE-0013](../../issues/open/0013-shallow-crash-starves-deep-bugs.md).
- **Bugs 5 and 6** never appeared as anything separable from bug 4, as the
  design predicted.

**Next, for milestone 2 (the library's real GIFs):** these numbers are the
baseline to beat, and the same `--samples` path carries over once the
fuzzer can take inputs larger than 64 bytes and edit whole blocks.
