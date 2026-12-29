<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# ngiflib target

An old [ngiflib](https://github.com/miniupnp/ngiflib) (a small GIF decoder)
with known memory bugs, the second real target after cJSON. It decodes a GIF
straight from memory, so the harness is small; the bugs are write and read
overflows driven by sizes in the file.

- **Version:** commit `3bb9980edf43087335058e2a3a66a25eed185859`
  (2018-12-15), the parent of the deinterlacing fix `37d939a`.
- **Not committed.** ngiflib has no license: its files say "all rights
  reserved" and the author asks to be contacted. So the code is **not** in
  this repository. `make` downloads it from GitHub (retrying a few times, so
  a one-off network hiccup in CI does not fail the build) and checks the
  SHA-256 of the two files it uses (`ngiflib.c`, `ngiflib.h`) against the
  hashes in the [Makefile](Makefile); a mismatch stops the build. The
  download lands in `vendor/`, which git ignores. `make distclean` removes it.

## Building and running

```
make                       # downloads, checks, builds ngiflib-cov
printf '0' | cat - a.gif | ./ngiflib-cov   # decode a.gif as indexed
printf '1' | cat - a.gif | ./ngiflib-cov   # decode it as true colour
./ngiflib-cov < crash-file # replay a crash the fuzzer saved
```

The **first input byte** picks the colour mode: even → indexed (8-bit),
odd → true colour (24-bit). The rest of the input is the GIF. Both modes
matter: two of the bugs happen only in true colour, and the frame buffer is
four times larger there, so overflows land differently.

## The screen-size cap

Before decoding, the harness reads the logical screen width and height and
skips any GIF over **1,000,000 pixels**. In true colour ngiflib allocates and
fills `4 x width x height` bytes, which two byte edits can push toward 17 GB
and get the run killed for memory. The cap only skips the input; it never
pads or copies it, so ASan still sees every access. A GIF too short to carry
a screen size (under 10 bytes) is never capped, so bug 4 below stays
reachable. A general memory limit in the fuzzer is
[ISSUE-0012](../../issues/open/0012-no-memory-limit-per-run.md).

## Known bugs

The version at `3bb9980` has these, each fixed by a later commit. `test.sh`
feeds one input per bug (built and verified by hand) and checks the crash's
kind and function; that pair is what tells them apart.

| Bug | Fix commit | What | Crash | `test.sh` input |
|---|---|---|---|---|
| 1 | `37d939a` | **CVE-2019-16346**: an interlaced image 4 rows tall or less writes rows past the frame buffer | heap-buffer-overflow **WRITE** in `WritePixels` (or `WritePixel`) | `cve_interlaced`, both modes |
| 2 | `5bad360` | a pixel index past the palette is looked up | heap-buffer-overflow **READ** in `GifIndexToTrueColor`; true colour only | `palette_idx3`, mode 01 |
| 3 | `0245fd4` | true colour with no palette at all | **SEGV** in `GifIndexToTrueColor` or `FillGifBackGround` | `no_palette`, mode 01 |
| 4 | `19913ae` | memory mode has no input length, so an input that ends early is read past its end | heap-buffer-overflow **READ** in `GetByte` / `GetByteStr` | `base_no_trailer`, `header_only` |

**Bug 4 dominates every run.** This version does not track how many bytes
are left, so any input that stops early is read past its end, and the driver
hands the decoder exactly `size` bytes, so ASan catches it at once. Most
crashes the fuzzer finds will be bug 4. It is a real, known bug; hiding it
would hide overflows, so it stays visible.

### Two more bugs that cannot be told apart here

Fixes `fb2713a` (a miscounted pixel total, 2023) and `de0f820` (an unchecked
read at end of file, 2023) are also bugs at `3bb9980`, but with this version
and harness their crash is identical to bug 4: both end by reading past the
input. In file mode they would read uninitialised memory instead, which ASan
does not see either. So they are **not separable**, and the fuzzer's bug
count is of bugs 1 to 4 only.

## The samples

`samples/` holds the tiny GIFs for `dumbfuzz --samples`, written byte by byte
by [make_samples.py](make_samples.py) (re-running gives identical files). Each
is a mode byte followed by a small valid GIF, and each keeps the rule that
puts it **at least two edits** from CVE-2019-16346: not interlaced, screen at
least 8 rows tall, every image at row 0. The eight cover both colour modes,
both signatures (`GIF87a` and `GIF89a`), local and global palettes, an
animation with a Graphic Control Extension, a transparent colour, and LZW
code sizes 2 and 4.

To confirm the two-edit distance, every single edit of every sample (each bit
flip, each byte set to each other value, each insert, each delete) was run
through `ngiflib-cov` on 2026-12-22: **183,008 edits in all, none reached
bug 1** (a WRITE in `WritePixel`/`WritePixels`). This scan is too slow for
`scripts/test`; the structural rule above, checked in `fuzzer/tests/ngiflib.rs`
and `test.sh`, stands in for it there.

## Why indexed mode does not crash on a bad index

`palette_idx3` has a pixel of index 3 against a 2-colour palette. In true
colour that reads `palette[3]`, two entries past the end (bug 2). In indexed
mode the decoder just stores the byte and never looks the colour up, so the
same input exits 0. `test.sh` checks both.

## Structure-aware mutation (2026-12-27)

With a GIF-marker dictionary (`--dict`, token ops + corpus splicing), a
same-budget A/B (5 seeds × 180 s) reached **145–153 / 220 edges vs 135–144**
without it (a win on every seed) and hit the rarer `SEGV` deep-bug signature in
**4 of 5 seeds vs 3 of 5**. See the
[spec Results](../../docs/specs/2026-12-27-structure-aware-mutation-design.md).
