// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Puts function names and source lines into an ASan report written with
//! `symbolize=0`, so that it reads like the one ASan writes itself. ASan
//! starts `llvm-symbolizer` for every crash (~0.2 s); this starts it only
//! for places not looked up before, so repeated crashes are cheap.

use std::collections::HashMap;
use std::io::{self, Write};
use std::process::{Command, Stdio};

/// Remembers every place it has looked up. One per target.
#[derive(Debug, Default)]
pub struct Symbolizer {
    /// The answer to each question asked of `llvm-symbolizer`, as its lines;
    /// empty if there was none.
    answers: HashMap<String, Vec<String>>,
}

/// A place in a report given as `(/path/to/module+0x1234)`.
struct Place<'a> {
    /// The text before the bracket.
    before: &'a str,
    module: &'a str,
    offset: u64,
}

/// A global variable in a report: `'table' defined in 'bugs.c' (0x5d50feb5)`.
struct Global<'a> {
    name: &'a str,
    /// The text up to the file name, and from its closing quote.
    before: &'a str,
    after: &'a str,
    address: u64,
}

impl Symbolizer {
    /// `report` with names filled in. What cannot be looked up stays as it
    /// is, as it does in ASan's own reports.
    pub fn fill_in(&mut self, report: &str) -> String {
        let modules = loaded_modules(report);
        self.look_up(report.lines().filter_map(|line| question(line, &modules)));

        let mut frame = 0; // the number of the next stack frame
        let mut lines = Vec::new();
        for line in report.split('\n') {
            let answer = question(line, &modules).and_then(|question| self.answers.get(&question));
            let answer = answer.map(Vec::as_slice).unwrap_or_default();
            if let Some((number, rest)) = stack_frame(line) {
                if number == 0 {
                    frame = 0;
                }
                for rest in name_frame(rest, answer) {
                    lines.push(format!("    #{frame} {rest}"));
                    frame += 1;
                }
            } else if line.starts_with("SUMMARY: ") {
                lines.push(name_summary(line, answer));
            } else {
                lines.push(name_global(line, answer));
            }
        }
        lines.join("\n")
    }

    /// Asks `llvm-symbolizer` the questions not asked before, all at once. If
    /// it cannot be run, they count as asked: it would not work next time.
    fn look_up(&mut self, questions: impl Iterator<Item = String>) {
        let mut new: Vec<String> = questions.filter(|question| !self.answers.contains_key(question)).collect();
        new.sort();
        new.dedup();
        if new.is_empty() {
            return;
        }
        let mut answers = ask(&new).unwrap_or_default();
        answers.resize(new.len(), Vec::new());
        self.answers.extend(new.into_iter().zip(answers));
    }
}

/// Runs `llvm-symbolizer` once. One answer per question, in the same order.
fn ask(questions: &[String]) -> io::Result<Vec<Vec<String>>> {
    let mut child = Command::new("llvm-symbolizer")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take().expect("stdin was piped");
    let text = questions.join("\n") + "\n";
    // On its own thread: a long list of answers could fill the other pipe
    // before all the questions are written.
    let writer = std::thread::spawn(move || stdin.write_all(text.as_bytes()));
    let output = child.wait_with_output()?;
    let _ = writer.join();
    // Each answer ends with a blank line.
    let answers: Vec<Vec<String>> = String::from_utf8_lossy(&output.stdout)
        .split_terminator("\n\n")
        .map(|block| block.lines().map(str::to_string).collect())
        .collect();
    if answers.len() != questions.len() {
        return Err(io::Error::other("llvm-symbolizer did not answer every question"));
    }
    Ok(answers)
}

/// What to ask `llvm-symbolizer` about this line, if anything.
fn question(line: &str, modules: &[(u64, &str)]) -> Option<String> {
    if stack_frame(line).is_some() || line.starts_with("SUMMARY: ") {
        let place = place(line)?;
        return Some(format!("CODE \"{}\" 0x{:x}", place.module, place.offset));
    }
    let global = global(line)?;
    // In the module loaded closest below it.
    let (base, module) = modules.iter().filter(|(base, _)| *base <= global.address).max()?;
    Some(format!("DATA \"{module}\" 0x{:x}", global.address - base))
}

