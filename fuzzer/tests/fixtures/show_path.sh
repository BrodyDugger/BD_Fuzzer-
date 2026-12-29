#!/bin/sh
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
# Prints its first argument to stderr, then crashes, so the test can read
# the argument back out of the crash report.
echo "path=$1" >&2
kill -SEGV $$
