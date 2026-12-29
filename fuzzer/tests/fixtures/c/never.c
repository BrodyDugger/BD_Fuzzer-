// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// One branch that random and mutated inputs effectively never reach (an
// 8-byte memcmp shows no progress to coverage), so a guided run on this
// only stops at --duration, --iterations, or Ctrl-C.
#include <stdio.h>
#include <string.h>

int main(void) {
    char buf[8];
    size_t n = fread(buf, 1, sizeof buf, stdin);
    if (n == 8 && memcmp(buf, "NEVERHIT", 8) == 0)
        puts("hit");
    return 0;
}
