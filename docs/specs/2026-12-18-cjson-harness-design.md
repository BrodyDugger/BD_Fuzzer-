<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# A Wider cJSON Harness: Design

Date: 2026-12-18
Status: Approved
Builds on: [`2026-12-18-cjson-target-design.md`](2026-12-18-cjson-target-design.md)

Decisions marked **(Brody)** are Brody's; the rest are the designer's calls.

## Purpose

The harness only parses and prints, so 40 of cJSON's 59 functions can never
run and no bug in them can be found. Let the input reach more of the library.

**Goals**
1. The input reaches `cJSON_Minify`, the other ways of printing,
   `cJSON_Duplicate` and the lookups: about 31 of 59 functions, by count.
2. The fuzzer still finds CVE-2016-10749, and also finds the overflows in
   `cJSON_Minify`.

**Non-goals:** building and editing trees (`cJSON_Create...`, add, insert,
detach, replace). The input would not decide what they do, so calling them
raises the coverage number without testing anything. Doing it properly means
reading the input as a list of calls: a project of its own.

**Anti-goals:** any change to the fuzzer or the shared driver; steering the
run toward a known bug; edited `vendor/` files.

## What is known about `cJSON_Minify`

From reading the code; **confirming both by hand is the first step**.

| Text | What happens | Looks like |
|---|---|---|
| `"` (never closed) | copies the final NUL and reads on past it | CVE-2019-11834 |
| `/*` (never closed) | skips 2 bytes forward from the final NUL | CVE-2019-11835 |

A crashing input never joins the corpus. If Minify ran on every input, `"`
would crash and could no longer lead the fuzzer to `"\`.

## Approaches

| | How | Trade-off |
|---|---|---|
| A | One harness that calls everything on every input | Simplest; the easy Minify crashes get in the way of the rest. |
| B | Two harnesses and two binaries | Neither blocks the other, saved crashes are plain text; a second file and a second run. |
| **C (chosen, Brody)** | One harness; the first input byte picks what to call | One binary and one run cover everything. Crash files carry one extra byte, and the runs are shared between the two. |

## Design

All in `targets/cjson/harness.c`.

- **The first byte picks; the rest is the text.** An even byte parses, an odd
  byte minifies, so a random byte picks each half the time. Written by hand,
  that is `0` and `1`: `0"\` is the old overflow, `1"` a Minify one.
- The text is copied to a heap string of exactly its length plus a NUL, as
  now, so ASan sees a read one byte past it.
- **Empty input:** nothing to pick with, so return.
- **Parse (even):** `cJSON_Parse`. If it succeeds:
  1. `cJSON_Print`, `cJSON_PrintUnformatted`, and `cJSON_PrintBuffered`
     formatted and unformatted, starting from a 1-byte buffer so that it has
     to grow;
  2. `cJSON_Duplicate` (with children), then delete the copy;
  3. for an array or object, `cJSON_GetArraySize` and `cJSON_GetArrayItem`
     for each index; for an object, also `cJSON_GetObjectItem` and
     `cJSON_HasObjectItem` with each of its own keys.
- **Minify (odd):** `cJSON_Minify` on the text, nothing else.

**Crash files change.** An input saved by an earlier run no longer replays
the same way: put a `0` in front of it. The target's README says so.

## Testing

| What | Test |
|---|---|
| Target (`test.sh`) | The inputs there today, with `0` in front, behave as before. `0"\` overflows in `parse_string`; `1"` and `1/*` overflow in `cJSON_Minify`. The empty input, `0`, `1`, valid JSON in both halves, and a closed comment exit 0. |
| End to end (`tests/cjson.rs`) | Guided seed 1 finds an overflow in `parse_string` **and** one in `cJSON_Minify`. Every stored input crashes again in one of the two. The run limit is set again from measurement. |

## Success criteria

1. Seeds 1 to 5, `--guided --duration 99` **(Brody)**: each finds the
   overflow in `parse_string` and at least one in `cJSON_Minify`. Longer than
   the old 60 s, because about half the runs now go to Minify. If a seed fails, the fuzzer
   is improved, not the rule loosened.
2. Functions reached, and which of the two Minify bugs each seed finds, are
   recorded in **Results**.
3. `fuzzer/src/` and `targets/runtime/` are unchanged, except for ISSUE-0010
   **(Brody, 2026-12-20)**: the many Minify crashes made runs half as fast,
   so repeated crashes are now cheap, for any target. `scripts/test` passes
   locally and in CI.

Any other crash is a real result: it is looked up and recorded.

## Results

Measured 2026-12-20, `--guided --duration 99` on `cjson-cov`, after
ISSUE-0010. **All five seeds found an overflow in both functions**, so the
pass rule is met. The run each crash place was first hit on:

| Seed | Minify, line 742 | Minify, line 750 | `parse_string` | About, in seconds | Runs/sec | Edges of 569 | Functions of 59 |
|---|---|---|---|---|---|---|---|
| 1 | 137 | - | 29,060 | 55 | 528 | 201 | 26 |
| 2 | 149 | - | 28,339 | 53 | 535 | 229 | 25 |
| 3 | 290 | 9,049 | 19,705 | 36 | 545 | 211 | 23 |
| 4 | 4 | 39,482 | 4,631 | 9 | 526 | 222 | 25 |
| 5 | 163 | 7,774 | 4,665 | 9 | 497 | 218 | 23 |

Seconds are to `parse_string`, always the later of the two functions: its run
divided by the average speed.

- **Which Minify bugs:** every seed stored an unclosed string (`"`). The
  unclosed comment (`/*`) cannot be told from it: both crash at the same
  address, line 742, so they count as one bug and one input is kept
  (ISSUE-0011, since fixed). Whether any seed hit it is not known.
- **A third crash place, not predicted:** `"\` in Minify reads past the end
  at line 750 instead. Seeds 3, 4 and 5 found it; it is now in `test.sh`.
- Nothing else was found, and no crash was in the harness.
- **Functions:** 23 to 26 reached, against 17 or 18 before, and short of the
  31 the harness allows. No seed reached the key lookups
  (`cJSON_GetObjectItem`, `cJSON_HasObjectItem`, `cJSON_strcasecmp`), which
  need a whole valid object with a key, such as `{"a":1}`. Sample files or
  structure-aware mutation should help.
- Seeds 1 and 2 needed over half the time limit. Without ISSUE-0010, at about
  half the speed, they would probably have missed `parse_string`.
