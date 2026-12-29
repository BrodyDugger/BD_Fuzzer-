// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The live map's and live table's frames, as plain text: no terminal needed.

use dumbfuzz::functions::FunctionTable;
use dumbfuzz::guided::{EdgeStat, GuidedStats, RunView};
use dumbfuzz::live::{LiveMap, LiveTable, TerminalGuard, HIDE_CURSOR, SHOW_CURSOR};
use dumbfuzz::report::{Place, TreeModel};
use std::time::{Duration, Instant};

const TOY: &str = include_str!("../../targets/toy/toy.c");

/// The toy's tree with toy-cov's real guard lines (as in report's tests).
fn toy_tree() -> TreeModel {
    let lines = [38, 21, 22, 22, 24, 25, 28, 28, 29, 29, 30, 30, 31, 31, 32];
    let guard_lines: Vec<Option<u32>> = std::iter::once(None).chain(lines.iter().map(|&l| Some(l))).collect();
    TreeModel::from_parts("toy.c", TOY, &guard_lines)
}

fn stats() -> GuidedStats {
    GuidedStats { edges_total: 15, edge_stats: vec![EdgeStat::default(); 16], ..GuidedStats::default() }
}

/// A coverage map with these guards hit.
fn hit(guards: &[usize]) -> Vec<u8> {
    let mut map = vec![0; 16];
    for &guard in guards {
        map[guard] = 1;
    }
    map
}

/// The frame with its colour codes taken out.
fn plain(frame: &str) -> String {
    let mut text = String::new();
    let mut chars = frame.chars();
    while let Some(c) = chars.next() {
        if c == '\x1b' {
            chars.by_ref().find(|c| c.is_ascii_alphabetic());
        } else {
            text.push(c);
        }
    }
    text
}

/// The tree part of a frame (after the header and blank line).
fn tree_lines(frame: &str) -> Vec<String> {
    plain(frame).lines().skip(2).map(str::to_string).collect()
}

const B: &[usize] = &[5];
const F: &[usize] = &[9];
const FU: &[usize] = &[9, 11];
const FUZZ: &[usize] = &[9, 11, 13, 15];

#[test]
fn nothing_reached_shows_only_the_root() {
    let map = LiveMap::new(toy_tree(), 1);
    let frame = map.frame(&stats(), Instant::now(), Duration::from_secs(1));
    assert_eq!(tree_lines(&frame), ["toy.c"]);
    assert!(plain(&frame).starts_with("dumbfuzz  seed 1   0 runs"), "{frame}");
}

#[test]
fn reached_branches_appear_nested() {
    let mut map = LiveMap::new(toy_tree(), 1);
    let now = Instant::now();
    map.update(&stats(), &RunView { input: b"B", coverage: &hit(B) }, now);
    map.update(&stats(), &RunView { input: b"FU", coverage: &hit(FU) }, now);
    let lines = tree_lines(&map.frame(&stats(), now, Duration::from_secs(1)));
    assert_eq!(lines.len(), 4, "{lines:#?}");
    assert!(lines[1].starts_with(" ├── data[0] == 'B'"), "{lines:#?}");
    assert!(lines[2].starts_with(" └── data[0] == 'F'"), "{lines:#?}");
    assert!(lines[3].starts_with("       └── data[1] == 'U'"), "{lines:#?}");
    assert!(!lines.iter().any(|line| line.contains("data[2]")));
}

#[test]
fn a_line_carries_on_past_a_deeper_branch() {
    // B has a child (len > 8) and F comes after it: B's line continues.
    let mut map = LiveMap::new(toy_tree(), 1);
    let now = Instant::now();
    map.update(&stats(), &RunView { input: b"BBBBBBBBB", coverage: &hit(&[5, 6]) }, now);
    map.update(&stats(), &RunView { input: b"F", coverage: &hit(F) }, now);
    let lines = tree_lines(&map.frame(&stats(), now, Duration::from_secs(1)));
    assert!(lines[1].starts_with(" ├── data[0] == 'B'"), "{lines:#?}");
    assert!(lines[2].starts_with(" │     └── len > 8"), "{lines:#?}");
    assert!(lines[3].starts_with(" └── data[0] == 'F'"), "{lines:#?}");
}

