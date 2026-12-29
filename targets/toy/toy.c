// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// A deliberately buggy target for the fuzzer. Reads all of stdin, then
// hands the bytes to parse(). Two planted bugs:
//   easy: first byte 'B' and more than 8 bytes -> heap-buffer-overflow.
//         A random input of up to 64 bytes hits it about 1 time in 300.
//   hard: input starts with "FUZZ"             -> heap-use-after-free.
//         About 1 in 4 billion for random inputs. Each correct byte is its
//         own nested if, so coverage feedback can see the progress.
//
// dumbfuzz: branch-tree (the report draws this file as a tree, so every branch
// is an `if` on its own line, and nesting is shown by 4-space indentation).
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define MAX_INPUT (1 << 20)

static void parse(const uint8_t *data, size_t len) {
    if (len >= 1 && data[0] == 'B') {
        char *buf = malloc(8);
        if (len > 8)
            memcpy(buf, data, len); /* BUG: overflows the 8-byte buffer */
        free(buf);
    }
    if (len >= 1 && data[0] == 'F')
        if (len >= 2 && data[1] == 'U')
            if (len >= 3 && data[2] == 'Z')
                if (len >= 4 && data[3] == 'Z') {
                    char *p = malloc(4);
                    free(p);
                    p[0] = 'X'; /* BUG: use after free */
                }
}

int main(void) {
    static uint8_t data[MAX_INPUT];
    size_t len = fread(data, 1, sizeof data, stdin);
    parse(data, len);
    return 0;
}
