---
id: ISSUE-0001
title: clang -fsanitize=address fails to link; ASan runtime not installed
status: closed          # open | in-progress | closed
opened: 2026-10-07
closed: 2026-10-14
related: docs/plans/2026-10-05-starting_plans.md (Task 1)
---
<!--
SPDX-FileCopyrightText: 2026 Brody Dugger
SPDX-License-Identifier: MIT
-->

## Problem

Building the toy target (`targets/toy/test.sh` → `make toy`) fails at link:

```
ld.bfd: cannot find /usr/lib/llvm-21/lib/clang/21/lib/x86_64-pc-linux-gnu/libclang_rt.asan_static.a
ld.bfd: cannot find .../libclang_rt.asan.a
```

Cause: Ubuntu ships clang's sanitizer runtimes (compiler-rt) in a separate
package, `libclang-rt-21-dev`, which the Dockerfile does not install. The
directory `/usr/lib/llvm-21/lib/clang/21/lib/` does not exist at all.

## Done when

- [x] `sudo apt-get install libclang-rt-dev` makes `targets/toy/test.sh` link
      (confirms the cause)
- [x] `libclang-rt-dev` is provisioned in the build environment, and with it
      `targets/toy/test.sh` passes with no manual install

## Resolution

Provisioned `libclang-rt-dev` in the build environment. It always pulls in the
compiler-rt that matches the installed `clang`. With it installed, deleting
`targets/toy/toy` and running `scripts/test` rebuilds the toy with ASan and
passes (toy target: ok, 9 cargo tests). The runtime now lives at
`/usr/lib/llvm-21/lib/clang/21/lib/linux/`.
