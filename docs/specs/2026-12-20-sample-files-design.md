<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Starting From Sample Files: Design

Date: 2026-12-20
Status: Approved
Builds on: [`2026-10-28-coverage-guided-fuzzer-design.md`](2026-10-28-coverage-guided-fuzzer-design.md),
[`2026-12-18-cjson-harness-design.md`](2026-12-18-cjson-harness-design.md) (Results)

Decisions marked **(Brody)** are Brody's; the rest are the designer's calls.

## Purpose

Guided mode starts from an empty input and changes a byte or two at a time.
It keeps a change only if new code runs, so it cannot build what has to be
right all at once. On cJSON, no seed ever produced a valid object with a key,
such as `{"a":1}`, so the key lookups were never tested. Let a run start from
a folder of valid inputs instead.

**Goals**
1. `--samples DIR` works for any target.
2. On cJSON, runs reach code they could not reach before, and go further than
   the samples do by themselves.

**Non-goals, for now (Brody: step by step, cJSON first):** edits that copy,
delete or overwrite blocks; mixing two inputs; a longer default `--max-len`;
reducing a large collection. ngiflib will need some of these. None of them
changes what is designed here.

**Anti-goals:** samples that lead to a known bug; any change to a run without
`--samples`.

## Approaches

| | How | Trade-off |
|---|---|---|
| **A (chosen, Brody)** | Run each sample once first; one that reaches a new edge joins the corpus | The rule every other input follows. Duplicates drop out and crashes are saved. One run per sample. |
| B | Put every sample in the corpus without running it | Simplest. Similar files get too much attention, and the code samples reach is credited to later runs. |
| C | A, but first work out the smallest set that covers the same | Best for hundreds of files; little use for ten. Can be added to A. |

## Design

**Reading the folder**
- Every file directly in `DIR`, whole, as one input. Subfolders and names
  that start with a dot are skipped.
- Shortest first, then by name, so the order is the same everywhere and the
  simplest sample gets the credit for shared code.
- These stop the program before the first run, with a message and nothing
  fuzzed: the folder cannot be read; it has no samples; a sample is longer
  than `--max-len` (the message names the file and the length it needs).
  Samples are never cut off, as half a file is rarely valid.
- `--samples` without `--guided` is a usage error, as for `--live`.

**Running them**
- Each sample is an ordinary run: it counts, it can crash or time out, and
  `--iterations`, `--duration`, Ctrl-C and "every edge covered" can stop the
  run in the middle of them. It uses no random numbers.
- A sample joins the corpus under the rule for any input: a new edge and no
  crash. The empty input stays in the corpus as well.

**Choosing what to change**
- Today half the changes are made to the newest corpus entry, as it is the
  latest step deeper. After loading, the newest is only the longest sample.
  So until an input made by the fuzzer joins the corpus, every entry is
  equally likely; from then on, today's rule applies.
- One run in ten is still a fresh random input.

**Telling the user**
- After the samples: `dumbfuzz: samples: 8 run, 6 kept`. Not with `--live`,
  where it would be drawn over.
- `summary.json` gets `"samples": {"dir": ..., "run": ..., "kept": ...}`, as a
  run can only be repeated with the same samples. Without `--samples` the key
  is left out.

**The cJSON samples**, in `targets/cjson/samples/`, one input per file. The
first byte is the harness's: `0` parses, `1` minifies.

| Input | For |
|---|---|
| `0{}` | an empty object |
| `0{"a":1}` | a key |
| `0{"a":{"b":2},"c":[]}` | nesting, several keys |
| `0[1,"b",[2]]` | an array |
| `0[true,false,null]` | the whole words |
| `0"text"` | a string |
| `0-12.5e3` | a number with every part |
| `1{ "a" : [1, 2] }` | minifying |

No sample has a backslash or a comment, which are what the known bugs are
about. Even so, some known bugs are now one or two edits away from a sample:
an unclosed string is a missing `"`. So finding them **with** samples proves
nothing, and the pass rules of the two earlier cJSON specs stay as they are,
without samples.

## Testing

| What | Test |
|---|---|
| Command line | `--samples DIR` is read; without `--guided` it is a usage error |
| Folder | Order by length, then name; subfolders and dot files skipped; each of the three errors, and nothing is run |
| Loop, with a fake target | Samples run first, in order. One with nothing new does not join. One that crashes is saved and does not join. `--iterations 3` with 5 samples runs 3. Entries are equally likely until the fuzzer's first find, and the newest gets half after it. |
| No samples | The same seed gives the same inputs as before |
| Output | The samples line; the `summary.json` key, present only with `--samples` |
| cJSON (`tests/cjson.rs`) | Every sample in the folder exits without a crash. Together they reach the three key lookups. |

## Success criteria

1. Seeds 1 to 5, `--guided --samples targets/cjson/samples --duration 99`:
   each covers more edges than the samples alone **and** more than the same
   seed did without them (201, 229, 211, 222 and 218).
2. Each reaches `cJSON_GetObjectItem`, `cJSON_HasObjectItem` and
   `cJSON_strcasecmp`.
3. Edges, functions reached and anything found are recorded in **Results**.
4. `scripts/test` passes locally and in CI.

## Results

Measured 2026-12-21, `--guided --samples targets/cjson/samples --duration 99`
on `cjson-cov`. **All five seeds pass:** each covers far more edges than the
samples alone and than the same seed without them, and reaches the three key
lookups.

| Seed | Edges of 569 | Without samples | Functions of 59 | Without | Runs/sec | Corpus |
|---|---|---|---|---|---|---|
| Samples alone (8 runs) | 203 | - | 30 | - | - | 9 |
| 1 | 335 | 201 | 31 | 26 | 519 | 71 |
| 2 | 333 | 229 | 31 | 25 | 535 | 68 |
| 3 | 338 | 211 | 31 | 23 | 509 | 74 |
| 4 | 331 | 222 | 31 | 25 | 501 | 71 |
| 5 | 339 | 218 | 31 | 23 | 518 | 70 |

- **Edges:** about 335 against about 215 without samples, 1.5 times as many.
  The samples alone reach 203, so most of the gain is the fuzzer's own work
  starting from them.
- **Functions:** 31 in every seed, which is all the harness can reach. The
  28 never reached are the ones that build or edit trees (a non-goal), plus
  `cJSON_InitHooks` and `cJSON_GetErrorPtr`, which the harness never calls.
  The one function seeds add to the samples' 30 is `parse_hex4`: they built
  `\u` escapes themselves. Inside functions they went much deeper: for
  example `parse_string` from 15% to 72% of its edges, and `parse_object`
  from 31% to 81%.
- **Speed** is unchanged, 501 to 535 runs/sec.
- **Bugs**, which do not count towards anything here (see the samples
  section above): every seed found the unclosed string and `parse_string`,
  and four the backslash in Minify. Four also stored the unclosed comment
  (`/*`) beside the string, so ISSUE-0011 works on real runs. `parse_string`
  came within 387 to 5,107 runs, against 4,631 to 29,060 without samples,
  which is expected, as a sample is an edit or two from it.
- Nothing else was found, and no sample crashed.
- **Next limit:** the code still not reached cannot be reached through this
  harness. Testing the rest of cJSON means reading the input as a list of
  calls, which the harness spec already named as a project of its own.
