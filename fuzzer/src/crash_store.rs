// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

use std::fs;
use std::io;
use std::path::Path;

/// Saves a crashing input as `dir/crash-<hash>` and its report as
/// `dir/crash-<hash>.txt`, creating `dir` if needed. Returns `false`, and
/// writes nothing, if this input was already saved.
pub fn save_crash(dir: &Path, input: &[u8], report: &str) -> io::Result<bool> {
    fs::create_dir_all(dir)?;
    let name = crash_name(input);
    let input_path = dir.join(&name);
    if input_path.exists() {
        return Ok(false);
    }
    // Report first: if the input exists, its report does too.
    fs::write(dir.join(format!("{name}.txt")), report)?;
    fs::write(&input_path, input)?;
    Ok(true)
}


/// The file name an input is stored under: `crash-<hash>`, its report
/// beside it as `crash-<hash>.txt`.
pub fn crash_name(input: &[u8]) -> String {
    format!("crash-{:016x}", fnv1a(input))
}


/// Stores an input and its report, overwriting any earlier pair of the same
/// name (unlike `save_crash`). Report first, as in `save_crash`.
pub fn store_crash(dir: &Path, input: &[u8], report: &str) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let name = crash_name(input);
    fs::write(dir.join(format!("{name}.txt")), report)?;
    fs::write(dir.join(&name), input)
}


/// 64-bit FNV-1a. Written out here because std's hasher may change between
/// Rust versions, and crash file names should not.
pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}


