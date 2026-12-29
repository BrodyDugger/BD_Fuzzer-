// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! The token dictionary a guided run mutates with (`--dict FILE`).
//!
//! The AFL/libFuzzer dictionary subset: each non-blank, non-`#` line is
//! `[name=]"value"`. Anything before the first `"` (an optional `name` or
//! `@level`) is ignored; the bytes between the first and last `"` are the
//! token, with `\xHH`, `\\`, `\"`, `\t`, `\n`, `\r` decoded. This is the only
//! format knowledge in the engine, and it is generic — dictionaries published
//! for other libraries load unchanged.

use std::fs;
use std::path::Path;

/// Loads the tokens from `path`, in file order. `Err`, with a message for the
/// user, if the file cannot be read, a line has no quoted token, an escape is
/// malformed, or there are no tokens at all.
pub fn load(path: &Path) -> Result<Vec<Vec<u8>>, String> {
    let cannot = |msg: String| format!("--dict {}: {msg}", path.display());
    let text = fs::read_to_string(path).map_err(|err| cannot(err.to_string()))?;
    let mut tokens = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let at = |msg: String| cannot(format!("line {}: {msg}", i + 1));
        let first = line.find('"').ok_or_else(|| at("no quoted token".to_string()))?;
        let last = line.rfind('"').expect("a '\"' was just found");
        if last == first {
            return Err(at("unterminated token".to_string()));
        }
        tokens.push(decode(&line[first + 1..last]).map_err(at)?);
    }
    if tokens.is_empty() {
        return Err(cannot("no tokens in it".to_string()));
    }
    Ok(tokens)
}

/// Decodes one token body's escapes into bytes.
fn decode(body: &str) -> Result<Vec<u8>, String> {
    let bytes = body.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] != b'\\' {
            out.push(bytes[i]);
            i += 1;
            continue;
        }
        i += 1; // past the backslash
        match bytes.get(i).copied().ok_or("dangling backslash")? {
            b'x' => {
                let hex = bytes.get(i + 1..i + 3).ok_or("truncated \\x escape")?;
                let hex = std::str::from_utf8(hex).map_err(|_| "bad \\x escape")?;
                out.push(u8::from_str_radix(hex, 16).map_err(|_| "bad \\x escape")?);
                i += 3;
            }
            b'\\' => { out.push(b'\\'); i += 1; }
            b'"' => { out.push(b'"'); i += 1; }
            b't' => { out.push(b'\t'); i += 1; }
            b'n' => { out.push(b'\n'); i += 1; }
            b'r' => { out.push(b'\r'); i += 1; }
            other => return Err(format!("unknown escape \\{}", other as char)),
        }
    }
    Ok(out)
}
