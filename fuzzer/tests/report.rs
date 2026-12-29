// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The HTML report: the branch tree, function table and crash table, and symbolize
//! against the real toy-cov.

use dumbfuzz::forkserver::ForkserverTarget;
use dumbfuzz::functions::FunctionTable;
use dumbfuzz::guided::EdgeStat;
use dumbfuzz::report::{node_counts, parse_tree, render, render_table, symbolize, Header, Node, Place, TreeModel};
use dumbfuzz::triage::Bug;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const TOY: &str = include_str!("../../targets/toy/toy.c");

fn header() -> Header {
    Header { seed: 1, command: vec!["toy-cov".into()], runs: 9282, secs: 29.7, edges_covered: 15, edges_total: 15 }
}

fn bug(bug_type: &str, line: u32, count: u64, first_run: u64, shortest: &[u8]) -> Bug {
    Bug {
        bug_type: bug_type.into(),
        location: Some(("/x/toy.c".into(), line)),
        function: Some("parse".into()),
        count,
        first_run,
        shortest: shortest.to_vec(),
        minimized_from: None,
        others: Vec::new(),
    }
}

fn overflow() -> Bug {
    bug("heap-buffer-overflow", 25, 3, 5684, b"BBBBBBBBB")
}

fn use_after_free() -> Bug {
    bug("heap-use-after-free", 34, 1, 9282, b"FUZZ")
}

/// The `<li>` of the node with this label, up to the next node.
fn item<'a>(html: &'a str, label: &str) -> &'a str {
    let start = html.find(&format!(">{label}</code>")).unwrap_or_else(|| panic!("no node {label}"));
    let rest = &html[start..];
    &rest[..rest[1..].find("<li").map_or(rest.len(), |end| end + 1)]
}

/// The class of the `<li>` holding the node with this label.
fn class_of<'a>(html: &'a str, label: &str) -> &'a str {
    let before = &html[..html.find(&format!(">{label}</code>")).expect("no node")];
    let tag = &before[before.rfind("<li class=\"").expect("no <li>") + 11..];
    &tag[..tag.find('"').unwrap()]
}

#[test]
fn parse_tree_of_the_toy() {
    let nodes = parse_tree(TOY);
    let shape: Vec<(u32, usize, &str)> = nodes.iter().map(|n| (n.line, n.depth, n.label.as_str())).collect();
    assert_eq!(
        shape,
        [
            (22, 0, "data[0] == 'B'"),
            (24, 1, "len > 8"),
            (28, 0, "data[0] == 'F'"),
            (29, 1, "data[1] == 'U'"),
            (30, 2, "data[2] == 'Z'"),
            (31, 3, "data[3] == 'Z'"),
        ]
    );
}

#[test]
fn parse_tree_ignores_lines_that_are_not_ifs() {
    let source = "int main(void) {\n    // if (x) in a comment\n    while (x)\n        if (y)\n            z();\n}\n";
    let nodes = parse_tree(source);
    assert_eq!(nodes, [Node { line: 4, depth: 0, label: "y".into() }]);
}

#[test]
fn node_counts_use_the_first_guarded_line_after_the_if() {
    // Guards on lines 22, 24, 25, as in toy-cov: the B node (line 22)
    // counts line 24, which runs only when data[0] == 'B'.
    let nodes = &parse_tree(TOY)[..2];
    let guard_lines = [None, Some(22), Some(24), Some(25)];
    let edge = |hits, first_run| EdgeStat { hits, first_run };
    let edge_stats = [edge(0, None), edge(9282, Some(1)), edge(29, Some(39)), edge(3, Some(5684))];
    assert_eq!(node_counts(nodes, &guard_lines, &edge_stats), [(29, Some(39)), (3, Some(5684))]);
}

#[test]
fn node_counts_take_the_most_hits_and_earliest_run_on_a_line() {
    let nodes = [Node { line: 1, depth: 0, label: "x".into() }];
    let guard_lines = [None, Some(2), Some(2)];
    let edge_stats = [EdgeStat::default(), EdgeStat { hits: 5, first_run: Some(9) }, EdgeStat { hits: 7, first_run: Some(4) }];
    assert_eq!(node_counts(&nodes, &guard_lines, &edge_stats), [(7, Some(4))]);
}

#[test]
fn render_marks_unreached_nodes() {
    let nodes = parse_tree(TOY);
    let counts = [(29, Some(39)), (3, Some(5684)), (300, Some(4)), (40, Some(480)), (5, Some(3700)), (0, None)];
    let html = render(&header(), "toy.c", &nodes, &counts, &[overflow()]);
    assert_eq!(class_of(&html, "data[2] == 'Z'"), "reached");
    assert_eq!(class_of(&html, "data[3] == 'Z'"), "unreached");
}

