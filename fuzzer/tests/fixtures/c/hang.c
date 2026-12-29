// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// Hangs when the first byte of stdin is 'H'; otherwise exits 0. Used to check
// that a timeout kills only that run and the forkserver keeps working.
#include <stdio.h>
#include <unistd.h>

int main(void) {
    if (getchar() == 'H')
        for (;;)
            pause();
    return 0;
}
