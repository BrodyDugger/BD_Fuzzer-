// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Parsing the command line.

use dumbfuzz::cli::{parse, Options};
use std::path::PathBuf;
use std::time::Duration;

fn parse_strs(args: &[&str]) -> Result<Options, String> {
    parse(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>())
}

#[test]
fn defaults() {
    let opts = parse_strs(&["--", "./toy"]).unwrap();
    assert_eq!(
        opts,
        Options {
            guided: false,
            live: false,
            iterations: None,
            duration: None,
            seed: None,
            max_len: 64,
            timeout: Duration::from_millis(3000),
            rss_limit_mb: 2048,
            out: PathBuf::from("out"),
            samples: None,
            dict: None,
            command: vec!["./toy".to_string()],
        }
    );
}

#[test]
fn every_flag() {
    let opts = parse_strs(&[
        "--iterations", "5", "--duration", "60", "--seed", "42", "--max-len", "8",
        "--timeout-ms", "250", "--rss-limit-mb", "512", "--out", "runs/a", "--", "./toy",
    ])
    .unwrap();
    assert_eq!(opts.iterations, Some(5));
    assert_eq!(opts.duration, Some(Duration::from_secs(60)));
    assert_eq!(opts.seed, Some(42));
    assert_eq!(opts.max_len, 8);
    assert_eq!(opts.timeout, Duration::from_millis(250));
    assert_eq!(opts.rss_limit_mb, 512);
    assert_eq!(opts.out, PathBuf::from("runs/a"));
}

#[test]
fn guided_flag() {
    let opts = parse_strs(&["--guided", "--seed", "3", "--", "./toy-cov"]).unwrap();
    assert!(opts.guided);
    assert_eq!(opts.seed, Some(3));
}

#[test]
fn guided_flag_takes_no_value() {
    // `--guided` right before `--` must not swallow it as a value.
    let opts = parse_strs(&["--guided", "--", "./t"]).unwrap();
    assert!(opts.guided);
    assert_eq!(opts.command, ["./t"]);
}

#[test]
fn live_flag() {
    let opts = parse_strs(&["--guided", "--live", "--", "./toy-cov"]).unwrap();
    assert!(opts.guided && opts.live);
}

#[test]
fn live_without_guided_is_an_error() {
    let err = parse_strs(&["--live", "--", "./toy"]).unwrap_err();
    assert!(err.contains("--live") && err.contains("--guided"), "{err}");
}

#[test]
fn samples_flag() {
    let opts = parse_strs(&["--guided", "--samples", "targets/cjson/samples", "--", "./t"]).unwrap();
    assert_eq!(opts.samples, Some(PathBuf::from("targets/cjson/samples")));
}

#[test]
fn samples_without_guided_is_an_error() {
    let err = parse_strs(&["--samples", "dir", "--", "./t"]).unwrap_err();
    assert!(err.contains("--samples needs --guided"), "{err}");
}

#[test]
fn dict_flag_parses() {
    let opts = parse_strs(&["--guided", "--dict", "targets/cjson/dict", "--", "./t"]).unwrap();
    assert_eq!(opts.dict, Some(PathBuf::from("targets/cjson/dict")));
}

#[test]
fn dict_without_guided_is_an_error() {
    let err = parse_strs(&["--dict", "d", "--", "./t"]).unwrap_err();
    assert!(err.contains("--dict") && err.contains("--guided"), "{err}");
}

#[test]
fn everything_after_the_separator_belongs_to_the_target() {
    let opts = parse_strs(&["--", "./t", "--seed", "@@", "--"]).unwrap();
    assert_eq!(opts.command, ["./t", "--seed", "@@", "--"]);
    assert_eq!(opts.seed, None);
}

#[test]
fn missing_separator_is_an_error() {
    let err = parse_strs(&["./toy"]).unwrap_err();
    assert!(err.contains("--"), "{err}");
}

#[test]
fn missing_program_is_an_error() {
    let err = parse_strs(&["--seed", "1", "--"]).unwrap_err();
    assert!(err.contains("program"), "{err}");
}

#[test]
fn unknown_flag_is_an_error() {
    let err = parse_strs(&["--speed", "9", "--", "./toy"]).unwrap_err();
    assert!(err.contains("--speed"), "{err}");
}

#[test]
fn bad_number_is_an_error() {
    for bad in ["abc", "-5", "1.5", ""] {
        let err = parse_strs(&["--iterations", bad, "--", "./toy"]).unwrap_err();
        assert!(err.contains("--iterations"), "{bad:?}: {err}");
    }
}

#[test]
fn flag_without_a_value_is_an_error() {
    let err = parse_strs(&["--seed", "--", "./toy"]).unwrap_err();
    assert!(err.contains("--seed"), "{err}");
}