#[test]
fn latest_input_is_shown() {
    let mut map = LiveMap::new(toy_tree(), 1);
    let now = Instant::now();
    map.update(&stats(), &RunView { input: b"Fa", coverage: &hit(F) }, now);
    map.update(&stats(), &RunView { input: b"Fb", coverage: &hit(F) }, now);
    let lines = tree_lines(&map.frame(&stats(), now, Duration::from_secs(1)));
    assert!(lines[1].contains("\"Fb\""), "{lines:#?}");
    assert!(!lines[1].contains("\"Fa\""));
}

#[test]
fn new_branch_is_green_for_one_second() {
    let mut map = LiveMap::new(toy_tree(), 1);
    let start = Instant::now();
    map.update(&stats(), &RunView { input: b"F", coverage: &hit(F) }, start);
    let soon = map.frame(&stats(), start + Duration::from_millis(500), Duration::from_secs(1));
    let later = map.frame(&stats(), start + Duration::from_millis(1500), Duration::from_secs(2));
    assert!(soon.contains("\x1b[1;32m") && plain(&soon).contains("← new"), "{soon}");
    assert!(!later.contains("\x1b[1;32m") && !plain(&later).contains("← new"), "{later}");
}

#[test]
fn crash_is_red_on_its_branch() {
    let mut map = LiveMap::new(toy_tree(), 1);
    let now = Instant::now();
    map.update(&stats(), &RunView { input: b"FUZZ", coverage: &hit(FUZZ) }, now);
    let mut stats = stats();
    stats.triage.add(1, b"FUZZ", "==1==ERROR: AddressSanitizer: heap-use-after-free on address 0x0\n    #0 0x1 in parse /x/toy.c:34:26\n");
    let frame = map.frame(&stats, now, Duration::from_secs(1));
    assert!(frame.contains("\x1b[1;31m✖ heap-use-after-free"), "{frame}");
    let lines = tree_lines(&frame);
    let deepest = lines.iter().find(|line| line.contains("data[3] == 'Z'")).expect("no last Z");
    assert!(deepest.contains("✖ heap-use-after-free"), "{lines:#?}");
}

#[test]
fn long_input_is_cut() {
    let mut map = LiveMap::new(toy_tree(), 1);
    let now = Instant::now();
    let long = [b"F".as_slice(), &[b'a'; 39]].concat();
    map.update(&stats(), &RunView { input: &long, coverage: &hit(F) }, now);
    let lines = tree_lines(&map.frame(&stats(), now, Duration::from_secs(1)));
    assert!(lines[1].contains("\"Faaaaaaaaaaaaaaa\"…"), "{lines:#?}");
}

#[test]
fn counts_come_from_the_edge_stats() {
    let mut map = LiveMap::new(toy_tree(), 1);
    let now = Instant::now();
    map.update(&stats(), &RunView { input: b"F", coverage: &hit(F) }, now);
    let mut stats = stats();
    stats.edge_stats[9] = EdgeStat { hits: 702, first_run: Some(4) };
    let lines = tree_lines(&map.frame(&stats, now, Duration::from_secs(1)));
    assert!(lines[1].contains("    702    "), "{lines:#?}");
}

#[test]
fn draws_at_most_ten_times_a_second() {
    let mut map = LiveMap::new(toy_tree(), 1);
    let start = Instant::now();
    assert!(map.should_draw(start));
    assert!(!map.should_draw(start + Duration::from_millis(50)));
    assert!(map.should_draw(start + Duration::from_millis(100)));
}

