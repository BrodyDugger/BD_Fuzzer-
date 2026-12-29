#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Brody Dugger
# SPDX-License-Identifier: MIT
#
# Writes the tiny GIF samples in samples/ for `dumbfuzz --samples`. Each file
# is one mode byte (even = indexed, odd = true colour: the harness reads it)
# followed by a small, valid GIF built here byte by byte. Re-running gives
# identical files.
#
# This is the current-ngiflib target: there is no planted bug to stay away
# from, so these are simply valid, clean coverage seeds. Each is not
# interlaced, has a screen at least 8 rows tall, every image starting at row
# 0, ends with the GIF trailer (so it does not read past its end), and is at
# most 64 bytes including the mode byte. This script checks all of that before
# writing. (The byte output is identical to the old ../ngiflib target's.)
import os
import struct

MAX_LEN = 64
MIN_SCREEN_ROWS = 8


def lzw(pixels, min_code_size):
    """GIF LZW: the pixel indices as a stream of codes, LSB-first bytes."""
    clear = 1 << min_code_size
    end = clear + 1
    size = min_code_size + 1
    table = {(i,): i for i in range(clear)}
    nxt = clear + 2
    bits = []

    def emit(code, n):
        for i in range(n):
            bits.append((code >> i) & 1)

    emit(clear, size)
    w = ()
    for p in pixels:
        wp = w + (p,)
        if wp in table:
            w = wp
        else:
            emit(table[w], size)
            table[wp] = nxt
            nxt += 1
            # Grow the code size the moment the dictionary fills, exactly as
            # the decoder does (it grows when its entry count reaches
            # 2**nbbit). One later would desync the two.
            if nxt == (1 << size) and size < 12:
                size += 1
            w = (p,)
    if w:
        emit(table[w], size)
    emit(end, size)
    out = bytearray()
    for i in range(0, len(bits), 8):
        byte = 0
        for j, b in enumerate(bits[i:i + 8]):
            byte |= b << j
        out.append(byte)
    return bytes(out)


def blocks(data):
    """Length-prefixed sub-blocks, terminated by an empty one."""
    out = bytearray()
    i = 0
    while i < len(data):
        chunk = data[i:i + 255]
        out.append(len(chunk))
        out += chunk
        i += 255
    out.append(0)
    return bytes(out)


def palette(colors):
    out = bytearray()
    for r, g, b in colors:
        out += bytes([r, g, b])
    return bytes(out)


GRAY2 = [(0, 0, 0), (255, 255, 255)]
GCT_FLAG = 0x80
LOCAL_FLAG = 0x80
INTERLACE_FLAG = 0x40


def screen(w, h, gct_colors):
    """Logical screen descriptor, with a global palette if given."""
    g = struct.pack("<HH", w, h)
    if gct_colors:
        bits = (len(gct_colors).bit_length() - 2)  # 2 colors -> 0, 4 -> 1
        g += bytes([GCT_FLAG | (bits & 7), 0, 0]) + palette(gct_colors)
    else:
        g += bytes([0x00, 0, 0])
    return g


def gce(transparent=None):
    """Graphic Control Extension (GIF89a). transparent = colour index or None."""
    flags = 0x01 if transparent is not None else 0x00
    idx = transparent if transparent is not None else 0
    return bytes([0x21, 0xF9, 0x04, flags, 0, 0, idx, 0x00])


def image(posX, posY, w, h, pixels, mcs=2, local_colors=None):
    """One image: descriptor (never interlaced), then LZW data."""
    packed = (LOCAL_FLAG | (len(local_colors).bit_length() - 2)) if local_colors else 0x00
    d = bytes([0x2C]) + struct.pack("<HHHH", posX, posY, w, h) + bytes([packed])
    if local_colors:
        d += palette(local_colors)
    d += bytes([mcs]) + blocks(lzw(pixels, mcs))
    return d