#[test]
fn render_puts_bugs_on_their_nodes() {
    let nodes = parse_tree(TOY);
    let counts = [(29, Some(39)), (3, Some(5684)), (300, Some(4)), (40, Some(480)), (5, Some(3700)), (1, Some(9282))];
    let html = render(&header(), "toy.c", &nodes, &counts, &[overflow(), use_after_free()]);
    assert!(item(&html, "len &gt; 8").contains("heap-buffer-overflow"));
    assert!(item(&html, "data[3] == 'Z'").contains("heap-use-after-free"));
    assert!(!item(&html, "data[0] == 'B'").contains("&#10006;"));
    assert!(html.contains("2 distinct bugs"));
    assert!(html.contains("<code>toy.c:25</code>"));
    assert!(html.contains("<code>&quot;FUZZ&quot;</code> (4 B)"));
}

#[test]
fn render_notes_the_size_an_input_was_minimized_from() {
    let nodes = parse_tree(TOY);
    let minimized = Bug { minimized_from: Some(5), ..use_after_free() };
    let html = render(&header(), "toy.c", &nodes, &[(1, Some(1)); 6], &[minimized]);
    assert!(html.contains("<code>&quot;FUZZ&quot;</code> (4 B, from 5)"), "{html}");
}

#[test]
fn render_shows_a_bugs_other_inputs() {
    let nodes = parse_tree(TOY);
    let bug = Bug { others: vec![b"/*".to_vec(), b"a\"b".to_vec()], ..use_after_free() };
    let html = render(&header(), "toy.c", &nodes, &[(1, Some(1)); 6], &[bug]);
    assert!(html.contains("(4 B)<br>also <code>&quot;/*&quot;</code> (2 B)<br>also <code>"), "{html}");
    assert_eq!(html.matches("<tr><td>").count(), 1);
}

#[test]
fn render_with_one_bug_only() {
    // A run stopped by --duration before FUZZ was found.
    let nodes = parse_tree(TOY);
    let counts = [(29, Some(39)), (3, Some(5684)), (300, Some(4)), (40, Some(480)), (0, None), (0, None)];
    let html = render(&header(), "toy.c", &nodes, &counts, &[overflow()]);
    assert_eq!(html.matches("<tr><td>").count(), 1);
    assert!(html.contains("1 distinct bug<"));
    assert!(!html.contains("heap-use-after-free"));
}

#[test]
fn render_nests_lists_like_the_source() {
    let nodes = parse_tree(TOY);
    let html = render(&header(), "toy.c", &nodes, &[(1, Some(1)); 6], &[]);
    assert_eq!(html.matches("<ul").count(), html.matches("</ul>").count());
    assert_eq!(html.matches("<li").count(), html.matches("</li>").count());
    // The F chain is four levels deep below the root's list.
    let f_chain = &html[html.find(">data[0] == 'F'").unwrap()..];
    assert_eq!(f_chain.matches("<ul>").count(), 3);
}

#[test]
fn render_is_self_contained() {
    let html = render(&header(), "toy.c", &parse_tree(TOY), &[(0, None); 6], &[]);
    assert!(!html.contains("http"));
    assert!(!html.contains("<script"));
    assert!(!html.contains("<link"));
}

