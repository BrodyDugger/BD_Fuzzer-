#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
# Checks, without the fuzzer, that this *current* cJSON (v1.7.19) decodes
# ordinary input cleanly AND that the old target's four known bugs are gone:
# the four triggers that crashed the old cJSON now run clean here. There is no
# planted bug to rediscover — this is the robustness baseline's sanity net.
# The first byte of an input picks what is called: 0 parses the rest, 1
# minifies it.
# Run from anywhere.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
make -s all

# As the fuzzer runs it: a leak is not a crash.
export ASAN_OPTIONS=detect_leaks=0

err=$(mktemp)
trap 'rm -f "$err"' EXIT
fail() { echo "FAIL: cjson-current-cov: $*" >&2; exit 1; }

# runs_clean INPUT: the input must not crash.
runs_clean() {
  printf '%s' "$1" | ./cjson-current-cov 2>"$err" \
    || fail "input '$1' crashed: $(cat "$err")"
}

# Ordinary input and near misses.
for input in '' '0' '1' \
  '0{"a":[1,true,null]}' '0"' '0\' '0"a"' '0"\""' '0[1,"a",{"b":null}]' \
  '1{"a": [1, 2]}' '1/* closed */ 1' '1// to the end'; do
  runs_clean "$input"
done

# Every sample seed decodes clean in both modes.
for s in samples/*; do
  rest=$(tail -c +2 "$s")
  runs_clean "0$rest"
  runs_clean "1$rest"
done

# The old cJSON (targets/cjson) crashed on each of these; current cJSON has
# them all fixed, so each must now run clean. If any starts crashing again,
# this fails loudly — that would be a real finding, not an expected baseline.
runs_clean '0"\'   # was CVE-2016-10749 in parse_string (string ending in backslash)
runs_clean '1"'    # was an overflow in cJSON_Minify (unclosed string)
runs_clean '1/*'   # was an overflow in cJSON_Minify (unclosed comment)
runs_clean '1"\'   # was an overflow in cJSON_Minify (string ending in backslash)

echo "cjson-current-cov: ok"