def sample(mode_byte, sig, screen_bytes, body):
    return bytes([mode_byte]) + sig + screen_bytes + body + b";"


# Each sample, with the reason it exists. Screens are >= 8 rows; images are
# at row 0 and never interlaced. Every true-colour-reachable sample has a
# palette (global or local), since both modes are run on every sample.
def build():
    out = {}

    # A 1x1 image on an 8x8 screen: the smallest image, far smaller than its
    # screen. Indexed.
    out["01-dot.gif"] = sample(
        0x00, b"GIF89a", screen(8, 8, GRAY2),
        image(0, 0, 1, 1, [0]))

    # A full 8x8 image with a global palette, read as true colour.
    out["02-block-truecolor.gif"] = sample(
        0x01, b"GIF89a", screen(8, 8, GRAY2),
        image(0, 0, 8, 8, [0, 1] * 32))

    # A local palette and no global one. Indexed.
    out["03-local-palette.gif"] = sample(
        0x00, b"GIF89a", screen(8, 8, None),
        image(0, 0, 4, 8, [0, 1] * 16, local_colors=GRAY2))

    # Two images (an animation) after a Graphic Control Extension. True
    # colour. Kept small (2x2 frames) to stay within 64 bytes.
    out["04-two-frames.gif"] = sample(
        0x01, b"GIF89a", screen(8, 8, GRAY2),
        gce() + image(0, 0, 2, 2, [0, 0, 0, 0])
        + image(0, 0, 2, 2, [1, 1, 1, 1]))

    # A transparent colour set in the GCE. Indexed.
    out["05-transparent.gif"] = sample(
        0x00, b"GIF89a", screen(8, 8, GRAY2),
        gce(transparent=0) + image(0, 0, 4, 4, [0, 1] * 8))

    # An image much smaller than a wide screen. True colour.
    out["06-sub-screen.gif"] = sample(
        0x01, b"GIF89a", screen(16, 8, GRAY2),
        image(0, 0, 4, 4, [0, 1] * 8))

    # The older GIF87a signature. Indexed.
    out["07-gif87a.gif"] = sample(
        0x00, b"GIF87a", screen(8, 8, GRAY2),
        image(0, 0, 8, 8, [1, 0] * 32))

    # A larger LZW minimum code size (4, not 2). True colour.
    out["08-code-size-4.gif"] = sample(
        0x01, b"GIF89a", screen(8, 8, GRAY2),
        image(0, 0, 2, 2, [0, 1, 0, 1], mcs=4))

    return out


def screen_height(gif):
    return struct.unpack("<H", gif[8:10])[0]


def check(name, data):
    assert len(data) <= MAX_LEN, f"{name}: {len(data)} bytes > {MAX_LEN}"
    gif = data[1:]
    assert gif[:3] == b"GIF", f"{name}: not a GIF"
    assert screen_height(gif) >= MIN_SCREEN_ROWS, f"{name}: screen under {MIN_SCREEN_ROWS} rows"
    assert data[-1:] == b";", f"{name}: does not end with the trailer"
    # Every image descriptor: row 0, not interlaced. (Scan for 0x2C; good
    # enough for these hand-built files, where 0x2C only starts a descriptor.)
    i = 0
    while i < len(gif):
        if gif[i] == 0x2C:
            posY = struct.unpack("<H", gif[i + 3:i + 5])[0]
            flags = gif[i + 9]
            assert posY == 0, f"{name}: an image starts at row {posY}, not 0"
            assert not (flags & INTERLACE_FLAG), f"{name}: an image is interlaced"
        i += 1


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    out_dir = os.path.join(here, "samples")
    os.makedirs(out_dir, exist_ok=True)
    samples = build()
    for name, data in samples.items():
        check(name, data)
        with open(os.path.join(out_dir, name), "wb") as f:
            f.write(data)
    print(f"wrote {len(samples)} samples to {out_dir}")


if __name__ == "__main__":
    main()
