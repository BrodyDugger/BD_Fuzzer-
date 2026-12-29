// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// Heap-buffer-overflow (an ASan report) when the first byte of stdin is 'X';
// otherwise exits 0. Used to check reports reach the right run.
#include <stdio.h>
#include <stdlib.h>

int main(void) {
    int c = getchar();
    char *buf = malloc(1);
    if (c == 'X')
        buf[1] = 'X'; /* BUG: one past the end */
    free(buf);
    return 0;
}
