// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// One branch, on the first byte: "A" or anything else. dumbfuzz: branch-tree
#include <stdio.h>

int main(void) {
    int c = getchar();
    if (c == 'A')
        puts("took A");
    else
        puts("took other");
    return 0;
}
