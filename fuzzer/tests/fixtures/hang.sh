#!/bin/sh
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
# Never finishes. exec, so killing this process kills the sleep: a leftover
# child would keep stderr open and the fuzzer would wait for it.
exec sleep 30
