// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT

/// The kind of bug a crash report describes, for counting in `bug_types`.
///
/// - an ASan report: the word after `ERROR: AddressSanitizer: `, such as
///   `heap-buffer-overflow`
/// - no ASan report, but killed by a signal: `signal-<N>`, such as `signal-11`
/// - anything else: `unknown`
pub fn bug_type(report: &str) -> String {
    const ASAN: &str = "ERROR: AddressSanitizer: ";
    const SIGNAL: &str = "killed by signal ";

    if let Some(start) = report.find(ASAN) {
        let rest = &report[start + ASAN.len()..];
        if let Some(word) = rest.split_whitespace().next() {
            return word.to_string();
        }
    }
    if let Some(rest) = report.strip_prefix(SIGNAL) {
        if let Some(number) = rest.split_whitespace().next() {
            return format!("signal-{number}");
        }
    }
    "unknown".to_string()
}
