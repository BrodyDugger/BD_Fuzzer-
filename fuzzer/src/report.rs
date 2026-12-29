// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The HTML report: how much of the target was reached, and the crash triage
//! table. Coverage is a table of functions, or for toy targets (every branch
//! an `if` on its own line, nested by 4-space indentation) a branch tree with
//! how many inputs went down each branch.

use crate::functions::FunctionTable;
use crate::guided::{EdgeStat, GuidedStats};
use crate::triage::Bug;
use crate::view::View;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};

/// Where in the target's source an instruction is.
#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub function: String,
    pub file: String,
    /// `None` for code the compiler made itself, which is on no one line.
    pub line: Option<u32>,
}

/// One `if` in the source.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub line: u32,
    /// 0 for the outermost `if`s.
    pub depth: usize,
    /// The condition, without a leading length check such as `len >= 2 && `.
    pub label: String,
}

/// What the report says about the run as a whole.
#[derive(Debug, Clone)]
pub struct Header {
    pub seed: u64,
    pub command: Vec<String>,
    pub runs: u64,
    pub secs: f64,
    pub edges_covered: usize,
    pub edges_total: usize,
}

/// The toy's branch tree, worked out once from the binary and its source:
/// before fuzzing for `--live`, after it for a plain guided run.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeModel {
    /// The source file's name, as the report's title shows it ("toy.c").
    pub source_name: String,
    pub nodes: Vec<Node>,
    /// For each node, the guards on its counting line (the first guarded
    /// line after its `if`); a node is hit when any of them is.
    pub node_guards: Vec<Vec<usize>>,
}

impl TreeModel {
    /// The tree from a source file's text and each guard's line in it
    /// (`guard_lines[g]` for guard `g`, index 0 unused).
    pub fn from_parts(source_name: &str, source: &str, guard_lines: &[Option<u32>]) -> TreeModel {
        let nodes = parse_tree(source);
        let node_guards = counting_guards(&nodes, guard_lines);
        TreeModel { source_name: source_name.to_string(), nodes, node_guards }
    }

    /// Each node's (inputs that took it, first run that did).
    pub fn counts(&self, edge_stats: &[EdgeStat]) -> Vec<(u64, Option<u64>)> {
        self.node_guards.iter().map(|guards| count_guards(guards, edge_stats)).collect()
    }
}

/// Writes `out/report.html` for a finished guided run.
pub fn write_report(out: &Path, header: &Header, view: &View, guided: &GuidedStats) -> io::Result<()> {
    let bugs = guided.triage.bugs();
    let html = match view {
        View::Tree(tree) => render(header, &tree.source_name, &tree.nodes, &tree.counts(&guided.edge_stats), bugs),
        View::Table(table) => render_table(header, table, &guided.edge_stats, bugs),
    };
    fs::create_dir_all(out)?;
    fs::write(out.join("report.html"), html)
}

/// The function, source file and line of each offset in `binary`, by running
/// `llvm-symbolizer` once for all of them. `None` where there is no debug info.
pub fn symbolize(binary: &Path, offsets: &[u64]) -> io::Result<Vec<Option<Place>>> {
    let mut child = Command::new("llvm-symbolizer")
        .arg(format!("--obj={}", binary.display()))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| io::Error::new(err.kind(), format!("cannot run llvm-symbolizer: {err}")))?;
    let mut stdin = child.stdin.take().expect("stdin was piped");
    for offset in offsets {
        writeln!(stdin, "0x{offset:x}")?;
    }
    drop(stdin); // EOF: llvm-symbolizer answers and exits
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!("llvm-symbolizer failed: {}", output.status)));
    }
    // One block per offset, separated by a blank line: "function\nfile:line:column".
    let text = String::from_utf8_lossy(&output.stdout);
    let places: Vec<Option<Place>> = text
        .split("\n\n")
        .filter(|block| !block.trim().is_empty())
        .map(|block| {
            let mut lines = block.lines();
            let (function, place) = (lines.next()?, lines.next()?);
            let mut parts = place.rsplitn(3, ':');
            let (_column, line, file) = (parts.next()?, parts.next()?, parts.next()?);
            // "??" is no debug info; line 0 is code the compiler made itself.
            let known = function != "??" && file != "??";
            let line = line.parse().ok().filter(|&line| line > 0);
            known.then(|| Place { function: function.to_string(), file: file.to_string(), line })
        })
        .collect();
    if places.len() != offsets.len() {
        return Err(io::Error::other(format!("llvm-symbolizer answered {} of {} offsets", places.len(), offsets.len())));
    }
    Ok(places)
}

