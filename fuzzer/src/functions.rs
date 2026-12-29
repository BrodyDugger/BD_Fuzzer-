// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Coverage by function: how much of each of the target's functions was
//! reached. Works for any C program, unlike the toy's branch tree.

use crate::guided::EdgeStat;
use crate::report::Place;
use crate::triage::Bug;

/// One function of the target and the guards inside it.
#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    pub name: String,
    /// With `name`, what identifies it: two files can each have a `static`
    /// function of the same name.
    pub file: String,
    pub guards: Vec<usize>,
}

/// The target's functions, worked out once from where its guards are.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionTable {
    /// The name of the file most guards are in, for the title.
    pub source_name: String,
    pub functions: Vec<Function>,
}

/// What one function's line of the table says.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Index into `FunctionTable::functions`.
    pub function: usize,
    /// How many of its `total` edges were reached.
    pub reached: usize,
    pub total: usize,
    /// The most hits on any one of its edges.
    pub inputs: u64,
    pub first_run: Option<u64>,
    /// The types of the bugs that crashed in it.
    pub bugs: Vec<String>,
}

impl FunctionTable {
    /// `places[0]` is guard 1's. A guard with no place is left out.
    pub fn from_places(places: &[Option<Place>]) -> FunctionTable {
        let mut functions: Vec<Function> = Vec::new();
        for (index, place) in places.iter().enumerate() {
            let Some(place) = place else { continue };
            let guard = index + 1;
            match functions.iter_mut().find(|f| f.name == place.function && f.file == place.file) {
                Some(function) => function.guards.push(guard),
                None => functions.push(Function {
                    name: place.function.clone(),
                    file: place.file.clone(),
                    guards: vec![guard],
                }),
            }
        }
        let mut table = FunctionTable { source_name: String::new(), functions };
        table.source_name = table.main_file().rsplit('/').next().unwrap_or_default().to_string();
        table
    }

    /// The path of the file most guards are in; empty if there are none.
    pub fn main_file(&self) -> &str {
        let guards_in = |file: &str| self.functions.iter().filter(|f| f.file == file).map(|f| f.guards.len()).sum::<usize>();
        self.functions.iter().map(|f| f.file.as_str()).max_by_key(|file| guards_in(file)).unwrap_or_default()
    }

    /// One row per function: the largest share reached first, then by name.
    pub fn rows(&self, edge_stats: &[EdgeStat], bugs: &[Bug]) -> Vec<Row> {
        let mut rows: Vec<Row> = self
            .functions
            .iter()
            .enumerate()
            .map(|(index, function)| {
                let edges = || function.guards.iter().filter_map(|&guard| edge_stats.get(guard));
                Row {
                    function: index,
                    reached: edges().filter(|edge| edge.hits > 0).count(),
                    total: function.guards.len(),
                    inputs: edges().map(|edge| edge.hits).max().unwrap_or(0),
                    first_run: edges().filter_map(|edge| edge.first_run).min(),
                    bugs: bugs.iter().filter(|bug| crashed_in(bug, function)).map(|bug| bug.bug_type.clone()).collect(),
                }
            })
            .collect();
        rows.sort_by(|a, b| {
            // a/b > c/d without fractions: a*d > c*b.
            let by_share = (b.reached * a.total).cmp(&(a.reached * b.total));
            let key = |row: &Row| (&self.functions[row.function].name, &self.functions[row.function].file);
            by_share.then_with(|| key(a).cmp(&key(b)))
        });
        rows
    }
}

/// True if the bug's crash location is in this function.
fn crashed_in(bug: &Bug, function: &Function) -> bool {
    let file = bug.location.as_ref().map(|(file, _)| file);
    bug.function.as_ref() == Some(&function.name) && file == Some(&function.file)
}
