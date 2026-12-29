---
id: ISSUE-0002
title: CI fails; targets/toy/test.sh committed without the executable bit
status: closed          # open | in-progress | closed
opened: 2026-10-08
closed: 2026-10-21
related: scripts/test, .github/workflows/test.yml
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

`scripts/test` passes locally but the CI run for b740a9f fails.

`git ls-files -s targets/toy/test.sh` shows mode `100644` (not executable),
while `scripts/test` is `100755`. This repository has `core.fileMode=false`
in `.git/config`, so git ignored the local `chmod +x`. On CI's fresh
checkout `test.sh` is not executable, and `scripts/test` stops with
`Permission denied` (exit 126).

Turning `core.fileMode` on is not the fix: this checkout's files report
inconsistent modes, and it shows spurious mode changes on unrelated files.

## Done when

- [ ] The CI log for b740a9f shows `Permission denied` on `targets/toy/test.sh`
      (confirms the cause)
- [x] `git update-index --chmod=+x targets/toy/test.sh`; `git ls-files -s`
      shows `100755`
- [x] CI passes on the next push
- [x] Task 3's fixture scripts get the same treatment when they are added

## Resolution

Marked `test.sh` executable in the index with
`git update-index --chmod=+x` (b27fabb); Task 3 and Task 4's fixture scripts
were added the same way and show `100755`. CI is green for 981bd20 (Task 4).
The first box was not checked: nobody read the failed b740a9f log, so
`Permission denied` as the cause is inferred from the file mode, not seen.