/// One node per line that is an `if`, in source order.
pub fn parse_tree(source: &str) -> Vec<Node> {
    let mut nodes = Vec::new();
    for (index, text) in source.lines().enumerate() {
        let trimmed = text.trim_start();
        let Some(rest) = trimmed.strip_prefix("if (") else { continue };
        let Some(condition) = up_to_matching_paren(rest) else { continue };
        nodes.push(Node {
            line: index as u32 + 1,
            depth: (text.len() - trimmed.len()) / 4,
            label: without_length_check(condition).to_string(),
        });
    }
    let shallowest = nodes.iter().map(|node| node.depth).min().unwrap_or(0);
    for node in &mut nodes {
        node.depth -= shallowest;
    }
    nodes
}

/// The text before the `)` that closes an already-open `(`.
fn up_to_matching_paren(text: &str) -> Option<&str> {
    let mut open = 1;
    for (at, c) in text.char_indices() {
        match c {
            '(' => open += 1,
            ')' => {
                open -= 1;
                if open == 0 {
                    return Some(&text[..at]);
                }
            }
            _ => {}
        }
    }
    None
}

/// `len >= 2 && data[1] == 'U'` -> `data[1] == 'U'`. A condition that is only
/// a length check (`len > 8`) is kept whole.
fn without_length_check(condition: &str) -> &str {
    match condition.split_once(" && ") {
        Some((first, rest)) if first.starts_with("len ") => rest,
        _ => condition,
    }
}

/// /// Each node's (inputs that took it, first run that did). A node counts the
/// guards on the first line after its `if` that has any guard: that code
/// runs only when the condition is true. `guard_lines[g]` is guard `g`'s
/// source line (index 0 unused), lined up with `edge_stats`.
pub fn node_counts(nodes: &[Node], guard_lines: &[Option<u32>], edge_stats: &[EdgeStat]) -> Vec<(u64, Option<u64>)> {
    counting_guards(nodes, guard_lines).iter().map(|guards| count_guards(guards, edge_stats)).collect()
}

/// For each node, the guards on its counting line: the first line after its
/// `if` that has any guard.
fn counting_guards(nodes: &[Node], guard_lines: &[Option<u32>]) -> Vec<Vec<usize>> {
    nodes
        .iter()
        .map(|node| {
            let Some(body) = guard_lines.iter().flatten().copied().filter(|&line| line > node.line).min() else {
                return Vec::new();
            };
            (0..guard_lines.len()).filter(|&guard| guard_lines[guard] == Some(body)).collect()
        })
        .collect()
}

/// The most hits and the earliest first run among these guards.
fn count_guards(guards: &[usize], edge_stats: &[EdgeStat]) -> (u64, Option<u64>) {
    guards.iter().filter_map(|&guard| edge_stats.get(guard)).fold((0, None), |(hits, first), edge| {
        let first = match (first, edge.first_run) {
            (Some(a), Some(b)) => Some(u64::min(a, b)),
            (a, b) => a.or(b),
        };
        (hits.max(edge.hits), first)
    })
}

/// The whole report as one self-contained HTML page: no scripts, no
/// network, opens from disk. `counts[i]` belongs to `nodes[i]`.
pub fn render(header: &Header, source_name: &str, nodes: &[Node], counts: &[(u64, Option<u64>)], bugs: &[Bug]) -> String {
    page(header, &tree_section(header, source_name, nodes, counts, bugs), bugs)
}

/// Like `render`, with the function table in place of the tree.
pub fn render_table(header: &Header, table: &FunctionTable, edge_stats: &[EdgeStat], bugs: &[Bug]) -> String {
    page(header, &table_section(header, table, edge_stats, bugs), bugs)
}

