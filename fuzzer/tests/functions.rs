// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Coverage by function, from made-up guards.

use dumbfuzz::functions::{Function, FunctionTable, Row};
use dumbfuzz::guided::EdgeStat;
use dumbfuzz::report::Place;
use dumbfuzz::triage::Bug;

fn place(function: &str, file: &str, line: u32) -> Option<Place> {
    Some(Place { function: function.into(), file: file.into(), line: Some(line) })
}

fn edge(hits: u64, first_run: u64) -> EdgeStat {
    EdgeStat { hits, first_run: (hits > 0).then_some(first_run) }
}

fn bug(function: &str, file: &str) -> Bug {
    Bug {
        bug_type: "heap-buffer-overflow".into(),
        location: Some((file.into(), 7)),
        function: Some(function.into()),
        count: 1,
        first_run: 1,
        shortest: Vec::new(),
        minimized_from: None,
        others: Vec::new(),
    }
}

/// Guards 1 and 3 in parse, 2 in print, 4 in another file's parse.
fn table() -> FunctionTable {
    FunctionTable::from_places(&[
        place("parse", "/x/a.c", 1),
        place("print", "/x/a.c", 9),
        place("parse", "/x/a.c", 3),
        place("parse", "/x/b.c", 1),
    ])
}

/// (function name, file) of each row.
fn names<'a>(table: &'a FunctionTable, rows: &[Row]) -> Vec<(&'a str, &'a str)> {
    rows.iter()
        .map(|row| &table.functions[row.function])
        .map(|function| (function.name.as_str(), function.file.as_str()))
        .collect()
}

#[test]
fn guards_are_grouped_by_function() {
    let table = table();
    assert_eq!(table.functions[0], Function { name: "parse".into(), file: "/x/a.c".into(), guards: vec![1, 3] });
    assert_eq!(table.functions[1], Function { name: "print".into(), file: "/x/a.c".into(), guards: vec![2] });
    assert_eq!(table.source_name, "a.c");
}

#[test]
fn same_name_in_two_files_is_two_functions() {
    let table = table();
    assert_eq!(table.functions.len(), 3);
    assert_eq!(table.functions[2], Function { name: "parse".into(), file: "/x/b.c".into(), guards: vec![4] });
}

#[test]
fn a_guard_with_no_place_is_left_out() {
    let table = FunctionTable::from_places(&[None, place("parse", "/x/a.c", 1), None]);
    assert_eq!(table.functions, [Function { name: "parse".into(), file: "/x/a.c".into(), guards: vec![2] }]);
    assert!(FunctionTable::from_places(&[None]).functions.is_empty());
}

#[test]
fn a_guard_with_a_function_but_no_line_counts() {
    // Code the compiler made itself is still part of the function (ISSUE-0009).
    let no_line = Some(Place { function: "parse".into(), file: "/x/a.c".into(), line: None });
    let table = FunctionTable::from_places(&[place("parse", "/x/a.c", 1), no_line]);
    assert_eq!(table.functions[0].guards, [1, 2]);
}

#[test]
fn row_counts_reached_edges_most_hits_and_first_run() {
    let places: Vec<_> = (1..=3).map(|line| place("parse", "/x/a.c", line)).collect();
    let edges = [EdgeStat::default(), edge(5, 9), edge(7, 4), edge(0, 0)];
    let rows = FunctionTable::from_places(&places).rows(&edges, &[]);
    assert_eq!(rows, [Row { function: 0, reached: 2, total: 3, inputs: 7, first_run: Some(4), bugs: vec![] }]);
}

#[test]
fn rows_are_sorted_by_share_then_name() {
    // Two edges each: late all, early and middle half, never none.
    let functions = ["never", "middle", "late", "early"];
    let places: Vec<_> = functions.iter().flat_map(|name| [place(name, "/x/a.c", 1), place(name, "/x/a.c", 2)]).collect();
    let hits = [0, 0, 1, 0, 1, 1, 0, 9];
    let edges: Vec<EdgeStat> = std::iter::once(EdgeStat::default()).chain(hits.iter().map(|&h| edge(h, 1))).collect();
    let table = FunctionTable::from_places(&places);
    let sorted: Vec<&str> = names(&table, &table.rows(&edges, &[])).iter().map(|&(name, _)| name).collect();
    assert_eq!(sorted, ["late", "early", "middle", "never"]);
}

#[test]
fn an_unreached_function_has_a_row_with_no_first_run() {
    let rows = table().rows(&[EdgeStat::default(); 5], &[]);
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| (row.reached, row.inputs, row.first_run) == (0, 0, None)), "{rows:?}");
}

#[test]
fn a_bug_is_on_the_function_it_crashed_in() {
    // parse is in both files; only b.c's crashed.
    let table = table();
    let mut rows = table.rows(&[edge(1, 1); 5], &[bug("parse", "/x/b.c")]);
    rows.retain(|row| !row.bugs.is_empty());
    assert_eq!(names(&table, &rows), [("parse", "/x/b.c")]);
    assert_eq!(rows[0].bugs, ["heap-buffer-overflow"]);
}

#[test]
fn a_bug_outside_the_table_is_on_no_row() {
    let no_place = Bug { location: None, function: None, ..bug("", "") };
    let rows = table().rows(&[edge(1, 1); 5], &[bug("LLVMFuzzerTestOneInput", "/x/harness.c"), no_place]);
    assert!(rows.iter().all(|row| row.bugs.is_empty()), "{rows:?}");
}
