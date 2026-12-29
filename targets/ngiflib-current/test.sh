#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
# Checks, without the fuzzer, that the CURRENT ngiflib decodes ordinary GIFs
# and near misses cleanly, honours the screen-size cap, and — the point of a
# baseline — no longer crashes on the old target's known-bug triggers (bugs
# 1-4 are fixed upstream by now). The first input byte picks the colour mode:
# even (00) indexed, odd (01) true colour; the rest is the GIF. There is no
# planted bug here, so unlike ../ngiflib/test.sh this asserts no crash.
# Run from anywhere.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
make -s all

# As the fuzzer runs it: a leak is not a crash.
export ASAN_OPTIONS=detect_leaks=0

err=$(mktemp)
trap 'rm -f "$err"' EXIT
fail() { echo "FAIL: ngiflib-current-cov: $*" >&2; exit 1; }

# Bytes from a hex string of the mode byte followed by the GIF.
emit() { # MODE_HEX GIF_HEX
  local all="$1$2" out=""
  while [ -n "$all" ]; do out="$out\\x${all:0:2}"; all=${all:2}; done
  printf '%b' "$out"
}

# The GIFs, as hex (same fixtures as the old target; see ../ngiflib/README.md).
base=47494638396102000800800000000000ffffff2c0000000002000800000205440c4fb300003b
not_a_gif=68656c6c6f21
cap_1000x1000=474946383961e803e803800000000000ffffff2c0000000002000800000205440c4fb300003b
cap_1001x1000=474946383961e903e803800000000000ffffff2c0000000002000800000205440c4fb300003b
# The old target's known-bug triggers: all fixed in the current version.
cve_interlaced=47494638396102000200800000000000ffffff2c000000000200020040020344ac00003b
base_no_trailer=47494638396102000800800000000000ffffff2c0000000002000800000205440c4fb3
header_only=474946383961
palette_idx3=47494638396102000200800000000000ffffff2c00000000020002000002039ca700003b
no_palette=474946383961020002000000002c000000000200020000020344ac00003b

# ok MODE_HEX GIF_HEX: the input must decode without a crash (exit 0).
ok() {
  emit "$1" "$2" | ./ngiflib-current-cov >/dev/null 2>"$err" \
    || fail "input ($1,$2) crashed: $(cat "$err")"
}

# --- Benign: ordinary GIFs and near misses exit 0 -------------------------
printf '' | ./ngiflib-current-cov >/dev/null 2>"$err" || fail "empty input crashed"
ok 00 "$base"          # a valid GIF, indexed
ok 01 "$base"          # the same, true colour
ok 00 "$not_a_gif"     # not a GIF at all
ok 01 "$cap_1000x1000" # screen exactly at the cap (1,000,000 px): still decoded
ok 01 "$cap_1001x1000" # screen over the cap: skipped at once, not decoded

# Every committed sample decodes without a crash in both colour modes. (The
# first byte is the mode; replace it so neither mode is skipped.)
for f in samples/*.gif; do
  for mode in '\x00' '\x01'; do
    { printf "$mode"; tail -c +2 "$f"; } | ./ngiflib-current-cov >/dev/null 2>"$err" \
      || fail "sample $f crashed in mode $mode: $(cat "$err")"
  done
done

# --- The old target's known bugs are fixed here: each now exits 0 ---------
ok 00 "$cve_interlaced" # old bug 1 (CVE-2019-16346, deinterlacing WRITE)
ok 01 "$cve_interlaced"
ok 00 "$base_no_trailer" # old bug 4 (no-length READ overrun; now length-tracked)
ok 00 "$header_only"     # old bug 4
ok 01 "$palette_idx3"    # old bug 2 (palette index READ overflow)
ok 01 "$no_palette"      # old bug 3 (true colour, no palette: SEGV)

echo "ngiflib-current-cov: ok"
