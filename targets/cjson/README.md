<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# cJSON target

An old [cJSON](https://github.com/DaveGamble/cJSON) with known memory bugs,
to check that the fuzzer can find real ones.

- **Version:** commit `3a7bd6924a67c301b8811f521de6ed07c7cf0c3c`
  (2016-05-29). `vendor/` is unmodified; its license (MIT) is in
  `vendor/LICENSE`.
- **Known bugs**, all reads past the end of the input:
  - [CVE-2016-10749](https://nvd.nist.gov/vuln/detail/CVE-2016-10749), in
    `parse_string`: a string that ends in a backslash, such as `"\`. Fixed by
    the next commit, `94df772`.
  - In `cJSON_Minify`: a string that is never closed, such as `"`. It looks
    like [CVE-2019-11834](https://nvd.nist.gov/vuln/detail/CVE-2019-11834).
  - In `cJSON_Minify`: a comment that is never closed, such as `/*`. It looks
    like [CVE-2019-11835](https://nvd.nist.gov/vuln/detail/CVE-2019-11835).
  - In `cJSON_Minify`: a string that ends in a backslash, such as `"\`. Found
    by the fuzzer.
- **Do not use this copy for anything but fuzzing.**

## Inputs

The first byte picks what to call, and the rest is the text. An even byte
parses the text, then prints, copies and looks things up in the result; an
odd byte minifies it. By hand, use `0` and `1`: `0"\` is the bug in
`parse_string`, and `1"` is one in `cJSON_Minify`.

Crashes saved before 2026-12-20 have no such byte: put a `0` in front of one
to replay it.

## Samples

`samples/` holds small, ordinary JSON inputs for `--samples`, each with its
first byte: `{"a":1}`, `[true,false,null]`, a string, a number, and so on.
They let a run start past what it cannot build a byte at a time, such as a
whole object with a key.

None has a backslash or a comment, but some known bugs are still an edit or
two from a sample: an unclosed string is one missing `"`. So a known bug
found with samples proves nothing; the pass rules are for runs without them.

`make` builds `cjson-cov`; `./test.sh` checks it without the fuzzer.
