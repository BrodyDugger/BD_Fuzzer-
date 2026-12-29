#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
# Checks that the toy target's planted bugs are present and that ordinary
# input does not trip them, in both builds: toy (ASan) and toy-cov (ASan +
# coverage runtime). Run from anywhere.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
make -s all

err=$(mktemp)
trap 'rm -f "$err"' EXIT
fail() { echo "FAIL: $*" >&2; exit 1; }

# $1 = binary, $2 = input, $3 = text the ASan report must contain
expect_report() {
  if printf '%s' "$2" | "$1" 2>"$err"; then fail "$1: input '$2' did not crash"; fi
  grep -q "$3" "$err" || fail "$1: input '$2': report lacks '$3'"
}

for bin in ./toy ./toy-cov; do
  # Benign inputs exit 0. "BBBBBBBB" is exactly 8 bytes: the edge of the easy bug.
  # "F" through "FUZY", "FXZZ", and "UZZ" are near misses for the hard bug:
  # each nested check must need its own byte, in its own position.
  for input in "" "hello" "B" "BBBBBBBB" "F" "FU" "FUZ" "FUZY" "FXZZ" "UZZ"; do
    printf '%s' "$input" | "$bin" 2>"$err" \
      || fail "$bin: benign input '$input' crashed: $(cat "$err")"
  done

  expect_report "$bin" "BBBBBBBBB" "heap-buffer-overflow"
  expect_report "$bin" "FUZZ" "heap-use-after-free"
done

echo "toy target: ok"
