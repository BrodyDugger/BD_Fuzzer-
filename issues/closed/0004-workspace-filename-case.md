---
id: ISSUE-0004
title: Workspace is on a case-insensitive Windows drive; MakeFile could not be renamed
status: closed          # open | in-progress | closed
opened: 2026-10-29
closed: 2026-10-29
related: docs/plans/2026-10-28-coverage-guided-fuzzer.md (Task 2)
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

`fuzzer/tests/fixtures/c/Makefile` was created as `MakeFile`. GNU make only
looks for `GNUmakefile`, `makefile`, and `Makefile`, and it compares names
exactly, so every test in `tests/coverage.rs` failed with
`make: *** No targets specified and no makefile found.`

`mv MakeFile Makefile` did nothing: `mv: 'MakeFile' and 'Makefile' are the
same file`. The repository is mounted from the Windows `C:` drive
(`mount` shows `C:\ on /home/user/dumbfuzz type 9p ... drvfs`),
which ignores case. CI's checkout on Linux would not; there the
`.gitignore` rule `!fuzzer/tests/fixtures/c/Makefile` would also not match
`MakeFile`, so the file would not be committed at all.

## Done when

- [x] Renamed in two steps (`MakeFile` → `tmp-makefile` → `Makefile`);
      `ls` shows `Makefile`
- [x] `tests/coverage.rs` builds its fixtures (red step as planned)
- [x] `git ls-files fuzzer/tests/fixtures/c` shows `Makefile` after commit

## Resolution

Renamed in two steps through a temporary name, which the case-insensitive
drive treats as real renames. Committed in 13831d9; `git ls-files` lists
`fuzzer/tests/fixtures/c/Makefile`. Lesson for this workspace: a rename
that only changes case needs a temporary name in between, and a file name
that differs only in case from what a tool expects will look fine in
`ls` here but fail on Linux and in CI.
