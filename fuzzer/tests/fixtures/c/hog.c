// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// Grows resident memory in small steps until something kills it. Used to
// test the per-run memory limit on both run paths (ProcessTarget and
// ForkserverTarget): it has its own main, so run by hand it balloons and
// exits, and under the forkserver each forked child does the same.
//
// Every page is touched, so the growth is resident memory (RSS), not just
// address space, and it pauses between steps so the fuzzer can sample it
// and kill it before it gets far. dumbfuzz: memory-hog
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

int main(void) {
    enum { CHUNK = 8 * 1024 * 1024, CHUNKS = 32 }; // up to 256 MB
    for (int i = 0; i < CHUNKS; i++) {
        char *p = malloc(CHUNK);
        if (p == NULL)
            break;
        memset(p, 1, CHUNK);
        usleep(10 * 1000); // 10 ms: a window for the fuzzer to sample RSS
    }
    return 0;
}