/// The modules in the report's stacks and the address each is loaded at.
fn loaded_modules(report: &str) -> Vec<(u64, &str)> {
    report
        .lines()
        .filter_map(|line| {
            let (_, rest) = stack_frame(line)?;
            let place = place(rest)?;
            let address = hex(rest.split_whitespace().next()?)?;
            Some((address.checked_sub(place.offset)?, place.module))
        })
        .collect()
}

/// `#1 0x5d50  (/path/toy+0x12) (BuildId: ab)` as 1 and what follows it.
fn stack_frame(line: &str) -> Option<(usize, &str)> {
    let (number, rest) = line.trim_start().strip_prefix('#')?.split_once(' ')?;
    Some((number.parse().ok()?, rest))
}

fn place(text: &str) -> Option<Place<'_>> {
    let plus = text.find("+0x")?;
    let open = text[..plus].find("(/")?;
    let close = plus + text[plus..].find(')')?;
    Some(Place {
        before: &text[..open],
        module: &text[open + 1..plus],
        offset: hex(&text[plus + 1..close])?,
    })
}

fn global(line: &str) -> Option<Global<'_>> {
    const DEFINED: &str = "' defined in '";
    let defined = line.find(DEFINED)?;
    let name = line[..defined].rsplit_once("global variable '")?.1;
    let file = defined + DEFINED.len();
    let end = file + line[file..].find("' (0x")?;
    let address = line[end..].split_once('(')?.1.split_once(')')?.0;
    Some(Global { name, before: &line[..file], after: &line[end..], address: hex(address)? })
}

fn hex(text: &str) -> Option<u64> {
    u64::from_str_radix(text.strip_prefix("0x")?, 16).ok()
}

/// A frame with its function and line. Several if functions were inlined
/// there: one address is then a stack of its own, innermost first.
fn name_frame(rest: &str, answer: &[String]) -> Vec<String> {
    let Some(place) = place(rest) else { return vec![rest.to_string()] };
    let named: Vec<String> = functions(answer)
        .map(|(function, source)| match source {
            Some(source) => format!("{} in {function} {source}", place.before.trim_end()),
            None => format!("{} in {function} {}", place.before.trim_end(), &rest[place.before.len()..]),
        })
        .collect();
    if named.is_empty() { vec![rest.to_string()] } else { named }
}

/// `SUMMARY: AddressSanitizer: <type> <where> in <function>`.
fn name_summary(line: &str, answer: &[String]) -> String {
    let (Some(place), Some((function, source))) = (place(line), functions(answer).next()) else {
        return line.to_string();
    };
    match source {
        Some(source) => format!("{}{source} in {function}", place.before),
        None => format!("{} in {function}", line.trim_end()),
    }
}

/// A global variable with the file and line it is defined on. The answer is
/// its name, its address and size, then `file:line`.
fn name_global(line: &str, answer: &[String]) -> String {
    let (Some(global), [name, _, source]) = (global(line), answer) else { return line.to_string() };
    match source.rsplit_once(':') {
        // Another name: a neighbour, found because this one has no symbol.
        Some((_, number)) if name == global.name && number.parse::<u32>().is_ok_and(|number| number > 0) => {
            format!("{}{source}{}", global.before, global.after)
        }
        _ => line.to_string(),
    }
}

/// The functions in an answer about code, each with its `file:line:column`
/// if there is one. The answer is a line of each in turn, `??` for unknown.
fn functions(answer: &[String]) -> impl Iterator<Item = (&str, Option<String>)> {
    answer.chunks_exact(2).filter(|pair| pair[0] != "??").map(|pair| {
        // ASan calls its own versions of libc functions by their plain names.
        let function = pair[0].trim_start_matches('_');
        let function = function.strip_prefix("interceptor_").unwrap_or(&pair[0]);
        (function, source(&pair[1]))
    })
}

/// `file:line:column` without the parts that are 0, as ASan writes it.
fn source(text: &str) -> Option<String> {
    let mut parts = text.rsplitn(3, ':');
    let (column, line, file) = (parts.next()?, parts.next()?, parts.next()?);
    match (file, line, column) {
        ("??", _, _) => None,
        (_, "0", _) => Some(file.to_string()),
        (_, _, "0") => Some(format!("{file}:{line}")),
        _ => Some(text.to_string()),
    }
}