#[test]
fn guard_restores_the_terminal() {
    let mut out = Vec::new();
    {
        let mut guard = TerminalGuard::new(&mut out).unwrap();
        let _ = std::io::Write::write_all(guard.out(), b"frame");
    }
    let text = String::from_utf8(out).unwrap();
    assert!(text.starts_with(HIDE_CURSOR), "{text:?}");
    assert!(text.ends_with(&format!("{SHOW_CURSOR}\x1b[0m")), "{text:?}");
}

/// A table of functions f1 to f<n> in big.c, two edges each: f<i> has guards
/// 2i-1 and 2i.
fn big_table(n: usize) -> FunctionTable {
    let place = |i: usize| Some(Place { function: format!("f{i}"), file: "/x/big.c".into(), line: Some(1) });
    FunctionTable::from_places(&(1..=n).flat_map(|i| [place(i), place(i)]).collect::<Vec<_>>())
}

/// One run that reached the first edge of each of these functions of
/// `big_table`: what it adds to the stats, and its coverage.
fn reach(stats: &mut GuidedStats, functions: &[usize]) -> Vec<u8> {
    let mut map = vec![0; stats.edge_stats.len()];
    for &i in functions {
        map[2 * i - 1] = 1;
        let edge = &mut stats.edge_stats[2 * i - 1];
        edge.hits += 1;
        edge.first_run.get_or_insert(1);
    }
    map
}

fn big_stats(n: usize) -> GuidedStats {
    GuidedStats { edges_total: 2 * n, edge_stats: vec![EdgeStat::default(); 2 * n + 1], ..GuidedStats::default() }
}

/// An overflow in this function of `big_table`.
fn overflow_in(function: &str) -> String {
    format!("==1==ERROR: AddressSanitizer: heap-buffer-overflow on address 0x0\n    #0 0x1 in {function} /x/big.c:1:1\n")
}

const SECOND: Duration = Duration::from_secs(1);

#[test]
fn table_shows_only_reached_functions() {
    let (mut stats, now) = (big_stats(3), Instant::now());
    let mut live = LiveTable::new(big_table(3), 1);
    let coverage = reach(&mut stats, &[2]);
    live.update(&stats, &RunView { input: b"x", coverage: &coverage }, now);
    let lines = tree_lines(&live.frame(&stats, now, SECOND, 24));
    assert_eq!(lines.len(), 2, "{lines:#?}"); // the file, then f2
    assert!(lines[0].contains("big.c") && lines[0].contains("1 of 3 functions"), "{lines:#?}");
    assert!(lines[1].contains("f2 ") && lines[1].contains("█████░░░░░") && lines[1].contains("50%"), "{lines:#?}");
}

#[test]
fn table_shows_the_latest_input() {
    let (mut stats, now) = (big_stats(2), Instant::now());
    let mut live = LiveTable::new(big_table(2), 1);
    for (input, functions) in [(b"old", &[1, 2]), (b"new", &[1, 1])] {
        let coverage = reach(&mut stats, functions);
        live.update(&stats, &RunView { input, coverage: &coverage }, now);
    }
    let lines = tree_lines(&live.frame(&stats, now, SECOND, 24));
    assert!(lines[1].contains("f1 ") && lines[1].contains("\"new\""), "{lines:#?}");
    assert!(lines[2].contains("f2 ") && lines[2].contains("\"old\""), "{lines:#?}");
}

#[test]
fn new_function_is_green_for_one_second() {
    let (mut stats, start) = (big_stats(1), Instant::now());
    let mut live = LiveTable::new(big_table(1), 1);
    let coverage = reach(&mut stats, &[1]);
    live.update(&stats, &RunView { input: b"x", coverage: &coverage }, start);
    let soon = live.frame(&stats, start + SECOND / 2, SECOND, 24);
    let later = live.frame(&stats, start + SECOND * 3 / 2, SECOND, 24);
    assert!(soon.contains("\x1b[1;32m") && soon.contains("← new"), "{soon}");
    assert!(!later.contains("\x1b[1;32m") && !later.contains("← new"), "{later}");
}

