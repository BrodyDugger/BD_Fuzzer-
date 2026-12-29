// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// A shallow, frequent crash guarding a deep bug, for ISSUE-0013.
//
// The first byte picks one of 16 "rooms"; each room is its own branch, so a
// one-byte input is a non-crashing coverage foothold in its room. Adding a
// second byte floods the shallow crash from every room but the magic one
// ('F'). Only the magic room climbs a staircase (U, Z) to the deep crash
// (a fourth byte 'X'). So most corpus footholds are shallow-crash factories
// and just one lineage reaches the deep bug: uniform mutation wastes its
// budget on the dead-end rooms, while deprioritizing lineages that re-find
// the known shallow crash concentrates it on the magic room.
//
// shallow() and deep() are separate, non-inlined functions, so their crashes
// land at different source locations and triage keys them as different bugs.
#include <stdlib.h>
#include <unistd.h>

__attribute__((noinline)) static void shallow(void) {
    char *p = malloc(4);
    p[7] = 1; // heap-buffer-overflow in shallow
    free(p);
}

__attribute__((noinline)) static void deep(void) {
    char *p = malloc(4);
    p[9] = 1; // heap-buffer-overflow in deep (a different location)
    free(p);
}

static volatile int sink;

int main(void) {
    unsigned char in[64];
    int n = (int)read(0, in, sizeof in);
    unsigned room = ((n >= 1) ? in[0] : 0) & 15;

    // 16 rooms, each a distinct edge: a one-byte input is a foothold per room.
    switch (room) {
    case 0: sink = 0; break;
    case 1: sink = 1; break;
    case 2: sink = 2; break;
    case 3: sink = 3; break;
    case 4: sink = 4; break;
    case 5: sink = 5; break;
    case 6: sink = 6; break;
    case 7: sink = 7; break;
    case 8: sink = 8; break;
    case 9: sink = 9; break;
    case 10: sink = 10; break;
    case 11: sink = 11; break;
    case 12: sink = 12; break;
    case 13: sink = 13; break;
    case 14: sink = 14; break;
    case 15: sink = 15; break;
    }
    if (n < 2) return 0; // a one-byte input leaves cleanly: a room foothold

    // Every room but the magic one floods the shallow crash on a second byte.
    if (in[0] != 'F') shallow();
    // The magic room climbs a staircase, each step its own coverage edge.
    if (in[1] != 'U') shallow();
    if (n < 3 || in[2] != 'Z') shallow();
    // The deep bug: a fourth coordinated byte.
    if (n >= 4 && in[3] == 'X') deep();
    return 0;
}
