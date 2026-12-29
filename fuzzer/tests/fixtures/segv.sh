#!/bin/sh
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
# Dies by SIGSEGV, like a target without a sanitizer that segfaults.
kill -SEGV $$
