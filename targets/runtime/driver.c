// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// The shared main for targets written as one standard function,
// LLVMFuzzerTestOneInput (the name libFuzzer and AFL++ use too). Reads all
// of stdin and hands it over once, in a heap buffer of exactly that size,
// so ASan sees an access even one byte outside the input.
//
// It knows nothing about the fuzzer: the forkserver is in cov_runtime.c and
// runs before main. Replay a saved crash with: ./target < crash-file
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size);

static void *must(void *p) {
    if (p == NULL) {
        fprintf(stderr, "driver: out of memory\n");
        exit(1);
    }
    return p;
}

// All of stdin, in a buffer that may be larger than `*size`.
static uint8_t *read_stdin(size_t *size) {
    size_t capacity = 4096, used = 0, got;
    uint8_t *buffer = must(malloc(capacity));
    while ((got = fread(buffer + used, 1, capacity - used, stdin)) > 0) {
        used += got;
        if (used == capacity) {
            capacity *= 2;
            buffer = must(realloc(buffer, capacity));
        }
    }
    *size = used;
    return buffer;
}

int main(void) {
    size_t size;
    uint8_t *buffer = read_stdin(&size);

    // ASan lets malloc(0) be read by one byte without a report, so an empty
    // input is the end of a 1-byte allocation instead.
    uint8_t *exact = must(malloc(size > 0 ? size : 1));
    memcpy(exact, buffer, size);
    free(buffer);
    const uint8_t *data = size > 0 ? exact : exact + 1;

    LLVMFuzzerTestOneInput(data, size);
    free(exact);
    return 0;
}
