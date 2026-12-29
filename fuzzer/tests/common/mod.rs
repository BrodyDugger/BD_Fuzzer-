// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
// Each test file compiles its own copy of this module and uses only some of it.
#![allow(dead_code)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Once;

/// A fresh, empty directory for one test, under the system temp directory.
/// `name` must be unique across the test suite.
pub fn scratch_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dumbfuzz-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The names of the files in `dir`, sorted.
pub fn file_names(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// The path of a C fixture in tests/fixtures/c, built (once per test run)
/// with make: ASan, coverage, and the dumbfuzz runtime.
pub fn c_fixture(name: &str) -> PathBuf {
    static BUILD: Once = Once::new();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/c");
    BUILD.call_once(|| {
        let ok = Command::new("make").arg("-s").arg("-C").arg(&dir)
            .status().expect("could not run make").success();
        assert!(ok, "building the C fixtures failed");
    });
    dir.join(name)
}

/// Runs `program` once with `input` on stdin and the given environment.
pub fn run(program: &Path, input: &[u8], env: &[(&str, String)]) -> bool {
    let mut child = Command::new(program)
        .envs(env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait().unwrap().success()
}
