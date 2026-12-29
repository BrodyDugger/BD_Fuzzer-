// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//
// Feeds one input to ngiflib. The first byte picks the colour mode: even
// decodes as indexed, odd as true colour (24-bit). The rest is the GIF,
// read straight from memory, not copied. By hand: 0<gif> or 1<gif>, e.g.
//   printf '0' | cat - some.gif | ./ngiflib-current-cov
// The shared main is ../runtime/driver.c.
//
// A screen bigger than CAP_PIXELS is skipped before decoding: in true
// colour ngiflib allocates and fills 4 x width x height bytes, which two
// byte edits can push to gigabytes and get the run killed. The cap skips
// the input whole; it never pads or copies it, so ASan still sees every
// access ngiflib makes. A GIF too short to carry a screen size is never
// capped, so a short-read overrun stays reachable.
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#include "vendor/ngiflib.h"

#define CAP_PIXELS 1000000u

int LLVMFuzzerTestOneInput(const uint8_t *data, size_t size) {
    if (size == 0)
        return 0;

    const uint8_t *gif = data + 1;
    size_t gif_size = size - 1;

    // The logical screen width and height are bytes 6..9 of the GIF,
    // little-endian (after the 6-byte signature). Only cap when they are
    // actually present; a shorter input must still reach GetByte.
    if (gif_size >= 10) {
        unsigned width = (unsigned)gif[6] | ((unsigned)gif[7] << 8);
        unsigned height = (unsigned)gif[8] | ((unsigned)gif[9] << 8);
        if ((uint64_t)width * height > CAP_PIXELS)
            return 0;
    }

    // GifDestroy frees the struct itself, so it cannot live on the stack.
    struct ngiflib_gif *g = calloc(1, sizeof *g);
    if (g == NULL)
        return 0;

    g->mode = NGIFLIB_MODE_FROM_MEM | ((data[0] & 1) ? NGIFLIB_MODE_TRUE_COLOR
                                                      : NGIFLIB_MODE_INDEXED);
    // Current ngiflib tracks how many bytes are left (g->input.buffer.count),
    // so memory mode no longer reads past the end — the old no-length overrun
    // (the old target's "bug 4") is fixed here. We must give it the length.
    g->input.buffer.bytes = gif;
    g->input.buffer.count = gif_size;

    // 1 = one image decoded, call again; 0 = end; negative = error.
    while (LoadGif(g) == 1)
        ;
    GifDestroy(g);
    return 0;
}
