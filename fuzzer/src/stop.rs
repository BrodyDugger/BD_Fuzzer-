// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Ctrl-C as a clean stop: the first SIGINT asks the guided loop to stop
//! after the current run, so the summary and report are still written; a
//! second one ends the process at once, in case something hangs.

use std::sync::atomic::{AtomicBool, Ordering};

static REQUESTED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_sigint(_signal: libc::c_int) {
    REQUESTED.store(true, Ordering::SeqCst);
    // SAFETY: signal() is async-signal-safe. Back to the default action, so
    // the next Ctrl-C ends the process.
    unsafe { libc::signal(libc::SIGINT, libc::SIG_DFL) };
}

/// Makes Ctrl-C a clean stop for the rest of the process.
pub fn install() {
    // SAFETY: on_sigint only touches an atomic and calls signal().
    let handler: extern "C" fn(libc::c_int) = on_sigint;
    unsafe { libc::signal(libc::SIGINT, handler as libc::sighandler_t) };
}

/// Forgets an earlier Ctrl-C and makes the next one a clean stop again: for
/// minimization, which has its own stop after the fuzzing loop's.
pub fn rearm() {
    REQUESTED.store(false, Ordering::SeqCst);
    install();
}

/// True once Ctrl-C has been pressed (since the last `rearm`).
pub fn requested() -> bool {
    REQUESTED.load(Ordering::SeqCst)
}
