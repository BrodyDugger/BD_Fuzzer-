// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Reading a folder of sample files for `--samples`.

mod common;

use common::scratch_dir;
use dumbfuzz::samples::load;
use std::fs;
use std::path::{Path, PathBuf};

/// A fresh folder holding these files.
fn folder(name: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let dir = scratch_dir(name);
    for (file, bytes) in files {
        fs::write(dir.join(file), bytes).unwrap();
    }
    dir
}

#[test]
fn shortest_first_then_by_name() {
    let dir = folder("samples-order", &[("b", b"22"), ("a", b"33"), ("z", b"1")]);
    assert_eq!(load(&dir, 64).unwrap(), [b"1".to_vec(), b"33".to_vec(), b"22".to_vec()]);
}

#[test]
fn subfolders_and_dot_files_are_skipped() {
    let dir = folder("samples-skipped", &[("kept", b"x"), (".DS_Store", b"junk")]);
    fs::create_dir(dir.join("more")).unwrap();
    fs::write(dir.join("more/inner"), b"y").unwrap();
    assert_eq!(load(&dir, 64).unwrap(), [b"x".to_vec()]);
}

#[test]
fn bytes_are_kept_as_they_are() {
    let dir = folder("samples-bytes", &[("saved", b"0{}\n"), ("binary", b"\xff\x00\xfe")]);
    assert_eq!(load(&dir, 64).unwrap(), [b"\xff\x00\xfe".to_vec(), b"0{}\n".to_vec()]);
}

#[test]
fn a_missing_folder_is_an_error() {
    let dir = scratch_dir("samples-missing").join("nothing-here");
    let err = load(&dir, 64).unwrap_err();
    assert!(err.contains("nothing-here"), "{err}");
}

#[test]
fn a_folder_without_samples_is_an_error() {
    let dir = folder("samples-none", &[(".hidden", b"x")]);
    let err = load(&dir, 64).unwrap_err();
    assert!(err.contains(&dir.display().to_string()), "{err}");
}

#[test]
fn a_sample_longer_than_max_len_is_an_error() {
    let fits = [b'x'; 64];
    let dir = folder("samples-too-long", &[("fits", &fits)]);
    assert_eq!(load(&dir, 64).unwrap().len(), 1, "exactly max_len is fine");

    fs::write(dir.join("long"), [b'x'; 65]).unwrap();
    fs::write(dir.join("longer"), [b'x'; 70]).unwrap();
    let err = load(&dir, 64).unwrap_err();
    // The longest, so that one change of --max-len is enough.
    assert!(err.contains("longer") && err.contains("--max-len 70"), "{err}");
}

/// Lengths are checked before anything is read: a file that cannot be
/// read, but is too long, is still reported as too long.
#[test]
fn a_huge_file_is_not_read() {
    let dir = folder("samples-huge", &[("ok", b"x")]);
    let huge = fs::File::create(dir.join("huge")).unwrap();
    huge.set_len(1 << 40).unwrap(); // 1 TiB, sparse: takes no disk space
    drop(huge);
    let err = load(Path::new(&dir), 64).unwrap_err();
    assert!(err.contains("huge") && err.contains(&format!("--max-len {}", 1u64 << 40)), "{err}");
}
