// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The tiny GIF samples for the ngiflib target: they keep the rule that puts
//! each at least two edits from CVE-2019-16346, cover both colour modes and
//! both signatures, and decode without a crash. See targets/ngiflib/.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::io::Write;

use dumbfuzz::samples::load;

fn targets() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../targets")
}

fn samples_dir() -> PathBuf {
    targets().join("ngiflib/samples")
}

/// targets/ngiflib/ngiflib-cov, built with make (which downloads ngiflib).
fn ngiflib_cov() -> PathBuf {
    let dir = targets().join("ngiflib");
    let ok = Command::new("make").arg("-s").arg("-C").arg(&dir)
        .status().expect("could not run make").success();
    assert!(ok, "building the ngiflib target failed");
    dir.join("ngiflib-cov")
}

/// stderr from decoding `input`, and whether the process exited cleanly.
fn replay(binary: &Path, input: &[u8]) -> (String, bool) {
    let mut child = Command::new(binary)
        .env("ASAN_OPTIONS", "detect_leaks=0")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    (String::from_utf8_lossy(&out.stderr).into_owned(), out.status.success())
}

struct ImageFacts {
    pos_y: u16,
    interlaced: bool,
}

struct GifFacts {
    signature: [u8; 6],
    screen_height: u16,
    images: Vec<ImageFacts>,
}

fn le16(b: &[u8], at: usize) -> Result<u16, String> {
    let end = at + 2;
    if end > b.len() {
        return Err(format!("ran off the end reading two bytes at {at}"));
    }
    Ok(u16::from(b[at]) | (u16::from(b[at + 1]) << 8))
}

fn byte(b: &[u8], at: usize) -> Result<u8, String> {
    b.get(at).copied().ok_or_else(|| format!("ran off the end reading a byte at {at}"))
}

/// Walk the GIF blocks far enough to find what the rule needs. Any read past
/// the end is an error (so a truncated sample fails the test, rather than
/// reaching the fuzzer). `gif` is the sample without its leading mode byte.
fn walk_gif(gif: &[u8]) -> Result<GifFacts, String> {
    if gif.len() < 13 {
        return Err("shorter than a header plus screen descriptor".into());
    }
    let mut signature = [0u8; 6];
    signature.copy_from_slice(&gif[0..6]);
    let screen_height = le16(gif, 8)?;

    // Skip the global colour table, if the packed byte says there is one.
    let packed = gif[10];
    let mut pos = 13;
    if packed & 0x80 != 0 {
        pos += 3 * (1usize << ((packed & 7) + 1));
    }

    let mut images = Vec::new();
    loop {
        match byte(gif, pos)? {
            0x3B => {
                // Trailer: it must be the very last byte.
                if pos != gif.len() - 1 {
                    return Err(format!("{} bytes after the trailer", gif.len() - 1 - pos));
                }
                return Ok(GifFacts { signature, screen_height, images });
            }
            0x21 => {
                // Extension: a label, then length-prefixed sub-blocks.
                pos += 2;
                loop {
                    let len = byte(gif, pos)? as usize;
                    pos += 1 + len;
                    if len == 0 {
                        break;
                    }
                }
            }
            0x2C => {
                // Image descriptor: 10 bytes, then an optional local palette,
                // then the LZW data in sub-blocks.
                let pos_y = le16(gif, pos + 3)?;
                let packed2 = byte(gif, pos + 9)?;
                images.push(ImageFacts { pos_y, interlaced: packed2 & 0x40 != 0 });
                pos += 10;
                if packed2 & 0x80 != 0 {
                    pos += 3 * (1usize << ((packed2 & 7) + 1));
                }
                pos += 1; // LZW minimum code size
                loop {
                    let len = byte(gif, pos)? as usize;
                    pos += 1 + len;
                    if len == 0 {
                        break;
                    }
                }
            }
            other => return Err(format!("unknown block 0x{other:02x} at {pos}")),
        }
    }
}

/// Every sample loads (so each is <= 64 bytes), there are at least eight, and
/// each keeps the rule: a GIF signature, a screen at least 8 rows tall, every
/// image at row 0 and not interlaced, and a trailer as the last byte.
#[test]
fn every_sample_keeps_the_rule() {
    let samples = load(&samples_dir(), 64).unwrap();
    assert!(samples.len() >= 8, "only {} samples", samples.len());
    for sample in &samples {
        // sample[0] is the mode byte; the GIF is the rest.
        let gif = &sample[1..];
        let facts = walk_gif(gif).unwrap_or_else(|e| panic!("a sample is malformed: {e}"));
        assert!(
            facts.signature == *b"GIF87a" || facts.signature == *b"GIF89a",
            "bad signature {:?}", facts.signature
        );
        assert!(facts.screen_height >= 8, "screen only {} rows", facts.screen_height);
        assert!(!facts.images.is_empty(), "no images");
        for image in &facts.images {
            assert_eq!(image.pos_y, 0, "an image starts at row {}", image.pos_y);
            assert!(!image.interlaced, "an image is interlaced");
        }
    }
}

/// The set exercises both colour modes (the first byte is even for some,
/// odd for others), both signatures, and the multi-image path.
#[test]
fn the_set_covers_both_modes_and_both_versions() {
    let samples = load(&samples_dir(), 64).unwrap();
    assert!(samples.iter().any(|s| s[0] % 2 == 0), "no indexed-mode sample");
    assert!(samples.iter().any(|s| s[0] % 2 == 1), "no true-colour sample");

    let facts: Vec<GifFacts> = samples.iter().map(|s| walk_gif(&s[1..]).unwrap()).collect();
    assert!(facts.iter().any(|f| f.signature == *b"GIF87a"), "no GIF87a sample");
    assert!(facts.iter().any(|f| f.signature == *b"GIF89a"), "no GIF89a sample");
    assert!(facts.iter().any(|f| f.images.len() >= 2), "no multi-image sample");
}

/// Each sample decodes cleanly in both colour modes: an anti-goal is a
/// sample the fuzzer would see crash on its own. The first byte is forced to
/// 0 (indexed) and 1 (true colour) so one sample's mode byte cannot hide the
/// other mode.
#[test]
fn the_samples_run_clean_in_both_modes() {
    let binary = ngiflib_cov();
    let samples = load(&samples_dir(), 64).unwrap();
    for sample in &samples {
        for mode in [0u8, 1u8] {
            let mut input = sample.clone();
            input[0] = mode;
            let (stderr, ok) = replay(&binary, &input);
            assert!(
                ok && !stderr.contains("AddressSanitizer") && !stderr.contains("runtime error"),
                "a sample crashed in mode {mode}:\n{stderr}"
            );
        }
    }
}
