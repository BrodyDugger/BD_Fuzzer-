// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The live view: the target's coverage drawn in the terminal while a guided
//! run goes, as the toy's branch tree or a table of functions. It grows as
//! code is reached, with the latest input at each place.

use crate::functions::{FunctionTable, Row};
use crate::guided::{GuidedStats, RunView};
use crate::report::{bar, node_of, share_of, show_input, TreeModel};
use crate::view::View;
use std::collections::HashSet;
use std::fmt::Write as _;
use std::io::{self, Write};
use std::time::{Duration, Instant};

pub const HIDE_CURSOR: &str = "\x1b[?25l";
pub const SHOW_CURSOR: &str = "\x1b[?25h";
/// Cursor to the top left, then clear the screen: each frame replaces the last.
pub const CLEAR: &str = "\x1b[H\x1b[2J";
/// Long lines are cut at the edge, not wrapped, and back: a wrapped line would
/// make a frame taller than the terminal.
const NO_WRAP: &str = "\x1b[?7l";
const WRAP: &str = "\x1b[?7h";
const GREEN: &str = "\x1b[1;32m";
const RED: &str = "\x1b[1;31m";
const RESET: &str = "\x1b[0m";

/// How long a newly reached branch or function stays green.
const HIGHLIGHT: Duration = Duration::from_secs(1);
/// The least time between two frames (at most 10 a second).
const FRAME_GAP: Duration = Duration::from_millis(100);
/// Inputs longer than this many bytes are cut, with `…`.
const INPUT_WIDTH: usize = 16;
const DEFAULT_ROWS: usize = 24;

/// What a live view remembers between frames about each of its items (the
/// map's branches, the table's functions).
struct Tracker {
    /// Per item: the guards that mean it was reached.
    guards: Vec<Vec<usize>>,
    /// Per item: the latest input that reached it.
    latest: Vec<Option<Vec<u8>>>,
    /// Per item: when it was first reached.
    reached_at: Vec<Option<Instant>>,
    last_frame: Option<Instant>,
}

impl Tracker {
    fn new(guards: Vec<Vec<usize>>) -> Tracker {
        let items = guards.len();
        Tracker { guards, latest: vec![None; items], reached_at: vec![None; items], last_frame: None }
    }

    /// Notes which items this run reached, and its input on each.
    fn update(&mut self, run: &RunView, now: Instant) {
        for (item, guards) in self.guards.iter().enumerate() {
            if guards.iter().any(|&guard| run.coverage.get(guard).is_some_and(|&hit| hit != 0)) {
                self.latest[item] = Some(run.input.to_vec());
                self.reached_at[item].get_or_insert(now);
            }
        }
    }

    /// True at most once every `FRAME_GAP`, so drawing cannot slow the run.
    fn should_draw(&mut self, now: Instant) -> bool {
        if self.last_frame.is_some_and(|last| now.duration_since(last) < FRAME_GAP) {
            return false;
        }
        self.last_frame = Some(now);
        true
    }

    fn reached(&self, item: usize) -> bool {
        self.reached_at[item].is_some()
    }

    /// True for `HIGHLIGHT` after the item was first reached.
    fn is_new(&self, item: usize, now: Instant) -> bool {
        self.reached_at[item].is_some_and(|at| now.duration_since(at) < HIGHLIGHT)
    }

    fn latest_input(&self, item: usize) -> String {
        self.latest[item].as_deref().map(cut_input).unwrap_or_default()
    }
}

/// The line at the top of every frame.
fn header(seed: u64, stats: &GuidedStats, elapsed: Duration) -> String {
    let secs = elapsed.as_secs_f64();
    let rate = if secs > 0.0 { stats.stats.execs as f64 / secs } else { 0.0 };
    format!(
        "dumbfuzz  seed {seed}   {} runs   {rate:.0}/sec   edges {}/{}   {} crashes",
        stats.stats.execs, stats.edges_covered, stats.edges_total, stats.stats.crashes,
    )
}

/// The branch tree in the terminal: the branches reached so far, with the
/// latest input on each.
pub struct LiveMap {
    tree: TreeModel,
    seed: u64,
    tracker: Tracker,
}

