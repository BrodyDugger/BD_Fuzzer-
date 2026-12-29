#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
# Checks, without the fuzzer, that this old ngiflib still has its known bugs
# and that ordinary GIFs and near misses do not crash it. The first input
# byte picks the colour mode: even (00) indexed, odd (01) true colour; the
# rest is the GIF. Each bug below is the one the README pins to a fix commit.
# Run from anywhere.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
make -s all

# As the fuzzer runs it: a leak is not a crash.
export ASAN_OPTIONS=detect_leaks=0

err=$(mktemp)
trap 'rm -f "$err"' EXIT
fail() { echo "FAIL: ngiflib-cov: $*" >&2; exit 1; }

# Bytes from a hex string of the mode byte followed by the GIF.
emit() { # MODE_HEX GIF_HEX
  local all="$1$2" out=""
  while [ -n "$all" ]; do out="$out\\x${all:0:2}"; all=${all:2}; done
  printf '%b' "$out"
}

# The GIFs, as hex (built and verified by hand; see README). Each is a valid
# little 2x8 image unless its name says otherwise.
base=47494638396102000800800000000000ffffff2c0000000002000800000205440c4fb300003b
cve_interlaced=47494638396102000200800000000000ffffff2c000000000200020040020344ac00003b
base_no_trailer=47494638396102000800800000000000ffffff2c0000000002000800000205440c4fb3
header_only=474946383961
palette_idx3=47494638396102000200800000000000ffffff2c00000000020002000002039ca700003b
no_palette=474946383961020002000000002c000000000200020000020344ac00003b
not_a_gif=68656c6c6f21
cap_1000x1000=474946383961e803e803800000000000ffffff2c0000000002000800000205440c4fb300003b
cap_1001x1000=474946383961e903e803800000000000ffffff2c0000000002000800000205440c4fb300003b

# ok MODE_HEX GIF_HEX: the input must decode without a crash (exit 0).
ok() {
  emit "$1" "$2" | ./ngiflib-cov >/dev/null 2>"$err" \
    || fail "benign input ($1,$2) crashed: $(cat "$err")"
}

# crashes MODE_HEX GIF_HEX KIND FUNC: must crash with an ASan report whose
# kind matches KIND (a regex, e.g. 'heap-buffer-overflow' or 'SEGV') and
# whose stack names a function matching FUNC. KIND plus FUNC is what tells
# the four bugs apart, so both are checked.
crashes() {
  if emit "$1" "$2" | ./ngiflib-cov >/dev/null 2>"$err"; then
    fail "input ($1,$2) did not crash"
  fi
  grep -qE "$3" "$err" \
    || fail "input ($1,$2): wanted kind /$3/, got: $(grep -E 'ERROR|SEGV' "$err" | head -1)"
  grep -qE "in ($4)" "$err" \
    || fail "input ($1,$2): wanted function /$4/, got: $(grep -E ' in ' "$err" | head -1)"
}

# --- Benign: ordinary GIFs and near misses exit 0 -------------------------
printf '' | ./ngiflib-cov >/dev/null 2>"$err" || fail "empty input crashed"
ok 00 "$base"          # a valid GIF, indexed
ok 01 "$base"          # the same, true colour
ok 00 "$not_a_gif"     # not a GIF at all
ok 00 "$palette_idx3"  # index past the palette, but indexed: no colour lookup
ok 01 "$cap_1000x1000" # screen exactly at the cap (1,000,000 px): still decoded
ok 01 "$cap_1001x1000" # screen over the cap: skipped at once, not decoded

# Every committed sample decodes without a crash in both colour modes. (The
# first byte is the mode; replace it so neither mode is skipped.)
for f in samples/*.gif; do
  for mode in '\x00' '\x01'; do
    { printf "$mode"; tail -c +2 "$f"; } | ./ngiflib-cov >/dev/null 2>"$err" \
      || fail "sample $f crashed in mode $mode: $(cat "$err")"
  done
done

# --- Bug 1: CVE-2019-16346, deinterlacing write overflow (fix 37d939a) ----
crashes 00 "$cve_interlaced" 'heap-buffer-overflow' 'WritePixel|WritePixels'
crashes 01 "$cve_interlaced" 'heap-buffer-overflow' 'WritePixel|WritePixels'

# --- Bug 4: no length in memory mode, read overflow (fix 19913ae) ---------
crashes 00 "$base_no_trailer" 'heap-buffer-overflow' 'GetByte|GetByteStr'
crashes 00 "$header_only"     'heap-buffer-overflow' 'GetByte|GetByteStr'

# --- Bug 2: pixel index past the palette, true colour (fix 5bad360) -------
crashes 01 "$palette_idx3" 'heap-buffer-overflow' 'GifIndexToTrueColor'

# --- Bug 3: true colour with no palette at all (fix 0245fd4) --------------
crashes 01 "$no_palette" 'SEGV' 'GifIndexToTrueColor|FillGifBackGround'

echo "ngiflib-cov: ok"
