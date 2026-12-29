#!/bin/sh
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
# Prints an ASan-style report and exits 1, which is ASan's default exit code.
echo "==1==ERROR: AddressSanitizer: heap-buffer-overflow (fake)" >&2
exit 1
