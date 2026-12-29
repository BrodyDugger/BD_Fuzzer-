// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! How a target's coverage is shown: as a branch tree if its source asks for
//! one, as a table of functions otherwise.

use crate::functions::FunctionTable;
use crate::report::{symbolize, TreeModel};
use std::fs;
use std::io;
use std::path::Path;

/// In a comment in the target's source, asks for the branch tree. Only for
/// toy-style files: every branch an `if` on its own line, nested by 4 spaces.
pub const TREE_MARKER: &str = "dumbfuzz: branch-tree";

/// Worked out once from the binary and its source.
#[derive(Debug, Clone, PartialEq)]
pub enum View {
    Tree(TreeModel),
    Table(FunctionTable),
}

impl View {
    /// Symbolizes the guards and looks for the marker in the source file most
    /// of them are in. No marker, or no such file any more: the table, which
    /// needs only the binary's debug info. No debug info is an error.
    pub fn load(binary: &Path, guard_offsets: &[u64]) -> io::Result<View> {
        let places = symbolize(binary, guard_offsets)?;
        let table = FunctionTable::from_places(&places);
        if table.functions.is_empty() {
            return Err(io::Error::other("llvm-symbolizer found no source lines; was the target built with -g?"));
        }
        let source_file = table.main_file();
        let source = match fs::read_to_string(source_file) {
            Ok(source) if source.contains(TREE_MARKER) => source,
            _ => return Ok(View::Table(table)),
        };

        // Index g is guard g's line, if it is in the source file; index 0 unused.
        let guard_lines: Vec<Option<u32>> = std::iter::once(None)
            .chain(places.iter().map(|place| match place {
                Some(place) if place.file == source_file => place.line,
                _ => None,
            }))
            .collect();
        Ok(View::Tree(TreeModel::from_parts(&table.source_name, &source, &guard_lines)))
    }
}
