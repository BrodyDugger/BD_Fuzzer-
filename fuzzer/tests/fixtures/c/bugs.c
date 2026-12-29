// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// One bug of each kind, picked by the first byte of stdin, so that every
// form an ASan report takes can be checked. Any other byte exits 0.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int table[4];

static int recurse(volatile int n) {
    volatile char big[4096];
    big[0] = (char)n;
    return recurse(n + 1) + big[0];
}

// Inlined, so one address in the binary stands for two stack frames.
static inline __attribute__((always_inline)) void write_past(char *p) {
    p[9] = 1;
}

int main(void) {
    int c = getchar();
    volatile int four = 4;
    char local[8] = "";
    char *heap = malloc(8);
    switch (c) {
    case 'g': return table[four];                         // global
    case 's': return local[four + 4];                     // stack
    case 'u': free(heap); return heap[0];                 // use after free
    case 'd': free(heap); free(heap); return 0;           // double free
    case 'm': memcpy(heap, "0123456789", 8 + four); break; // inside ASan's memcpy
    case 'n': return *(volatile int *)0;                  // null pointer
    case 'r': return recurse(0);                          // stack overflow
    case 'i': write_past(heap); break;                    // in an inlined function
    }
    free(heap);
    return 0;
}
