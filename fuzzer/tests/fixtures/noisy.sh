#!/bin/sh
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
# Writes 200 KB to stderr, more than a pipe holds, then exits normally.
head -c 200000 /dev/zero >&2