impl LiveMap {
    pub fn new(tree: TreeModel, seed: u64) -> LiveMap {
        let tracker = Tracker::new(tree.node_guards.clone());
        LiveMap { tree, seed, tracker }
    }

    /// Notes which branches this run went down, and its input on each.
    pub fn update(&mut self, _stats: &GuidedStats, run: &RunView, now: Instant) {
        self.tracker.update(run, now);
    }

    /// True at most once every `FRAME_GAP`, so drawing cannot slow the run.
    pub fn should_draw(&mut self, now: Instant) -> bool {
        self.tracker.should_draw(now)
    }

    /// One frame: the header, then the root and every reached branch.
    pub fn frame(&self, stats: &GuidedStats, now: Instant, elapsed: Duration) -> String {
        let mut text = format!("{}\n\n{}\n", header(self.seed, stats, elapsed), self.tree.source_name);
        let counts = self.tree.counts(&stats.edge_stats);
        let nodes = &self.tree.nodes;
        let shown: Vec<usize> = (0..nodes.len()).filter(|&node| self.tracker.reached(node)).collect();
        for (position, &node) in shown.iter().enumerate() {
            let depth = nodes[node].depth;
            // Does a later shown branch sit at this level, under the same
            // parent? Then this level's line carries on below.
            let later_at = |level: usize| {
                shown[position + 1..].iter().map(|&n| nodes[n].depth).find(|&d| d <= level) == Some(level)
            };
            let mut prefix = String::from(" ");
            for level in 0..depth {
                prefix.push_str(if later_at(level) { "│     " } else { "      " });
            }
            let corner = if later_at(depth) { "├" } else { "└" };
            let new = self.tracker.is_new(node, now);
            let input = self.tracker.latest_input(node);
            let mut line = format!("{corner}── {}    {}    {input}", nodes[node].label, counts[node].0);
            if new {
                line = format!("{GREEN}{line}   ← new{RESET}");
            }
            for bug in stats.triage.bugs().iter().filter(|bug| node_of(nodes, bug) == Some(node)) {
                let _ = write!(line, "   {RED}✖ {}{RESET}", bug.bug_type);
            }
            let _ = writeln!(text, "{prefix}{line}");
        }
        text
    }
}

/// The function table in the terminal: the functions reached so far, with the
/// latest input in each.
pub struct LiveTable {
    table: FunctionTable,
    seed: u64,
    tracker: Tracker,
}

impl LiveTable {
    pub fn new(table: FunctionTable, seed: u64) -> LiveTable {
        let tracker = Tracker::new(table.functions.iter().map(|function| function.guards.clone()).collect());
        LiveTable { table, seed, tracker }
    }

    /// Notes which functions this run reached, and its input in each.
    pub fn update(&mut self, _stats: &GuidedStats, run: &RunView, now: Instant) {
        self.tracker.update(run, now);
    }

    /// True at most once every `FRAME_GAP`, so drawing cannot slow the run.
    pub fn should_draw(&mut self, now: Instant) -> bool {
        self.tracker.should_draw(now)
    }

    /// One frame of at most `rows - 1` lines, for a terminal `rows` high: the
    /// header, then every reached function in the report's order. If they do
    /// not all fit, those with a bug are kept first, then the new ones.
    pub fn frame(&self, stats: &GuidedStats, now: Instant, elapsed: Duration, rows: usize) -> String {
        let height = rows.saturating_sub(1);
        let mut shown = self.table.rows(&stats.edge_stats, stats.triage.bugs());
        shown.retain(|row| self.tracker.reached(row.function));
        let title = format!("{}   {} of {} functions", self.table.source_name, shown.len(), self.table.functions.len());
        let mut lines = vec![header(self.seed, stats, elapsed), String::new(), title];

        let room = height.saturating_sub(lines.len());
        let mut hidden = 0;
        if shown.len() > room {
            let room = room.saturating_sub(1); // the last line says how many are hidden
            hidden = shown.len() - room;
            let mut by_need: Vec<usize> = (0..shown.len()).collect();
            by_need.sort_by_key(|&at| (shown[at].bugs.is_empty(), !self.tracker.is_new(shown[at].function, now)));
            let keep: HashSet<usize> = by_need.into_iter().take(room).collect();
            let mut at = 0..;
            shown.retain(|_| keep.contains(&at.next().expect("endless")));
        }

        let width = shown.iter().map(|row| self.name(row).chars().count()).max().unwrap_or(0);
        lines.extend(shown.iter().map(|row| self.line(row, width, now)));
        if hidden > 0 {
            lines.push(format!(" … {hidden} more not shown"));
        }
        lines.truncate(height);
        let body: String = lines.iter().map(|line| format!("{line}\n")).collect();
        format!("{NO_WRAP}{body}{WRAP}")
    }