#[test]
fn render_escapes_html_and_shows_unprintable_bytes_as_hex_escapes() {
    let nodes = parse_tree(TOY);
    let odd = bug("heap-buffer-overflow", 25, 1, 7, b"FUZZ\xb6\x00\"\\<");
    let html = render(&header(), "<toy>.c", &nodes, &[(1, Some(1)); 6], &[odd]);
    assert!(html.contains("&lt;toy&gt;.c"));
    assert!(!html.contains("len > 8"));
    // FUZZ, then \xb6 \x00, then an escaped quote and backslash, then <.
    assert!(html.contains(r#"<code>&quot;FUZZ\xb6\x00\&quot;\\&lt;&quot;</code> (9 B)"#), "{html}");
}

#[test]
fn render_explains_the_tree_for_an_audience() {
    let nodes = parse_tree(TOY);
    let counts = [(29, Some(39)), (3, Some(5684)), (300, Some(4)), (40, Some(480)), (5, Some(3700)), (1, Some(9282))];
    let html = render(&header(), "toy.c", &nodes, &counts, &[overflow()]);
    assert!(html.contains("9282 inputs</span> <span class=\"note\">every input starts here; each branch below shows how many took it</span>"), "{html}");
    assert!(item(&html, "len &gt; 8").contains("first reached at run 5684"));
    assert!(!html.contains("first at run"));
}
#[test]
fn tree_model_from_parts_of_the_toy() {
    // toy-cov's real guard lines (Task 2's diagnostic), guard 1 to 15.
    let lines = [38, 21, 22, 22, 24, 25, 28, 28, 29, 29, 30, 30, 31, 31, 32];
    let guard_lines: Vec<Option<u32>> = std::iter::once(None).chain(lines.iter().map(|&l| Some(l))).collect();
    let tree = TreeModel::from_parts("toy.c", TOY, &guard_lines);
    assert_eq!(tree.source_name, "toy.c");
    assert_eq!(tree.nodes, parse_tree(TOY));
    assert_eq!(tree.node_guards, [vec![5], vec![6], vec![9, 10], vec![11, 12], vec![13, 14], vec![15]]);
}

#[test]
fn tree_model_counts_match_node_counts() {
    let lines = [38, 21, 22, 22, 24, 25, 28, 28, 29, 29, 30, 30, 31, 31, 32];
    let guard_lines: Vec<Option<u32>> = std::iter::once(None).chain(lines.iter().map(|&l| Some(l))).collect();
    let tree = TreeModel::from_parts("toy.c", TOY, &guard_lines);
    let edge_stats: Vec<EdgeStat> =
        (0..16).map(|g| EdgeStat { hits: 100 - g as u64, first_run: (g > 0).then_some(g as u64) }).collect();
    assert_eq!(tree.counts(&edge_stats), node_counts(&tree.nodes, &guard_lines, &edge_stats));
}

/// Guards 1 to 9 in parse (7 reached), 10 in print (never), 11 in free_all
/// (reached). Guard g is first reached on run g * 10.
fn functions() -> (FunctionTable, Vec<EdgeStat>) {
    let place = |function: &str| Some(Place { function: function.into(), file: "/x/toy.c".into(), line: Some(1) });
    let places: Vec<_> = (1..=11).map(|g| place(if g < 10 { "parse" } else if g == 10 { "print" } else { "free_all" })).collect();
    let edges = (0..12)
        .map(|g| match g {
            0 | 8 | 9 | 10 => EdgeStat::default(),
            g => EdgeStat { hits: 100 + g, first_run: Some(g * 10) },
        })
        .collect();
    (FunctionTable::from_places(&places), edges)
}

/// The table row of this function.
fn row<'a>(html: &'a str, function: &str) -> &'a str {
    let name = html.find(&format!("<code>{function}</code>")).unwrap_or_else(|| panic!("no row {function}: {html}"));
    let start = html[..name].rfind("<tr").expect("no <tr>");
    &html[start..start + html[start..].find("</tr>").unwrap()]
}

#[test]
fn table_shows_each_function() {
    let (table, edges) = functions();
    let html = render_table(&header(), &table, &edges, &[]);
    let parse = row(&html, "parse");
    assert!(parse.contains("████████░░") && parse.contains("78%"), "{parse}"); // 7 of 9
    assert!(parse.contains("<td>107</td>") && parse.contains("run 10<"), "{parse}");
    assert!(row(&html, "free_all").contains("██████████"));
    // Most reached first.
    let at = |name: &str| html.find(&format!("<code>{name}</code>")).unwrap();
    assert!(at("free_all") < at("parse") && at("parse") < at("print"));
    assert!(!html.contains("Paths through"));
}

#[test]
fn unreached_function_says_never() {
    let (table, edges) = functions();
    let html = render_table(&header(), &table, &edges, &[]);
    let print = row(&html, "print");
    assert!(print.starts_with("<tr class=\"unreached\">"), "{print}");
    assert!(print.contains("░░░░░░░░░░") && print.contains(" 0%") && print.contains("never"), "{print}");
}

#[test]
fn a_bar_is_empty_or_full_only_when_that_is_exact() {
    // 1 of 200 edges is not 0%, and 199 of 200 is not 100%.
    let places = vec![Some(Place { function: "big".into(), file: "/x/a.c".into(), line: Some(1) }); 200];
    let table = FunctionTable::from_places(&places);
    let edges = |n: usize| (0..=200).map(|g| EdgeStat { hits: (1..=n).contains(&g) as u64, first_run: None }).collect::<Vec<_>>();
    let one = render_table(&header(), &table, &edges(1), &[]);
    assert!(row(&one, "big").contains("█░░░░░░░░░") && row(&one, "big").contains(" 1%"), "{}", row(&one, "big"));
    let most = render_table(&header(), &table, &edges(199), &[]);
    assert!(row(&most, "big").contains("█████████░") && row(&most, "big").contains("99%"), "{}", row(&most, "big"));
}