/// The page around a coverage section: the run above it, the crashes below.
fn page(header: &Header, coverage: &str, bugs: &[Bug]) -> String {
    let mut html = String::new();
    let rate = if header.secs > 0.0 { header.runs as f64 / header.secs } else { 0.0 };
    let _ = write!(
        html,
        "<!doctype html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n\
         <title>dumbfuzz report</title>\n<style>{STYLE}</style>\n</head>\n<body>\n\
         <h1>dumbfuzz report</h1>\n\
         <p class=\"run\">seed {} &middot; <code>{}</code> &middot; {} runs in {:.1} s ({:.0}/sec) &middot; edges {}/{}</p>\n",
        header.seed,
        escape(&header.command.join(" ")),
        header.runs,
        header.secs,
        rate,
        header.edges_covered,
        header.edges_total,
    );
    html.push_str(coverage);

    let total: u64 = bugs.iter().map(|bug| bug.count).sum();
    let _ = write!(
        html,
        "<h2>Crashes: {total} total, {} distinct bug{}</h2>\n<table>\n\
         <tr><th>#</th><th>bug</th><th>where</th><th>count</th><th>first found</th><th>example input</th></tr>\n",
        bugs.len(),
        if bugs.len() == 1 { "" } else { "s" },
    );
    for (index, bug) in bugs.iter().enumerate() {
        let place = match &bug.location {
            Some((file, line)) => format!("{}:{line}", file.rsplit('/').next().unwrap_or(file)),
            None => "?".to_string(),
        };
        let size = match bug.minimized_from {
            Some(original) => format!("{} B, from {original}", bug.shortest.len()),
            None => format!("{} B", bug.shortest.len()),
        };
        let others: String = bug
            .others
            .iter()
            .map(|input| format!("<br>also <code>{}</code> ({} B)", escape(&show_input(input)), input.len()))
            .collect();
        let _ = write!(
            html,
            "<tr><td>{}</td><td>{}</td><td><code>{}</code></td><td>{}</td><td>run {}</td><td><code>{}</code> ({size}){others}</td></tr>\n",
            index + 1,
            escape(&bug.bug_type),
            escape(&place),
            bug.count,
            bug.first_run,
            escape(&show_input(&bug.shortest)),
        );
    }
    html.push_str("</table>\n</body>\n</html>\n");
    html
}

/// The branch tree, with the inputs that took each branch.
fn tree_section(header: &Header, source_name: &str, nodes: &[Node], counts: &[(u64, Option<u64>)], bugs: &[Bug]) -> String {
    let mut html = String::new();
    let _ = write!(
        html,
        "<h2>Paths through {name}</h2>\n<ul class=\"tree\">\n<li><span class=\"label\">{name}</span> \
         <span class=\"count\">{} inputs</span> <span class=\"note\">every input starts here; \
         each branch below shows how many took it</span>\n",
        header.runs,
        name = escape(source_name),
    );
    let mut depth = 0; // how many <ul> are open below the root
    for (index, node) in nodes.iter().enumerate() {
        // Close lists until we are at this node's parent, or open one under it.
        while depth > node.depth + 1 {
            html.push_str("</li>\n</ul>\n");
            depth -= 1;
        }
        if depth == node.depth + 1 {
            html.push_str("</li>\n");
        } else {
            html.push_str("<ul>\n");
            depth += 1;
        }
        let (hits, first) = counts[index];
        let class = if hits == 0 { "unreached" } else { "reached" };
        let _ = write!(html, "<li class=\"{class}\"><code class=\"label\">{}</code> <span class=\"count\">{hits}</span>", escape(&node.label));
        if let Some(run) = first {
            let _ = write!(html, " <span class=\"first\">first reached at run {run}</span>");
        }
        for bug in bugs.iter().filter(|bug| node_of(nodes, bug) == Some(index)) {
            let _ = write!(html, " <span class=\"bug\">&#10006; {} &times;{}</span>", escape(&bug.bug_type), bug.count);
        }
        html.push('\n');
    }
    for _ in 0..depth {
        html.push_str("</li>\n</ul>\n");
    }
    html.push_str("</li>\n</ul>\n");
    html
}

