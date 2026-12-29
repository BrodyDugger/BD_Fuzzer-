#!/usr/bin/env bash
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
# Checks, without the fuzzer, that this old cJSON still has its known bugs
# (CVE-2016-10749, and two overflows in cJSON_Minify) and that ordinary input
# and near misses do not crash it. The first byte of an input picks what is
# called: 0 parses the rest, 1 minifies it.
# Run from anywhere.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
make -s all

# As the fuzzer runs it: a leak is not a crash.
export ASAN_OPTIONS=detect_leaks=0

err=$(mktemp)
trap 'rm -f "$err"' EXIT
fail() { echo "FAIL: cjson-cov: $*" >&2; exit 1; }

for input in '' '0' '1' \
  '0{"a":[1,true,null]}' '0"' '0\' '0"a"' '0"\""' '0[1,"a",{"b":null}]' \
  '1{"a": [1, 2]}' '1/* closed */ 1' '1// to the end'; do
  printf '%s' "$input" | ./cjson-cov 2>"$err" \
    || fail "benign input '$input' crashed: $(cat "$err")"
done

# overflows INPUT FUNCTION: the input must read past the end in the function.
overflows() {
  if printf '%s' "$1" | ./cjson-cov 2>"$err"; then fail "input '$1' did not crash"; fi
  grep -q 'heap-buffer-overflow' "$err" || fail "'$1': not a heap-buffer-overflow: $(cat "$err")"
  grep -q "#0 .* in $2 " "$err" || fail "'$1': not in $2: $(cat "$err")"
}

overflows '0"\' parse_string  # a string whose last byte is a backslash
overflows '1"' cJSON_Minify   # a string that is never closed
overflows '1/*' cJSON_Minify  # a comment that is never closed
overflows '1"\' cJSON_Minify  # a string whose last byte is a backslash

echo "cjson target: ok"
