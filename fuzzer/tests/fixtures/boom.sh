#!/bin/sh
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
# Crashes only when the file named by $1 contains "boom". With no file
# argument grep fails quietly, so input sent on stdin never crashes it.
grep -q boom "$1" 2>/dev/null && kill -SEGV $$
exit 0