#[test]
fn table_marks_the_bug_on_its_function() {
    let (table, edges) = functions();
    let html = render_table(&header(), &table, &edges, &[overflow()]);
    assert!(row(&html, "parse").contains("&#10006; heap-buffer-overflow"), "{html}");
    assert!(!row(&html, "free_all").contains("&#10006;"));
    // The crash table below is the same as with the tree.
    assert!(html.contains("1 distinct bug<") && html.contains("<code>toy.c:25</code>"));
}

#[test]
fn table_header_counts_functions_and_edges() {
    let (table, edges) = functions();
    let html = render_table(&header(), &table, &edges, &[]);
    assert!(html.contains("Functions of toy.c"), "{html}");
    assert!(html.contains("2 of 3 functions reached"), "{html}");
    assert!(html.contains("8 of 11 edges (73%)"), "{html}");
}

#[test]
fn table_says_when_edges_belong_to_no_known_function() {
    // The top of the page counts every edge; the table can only count those
    // with debug info. If they differ, the page says why (ISSUE-0009).
    let (table, edges) = functions(); // 11 edges
    let with = |edges_total| render_table(&Header { edges_total, ..header() }, &table, &edges, &[]);
    assert!(with(13).contains("2 edges in no known function"), "{}", with(13));
    assert!(with(12).contains("1 edge in no known function"), "{}", with(12));
    assert!(!with(11).contains("no known function"), "{}", with(11));
}

#[test]
fn table_names_the_file_only_when_there_are_several() {
    let (table, edges) = functions();
    assert!(!row(&render_table(&header(), &table, &edges, &[]), "parse").contains("toy.c"));
    let place = |file: &str| Some(Place { function: "init".into(), file: file.into(), line: Some(1) });
    let table = FunctionTable::from_places(&[place("/x/a.c"), place("/x/b.c")]);
    let html = render_table(&header(), &table, &[EdgeStat::default(); 3], &[]);
    assert!(html.contains(">a.c<") && html.contains(">b.c<"), "{html}");
}

#[test]
fn table_escapes_names() {
    let table = FunctionTable::from_places(&[Some(Place { function: "<b>".into(), file: "/x/a&b.c".into(), line: Some(1) })]);
    let html = render_table(&header(), &table, &[EdgeStat::default(); 2], &[]);
    assert!(html.contains("&lt;b&gt;") && !html.contains("<b>"), "{html}");
    assert!(html.contains("a&amp;b.c"), "{html}");
}

/// targets/toy/toy-cov, built with make.
fn toy_cov() -> PathBuf {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../targets/toy");
    let ok = Command::new("make").arg("-s").arg("-C").arg(&dir).arg("toy-cov")
        .status().expect("could not run make").success();
    assert!(ok, "building toy-cov failed");
    dir.join("toy-cov")
}

#[test]
fn symbolize_maps_toy_guards_to_toy_lines() {
    let binary = toy_cov();
    let target = ForkserverTarget::start(vec![binary.display().to_string()], Duration::from_secs(5), None).unwrap();
    let places = symbolize(&binary, target.guard_offsets()).unwrap();
    assert_eq!(places.len(), target.guard_offsets().len());

    let lines: Vec<u32> = places
        .iter()
        .map(|place| {
            let place = place.as_ref().expect("a guard with no source line");
            assert!(place.file.ends_with("/toy.c"), "{}", place.file);
            place.line.expect("no line")
        })
        .collect();
    let functions: BTreeSet<&str> = places.iter().flatten().map(|place| place.function.as_str()).collect();
    assert_eq!(functions, BTreeSet::from(["main", "parse"]));

    // Every if has a guarded line after it, inside its block: the line its
    // count comes from (24 for B, 25 for len > 8, then 29 to 32 for FUZZ).
    let source = std::fs::read_to_string(binary.with_file_name("toy.c")).unwrap();
    let first_after: Vec<u32> = parse_tree(&source)
        .iter()
        .map(|node| *lines.iter().filter(|&&line| line > node.line).min().unwrap())
        .collect();
    assert_eq!(first_after, [24, 25, 29, 30, 31, 32]);
}

#[test]
fn symbolize_of_a_missing_binary_is_an_error() {
    assert!(symbolize(Path::new("/no/such/binary"), &[0x10]).is_err());
}
