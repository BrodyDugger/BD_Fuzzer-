// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// Reads exactly its input, and prints "<size> <sum of the bytes>".
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>

int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {
    unsigned long long sum = 0;
    for (size_t i = 0; i < size; i++)
        sum += data[i];
    printf("%zu %llu\n", size, sum);
    return 0;
}