    fn name(&self, row: &Row) -> &str {
        &self.table.functions[row.function].name
    }

    /// One function's line, its name padded to `width`.
    fn line(&self, row: &Row, width: usize, now: Instant) -> String {
        let mut line = format!(
            " {:width$}  {} {:>3}%  {:>8}",
            self.name(row),
            bar(row.reached, row.total),
            share_of(row.reached, row.total, 100),
            row.inputs,
        );
        // Before the input: the end of a long line may be cut off.
        for bug in &row.bugs {
            let _ = write!(line, "   {RED}✖ {bug}{RESET}");
        }
        let input = self.tracker.latest_input(row.function);
        if self.tracker.is_new(row.function, now) {
            let _ = write!(line, "   {GREEN}← new   {input}{RESET}");
        } else {
            let _ = write!(line, "   {input}");
        }
        line
    }
}

/// The live view of a target: the map or the table, as its `View` says.
pub enum LiveView {
    Map(LiveMap),
    Table(LiveTable),
}

impl LiveView {
    pub fn new(view: &View, seed: u64) -> LiveView {
        match view {
            View::Tree(tree) => LiveView::Map(LiveMap::new(tree.clone(), seed)),
            View::Table(table) => LiveView::Table(LiveTable::new(table.clone(), seed)),
        }
    }

    pub fn update(&mut self, stats: &GuidedStats, run: &RunView, now: Instant) {
        match self {
            LiveView::Map(map) => map.update(stats, run, now),
            LiveView::Table(table) => table.update(stats, run, now),
        }
    }

    pub fn should_draw(&mut self, now: Instant) -> bool {
        match self {
            LiveView::Map(map) => map.should_draw(now),
            LiveView::Table(table) => table.should_draw(now),
        }
    }

    /// One frame, for the terminal as high as it is now.
    pub fn frame(&self, stats: &GuidedStats, now: Instant, elapsed: Duration) -> String {
        match self {
            LiveView::Map(map) => map.frame(stats, now, elapsed),
            LiveView::Table(table) => table.frame(stats, now, elapsed, terminal_rows()),
        }
    }
}

/// How many rows the terminal on stderr has; `DEFAULT_ROWS` if it won't say.
pub fn terminal_rows() -> usize {
    // SAFETY: TIOCGWINSZ only fills in the winsize it is given.
    let size = unsafe {
        let mut size: libc::winsize = std::mem::zeroed();
        (libc::ioctl(libc::STDERR_FILENO, libc::TIOCGWINSZ, &mut size) == 0).then_some(size)
    };
    size.map(|size| size.ws_row as usize).filter(|&rows| rows > 0).unwrap_or(DEFAULT_ROWS)
}

/// An input as the report shows it, cut to `INPUT_WIDTH` bytes.
fn cut_input(input: &[u8]) -> String {
    if input.len() > INPUT_WIDTH {
        format!("{}…", show_input(&input[..INPUT_WIDTH]))
    } else {
        show_input(input)
    }
}

/// Hides the cursor while it lives; shows it and resets colour when dropped,
/// whichever way the run ends.
pub struct TerminalGuard<W: Write> {
    out: W,
}

impl<W: Write> TerminalGuard<W> {
    pub fn new(mut out: W) -> io::Result<TerminalGuard<W>> {
        out.write_all(HIDE_CURSOR.as_bytes())?;
        out.flush()?;
        Ok(TerminalGuard { out })
    }

    /// Where frames are written.
    pub fn out(&mut self) -> &mut W {
        &mut self.out
    }
}

impl<W: Write> Drop for TerminalGuard<W> {
    fn drop(&mut self) {
        // Ignored: nothing useful to do if the terminal is gone.
        let _ = write!(self.out, "{SHOW_CURSOR}{RESET}");
        let _ = self.out.flush();
    }
}
