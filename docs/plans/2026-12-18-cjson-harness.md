<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# A Wider cJSON Harness Plan


**Goal:** the input reaches `cJSON_Minify`, every way of printing,
`cJSON_Duplicate` and the lookups, and the old overflow is still found.

**Spec:** [`2026-12-18-cjson-harness-design.md`](../specs/2026-12-18-cjson-harness-design.md)

## Constraints

- `fuzzer/src/`, `targets/runtime/` and `targets/cjson/vendor/` do not change.
  One exception, added 2026-12-20: ISSUE-0010, cheaper repeated crashes.
- First byte even: parse. Odd: minify. The rest is the text, in a heap copy
  of exactly its length plus a NUL. Empty input: return.
- No dictionary, starting input or narrowed alphabet to help the search.
- Every test is in `fuzzer/tests/`, or in the target's own `test.sh`.

---

### 1. The harness

**Files:** `targets/cjson/{harness.c,test.sh,README.md}`,
`fuzzer/tests/cjson.rs`.

- [x] Tests (`test.sh`). Exit 0: the empty input, `0`, `1`, today's harmless
  inputs each with `0` in front, `0[1,"a",{"b":null}]`, `1{"a": [1, 2]}`,
  `1/* closed */ 1`, `1// to the end`. `heap-buffer-overflow`: `0"\` in
  `parse_string`; `1"` and `1/*` in `cJSON_Minify`. **This confirms the two
  Minify bugs. If either does not crash, stop and correct the spec.**
- [x] Test (`tests/cjson.rs`): `the_input_reaches_each_function`: running
  `0{"a":[1,"b"],"c":null}` and `1[1]` reaches every one of
  `cJSON_PrintUnformatted`, `cJSON_PrintBuffered`, `ensure`, `update`,
  `pow2gt`, `cJSON_Duplicate`, `cJSON_GetArraySize`, `cJSON_GetArrayItem`,
  `cJSON_GetObjectItem`, `cJSON_HasObjectItem`, `cJSON_strcasecmp`,
  `cJSON_Minify`.
- [x] `guided_finds_the_cjson_overflow`: a stored input may now crash in
  `parse_string` or `cJSON_Minify`. Task 2 makes it require both.
- [x] `harness.c`: `LLVMFuzzerTestOneInput` picks by `data[0] & 1`, copies
  the rest, and calls `static void parse(const char *text)` or
  `cJSON_Minify`. `parse` makes the calls listed in the spec; prebuffer 1.
- [x] `README.md`: the first byte, the two Minify bugs, and that crashes
  saved before this need a `0` in front.
- [x] Check: `scripts/test`.

### 2. The pass rule, and the end-to-end test

- [x] By hand (Brody): `--guided --duration 99` with seeds 1 to 5, each into
  its own `--out`. **Each must find a heap-buffer-overflow in `parse_string`
  and one in `cJSON_Minify`.** If one does not: diagnose, improve the fuzzer
  in general, and run all five again.
- [x] `guided_finds_the_cjson_overflow` becomes
  `guided_finds_both_cjson_overflows`: crashes in both functions are stored,
  and both rows of the report's table carry the bug. `--iterations` is about
  twice what the seed needed to find both; use the quickest of the five
  seeds, to keep CI short.
- [x] Spec **Results**: runs and seconds to each bug, speed, edges,
  functions reached, which Minify bugs, anything else found.
- [x] `TODO.md` updated. Check: `scripts/test`.

## Review Focus

1. **The easy Minify crashes hiding the old bug** (Task 2, all five seeds).
2. **A call that is never really made**, so its function stays at 0
   (Task 1, `the_input_reaches_each_function`).
3. **An input of only the first byte**, which leaves an empty text
   (Task 1, `0` and `1`).
4. **Arrays, whose items have no key**, in the key lookups (Task 1,
   `0[1,"a",{"b":null}]`).
5. **A crash in the harness itself**, reported as if it were cJSON's
   (Task 2, every stored input must crash in one of the two functions).

## Done when

- [x] `scripts/test` passes locally and in CI (2026-12-20).
- [x] Seeds 1 to 5 each find both within 99 s.
- [x] **Results** are filled in.
