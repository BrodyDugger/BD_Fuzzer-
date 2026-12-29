// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The sample files a guided run can start from (`--samples DIR`).

use std::fs;
use std::path::{Path, PathBuf};

/// Every file directly in `dir`, as one input each: shortest first, then by
/// name. Subfolders and names starting with a dot are skipped. `Err`, with a
/// message for the user, if the folder cannot be read, has no samples, or
/// has one longer than `max_len`: samples are never cut short.
pub fn load(dir: &Path, max_len: usize) -> Result<Vec<Vec<u8>>, String> {
    let cannot = |err: std::io::Error| format!("--samples {}: {err}", dir.display());
    let mut files: Vec<(u64, String, PathBuf)> = Vec::new();
    for entry in fs::read_dir(dir).map_err(cannot)? {
        let entry = entry.map_err(cannot)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        // Followed if it is a link, so a link to a file counts as a file.
        let meta = fs::metadata(entry.path()).map_err(cannot)?;
        if name.starts_with('.') || !meta.is_file() {
            continue;
        }
        files.push((meta.len(), name, entry.path()));
    }
    files.sort();

    // Lengths first, before anything is read, so a huge file is never loaded.
    let Some((longest, name, _)) = files.last() else {
        return Err(format!("--samples {}: no sample files in it", dir.display()));
    };
    if *longest > max_len as u64 {
        return Err(format!(
            "--samples {}: {name} is {longest} bytes, longer than --max-len {max_len}; \
             run with --max-len {longest}",
            dir.display()
        ));
    }
    files.iter().map(|(_, _, path)| fs::read(path).map_err(cannot)).collect()
}
