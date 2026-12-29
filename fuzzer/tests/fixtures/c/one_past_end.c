// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// Reads the byte just past its input. ASan must report it at every size.
#include <stddef.h>
#include <stdint.h>

int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {
    volatile uint8_t past = data[size];
    (void)past;
    return 0;
}
