<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->
# Issues

This project tracks its issues here instead of in the GitHub issue tracker.
Each issue is one Markdown file. The folder it sits in shows its state.

```
issues/
  open/     issues not finished yet (status: open or in-progress)
  closed/   issues that are done
```

## Opening an issue

1. Take the next number (see the index below). Numbers are never reused.
2. Copy `TEMPLATE.md` to `open/NNNN-short-slug.md`, for example
   `open/0001-login-form-validation.md`.
3. Fill in the front matter, `Problem`, and `Done when`.
4. Add a row to the index and commit.

## Closing an issue

1. Make sure every box under `Done when` is checked and `scripts/test` passes.
2. Fill in `Resolution`: what changed, and which test proves it.
3. Set `status: closed` and `closed: YYYY-MM-DD`.
4. Run `git mv issues/open/NNNN-… issues/closed/` and update the index.
5. Commit this together with the fix, and put the ID in the message:
   `Fix empty password check (ISSUE-0001)`.

Refer to issues as `ISSUE-NNNN`, never `#N`. GitHub turns `#N` into a link
to a GitHub issue that doesn't exist.

## Index

| ID | Title | Status |
|---|---|---|
| [ISSUE-0001](closed/0001-asan-runtime-missing.md) | ASan runtime not installed; toy target fails to link | closed |
| [ISSUE-0002](closed/0002-test-sh-not-executable-in-git.md) | CI fails; test.sh committed without executable bit | closed |
| [ISSUE-0003](closed/0003-asan-startup-limits-runs-per-sec.md) | ASan startup limits the toy to ~27 runs/sec | closed |
| [ISSUE-0004](closed/0004-workspace-filename-case.md) | Case-insensitive workspace; MakeFile could not be renamed | closed |
| [ISSUE-0005](closed/0005-forkserver-startup-uses-run-timeout.md) | Forkserver startup waits only the per-run timeout | closed |
| [ISSUE-0006](closed/0006-guided-never-finds-crashes-on-toy.md) | Guided mode finds no crashes on toy-cov; never covers every edge | closed |
| [ISSUE-0007](closed/0007-unique-crashes-counts-only-new-files.md) | "unique crash inputs" reads 0 when re-running into the same out/ | closed |
| [ISSUE-0008](closed/0008-ci-has-no-llvm-symbolizer.md) | CI has no llvm-symbolizer; three report tests fail | closed |
| [ISSUE-0009](closed/0009-report-edge-totals-disagree.md) | The report's edge totals disagree on real targets | closed |
| [ISSUE-0010](closed/0010-every-crash-pays-for-symbolizing.md) | Every crash pays ~0.2 s for symbolizing its report | closed |
| [ISSUE-0011](closed/0011-different-bugs-on-one-line-count-as-one.md) | Different bugs that crash at the same place count as one | closed |
| [ISSUE-0012](open/0012-no-memory-limit-per-run.md) | The fuzzer limits each run's time but not its memory | open |
| [ISSUE-0013](open/0013-shallow-crash-starves-deep-bugs.md) | A shallow, frequent crash starves deeper bugs for some seeds | open |
