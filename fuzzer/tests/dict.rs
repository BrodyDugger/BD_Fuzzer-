// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The token dictionary a guided run can mutate with (`--dict FILE`).

use dumbfuzz::dict::load;
use std::fs;
use std::path::PathBuf;

/// Writes `content` to a uniquely named temp file and returns its path.
fn tmp(name: &str, content: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("dumbfuzz-dict-test-{name}"));
    fs::write(&path, content).unwrap();
    path
}

#[test]
fn parses_names_quotes_and_comments() {
    let path = tmp(
        "names",
        "# a comment\n\nkw=\"{\"\n\"true\"\n",
    );
    assert_eq!(load(&path).unwrap(), vec![b"{".to_vec(), b"true".to_vec()]);
}

#[test]
fn decodes_hex_escapes() {
    // The GIF markers need raw bytes, including NUL and high bytes.
    let path = tmp("hex", "\"A\\x00\\xffC\"\n");
    assert_eq!(load(&path).unwrap(), vec![vec![b'A', 0x00, 0xff, b'C']]);
}

#[test]
fn decodes_backslash_quote_tab() {
    // Raw string so the file holds: "q\"\\\t"  -> body q \" \\ \t
    let path = tmp("bqt", concat!(r#""q\"\\\t""#, "\n"));
    assert_eq!(load(&path).unwrap(), vec![vec![b'q', b'"', b'\\', b'\t']]);
}

#[test]
fn file_with_no_tokens_is_error() {
    let path = tmp("empty", "\n  \n# only a comment\n");
    let err = load(&path).unwrap_err();
    assert!(err.starts_with("--dict "), "{err}");
}

#[test]
fn line_without_quotes_is_error() {
    let path = tmp("noquote", "kw=notquoted\n");
    let err = load(&path).unwrap_err();
    assert!(err.starts_with("--dict "), "{err}");
}

#[test]
fn bad_hex_escape_is_error() {
    let path = tmp("badhex", "\"\\xZZ\"\n");
    let err = load(&path).unwrap_err();
    assert!(err.starts_with("--dict "), "{err}");
}

#[test]
fn committed_target_dicts_parse() {
    // Tests run with CWD = the crate dir (fuzzer/), so targets/ is one up.
    for t in ["cjson", "cjson-current", "ngiflib", "ngiflib-current"] {
        let path = PathBuf::from(format!("../targets/{t}/dict"));
        let tokens = load(&path).unwrap_or_else(|e| panic!("{e}"));
        assert!(!tokens.is_empty(), "{t}: no tokens");
    }
}
