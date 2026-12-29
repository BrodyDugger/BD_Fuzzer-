// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// Reads the file named by argv[1] (the fuzzer's @@) and aborts if it starts
// with "boom"; otherwise exits 0.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

int main(int argc, char **argv) {
    char buf[4] = {0};
    FILE *f = argc > 1 ? fopen(argv[1], "rb") : NULL;
    if (f == NULL)
        return 2;
    size_t n = fread(buf, 1, sizeof buf, f);
    fclose(f);
    if (n == 4 && memcmp(buf, "boom", 4) == 0)
        abort();
    return 0;
}
