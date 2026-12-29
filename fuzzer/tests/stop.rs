// SPDX-FileCopyrightText: 2026 Brody Dugger
// SPDX-License-Identifier: MIT
//! Ctrl-C handling. One test in a file of its own: signals and the stop flag
//! belong to the whole process, so it must not share one with other tests.

use dumbfuzz::stop;

fn ctrl_c() {
    // SAFETY: plain call; raise() returns after the handler has run.
    assert_eq!(unsafe { libc::raise(libc::SIGINT) }, 0);
}

#[test]
fn rearm_makes_the_next_ctrl_c_a_clean_stop_again() {
    stop::install();
    assert!(!stop::requested());
    ctrl_c();
    assert!(stop::requested());

    stop::rearm();
    assert!(!stop::requested(), "rearm did not clear the first Ctrl-C");
    // Without the handler back in place, this would end the test process.
    ctrl_c();
    assert!(stop::requested());
}