#[test]
fn table_crash_is_red_on_its_function() {
    let (mut stats, now) = (big_stats(2), Instant::now());
    let mut live = LiveTable::new(big_table(2), 1);
    let coverage = reach(&mut stats, &[1, 2]);
    live.update(&stats, &RunView { input: b"x", coverage: &coverage }, now);
    stats.triage.add(1, b"x", &overflow_in("f2"));
    let frame = live.frame(&stats, now, SECOND, 24);
    assert!(frame.contains("\x1b[1;31m✖ heap-buffer-overflow"), "{frame}");
    let lines = tree_lines(&frame);
    assert!(lines[2].contains("f2 ") && lines[2].contains("✖"), "{lines:#?}");
    assert!(!lines[1].contains("✖"), "{lines:#?}");
}

/// 40 functions, all reached long ago, in a live table.
fn forty() -> (LiveTable, GuidedStats, Instant) {
    let (mut stats, start) = (big_stats(40), Instant::now());
    let mut live = LiveTable::new(big_table(40), 1);
    let coverage = reach(&mut stats, &(1..=40).collect::<Vec<_>>());
    live.update(&stats, &RunView { input: b"x", coverage: &coverage }, start);
    (live, stats, start + 5 * SECOND)
}

#[test]
fn table_fits_the_rows_given() {
    let (live, stats, now) = forty();
    let frame = plain(&live.frame(&stats, now, SECOND, 24));
    let lines: Vec<&str> = frame.lines().collect();
    assert_eq!(lines.len(), 23, "{frame}");
    // 23 lines less the header, the blank, the file and this one: 19 shown.
    assert_eq!(lines[22].trim(), "… 21 more not shown", "{frame}");
    // Room for all of them: no such line.
    let tall = plain(&live.frame(&stats, now, SECOND, 60));
    assert_eq!(tall.lines().count(), 43, "{tall}");
    assert!(!tall.contains("not shown"), "{tall}");
}

#[test]
fn a_bug_and_a_new_function_are_kept_when_rows_run_out() {
    // f9 sorts last by name, so it is the first to go in 10 rows.
    let (mut live, mut stats, now) = forty();
    let hidden = plain(&live.frame(&stats, now, SECOND, 10));
    assert!(!hidden.contains("f9 "), "{hidden}");

    stats.triage.add(1, b"x", &overflow_in("f9"));
    let mut table = big_table(40);
    table.functions[7].name = "zz".into(); // f8, renamed to sort last of all
    live = LiveTable::new(table, 1);
    let late: Vec<usize> = (1..=40).filter(|&i| i != 8).collect();
    let coverage = reach(&mut stats, &late);
    live.update(&stats, &RunView { input: b"x", coverage: &coverage }, now - 5 * SECOND);
    let coverage = reach(&mut stats, &[8]);
    live.update(&stats, &RunView { input: b"x", coverage: &coverage }, now);

    let frame = plain(&live.frame(&stats, now, SECOND, 10));
    assert_eq!(frame.lines().count(), 9, "{frame}");
    assert!(frame.contains("f9 ") && frame.contains("✖"), "{frame}");
    assert!(frame.contains("zz ") && frame.contains("← new"), "{frame}");
}

#[test]
fn a_tiny_terminal_does_not_panic() {
    let (live, stats, now) = forty();
    for rows in 0..=8 {
        let frame = plain(&live.frame(&stats, now, SECOND, rows));
        assert!(frame.lines().count() <= rows.saturating_sub(1), "{rows} rows: {frame}");
    }
}

#[test]
fn a_wide_row_is_cut_not_wrapped() {
    // A wrapped row would make the frame taller than the terminal.
    let (live, stats, now) = forty();
    let frame = live.frame(&stats, now, SECOND, 24);
    assert!(frame.starts_with("\x1b[?7l") && frame.ends_with("\x1b[?7h"), "{frame:?}");
}