/// Every function, the most reached first, with how much of it was reached.
fn table_section(header: &Header, table: &FunctionTable, edge_stats: &[EdgeStat], bugs: &[Bug]) -> String {
    let rows = table.rows(edge_stats, bugs);
    let (reached, total) = rows.iter().fold((0, 0), |(reached, total), row| (reached + row.reached, total + row.total));
    // The top of the page counts these; no row here can.
    let unknown = match header.edges_total.saturating_sub(total) {
        0 => String::new(),
        1 => " &middot; 1 edge in no known function".to_string(),
        n => format!(" &middot; {n} edges in no known function"),
    };
    let several_files = table.functions.iter().any(|function| function.file != table.functions[0].file);
    let mut html = String::new();
    let _ = write!(
        html,
        "<h2>Functions of {}</h2>\n<p>{} of {} functions reached &middot; {reached} of {total} edges ({}%){unknown}</p>\n<table>\n\
         <tr><th>function</th><th>reached</th><th>inputs</th><th>first reached</th><th>bugs</th></tr>\n",
        escape(&table.source_name),
        rows.iter().filter(|row| row.reached > 0).count(),
        rows.len(),
        share_of(reached, total, 100),
    );
    for row in &rows {
        let function = &table.functions[row.function];
        let class = if row.reached == 0 { "unreached" } else { "reached" };
        let _ = write!(html, "<tr class=\"{class}\"><td><code>{}</code>", escape(&function.name));
        if several_files {
            let file = function.file.rsplit('/').next().unwrap_or(&function.file);
            let _ = write!(html, " <span class=\"note\">{}</span>", escape(file));
        }
        let first = row.first_run.map_or("never".to_string(), |run| format!("run {run}"));
        let _ = write!(
            html,
            "</td><td><code>{}</code> {}%</td><td>{}</td><td>{first}</td><td>",
            bar(row.reached, row.total),
            share_of(row.reached, row.total, 100),
            row.inputs,
        );
        for bug in &row.bugs {
            let _ = write!(html, "<span class=\"bug\">&#10006; {}</span>", escape(bug));
        }
        html.push_str("</td></tr>\n");
    }
    html.push_str("</table>\n");
    html
}

/// `reached` of `total` as a bar of 10 blocks.
pub(crate) fn bar(reached: usize, total: usize) -> String {
    let full = share_of(reached, total, 10);
    format!("{}{}", "█".repeat(full), "░".repeat(10 - full))
}

/// `reached / total` on a scale of 0 to `scale`, rounded, but 0 only if
/// nothing was reached and `scale` only if everything was.
pub(crate) fn share_of(reached: usize, total: usize, scale: usize) -> usize {
    if reached == 0 {
        0
    } else if reached >= total {
        scale
    } else {
        ((reached * scale + total / 2) / total).clamp(1, scale - 1)
    }
}

/// The node a bug is drawn on: the last `if` at or before its crash line.
pub(crate) fn node_of(nodes: &[Node], bug: &Bug) -> Option<usize> {
    let (_, line) = bug.location.as_ref()?;
    nodes.iter().rposition(|node| node.line <= *line)
}

/// An input as quoted text: printable bytes as themselves, others (and `\\`
/// and `"`) escaped, so `FUZZ\xb6` still reads as FUZZ.
pub(crate) fn show_input(input: &[u8]) -> String {
    let mut text = String::from("\"");
    for &byte in input {
        match byte {
            b'\\' => text.push_str("\\\\"),
            b'"' => text.push_str("\\\""),
            0x20..=0x7e => text.push(byte as char),
            _ => {
                let _ = write!(text, "\\x{byte:02x}");
            }
        }
    }
    text.push('"');
    text
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

const STYLE: &str = "
body { font-family: system-ui, sans-serif; margin: 2rem; color: #1d1d1f; background: #fff; }
code { font-family: ui-monospace, monospace; }
.run { color: #555; }
ul.tree, ul.tree ul { list-style: none; padding-left: 1.5rem; border-left: 2px solid #ddd; }
ul.tree { border-left: none; padding-left: 0; }
ul.tree li { margin: 0.3rem 0; }
.label { font-weight: 600; }
.count { color: #0a58ca; margin-left: 0.5rem; }
.first { color: #777; font-size: 0.9em; margin-left: 0.5rem; }
.note { color: #777; font-size: 0.9em; margin-left: 0.5rem; font-style: italic; }
.unreached, .unreached .count { color: #aaa; }
.bug { color: #b00020; font-weight: 600; margin-left: 0.5rem; }
table { border-collapse: collapse; margin-top: 0.5rem; }
th, td { border: 1px solid #ddd; padding: 0.3rem 0.6rem; text-align: left; }
th { background: #f5f5f7; }
";
