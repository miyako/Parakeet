//! Interrupt handling.
//!
//! `serve` runs until a `stop` control command, end of input or an interrupt.
//! A person pressing Ctrl-C must still flush the model tail and emit the closing
//! events, so the signal only records a flag: the session loop observes it at a
//! safe point, finishes the session and then exits with the `interrupted` status.

use std::sync::atomic::{AtomicBool, Ordering};

static INTERRUPTED: AtomicBool = AtomicBool::new(false);

extern "C" fn record(_signal: libc::c_int) {
    INTERRUPTED.store(true, Ordering::SeqCst);
}

/// Install the SIGINT/SIGTERM handlers once per process.
pub fn install() {
    let handler = record as extern "C" fn(libc::c_int) as libc::sighandler_t;
    unsafe {
        libc::signal(libc::SIGINT, handler);
        libc::signal(libc::SIGTERM, handler);
    }
}

pub fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::SeqCst)
}

#[cfg(test)]
pub fn clear() {
    INTERRUPTED.store(false, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_round_trips() {
        clear();
        assert!(!interrupted());
        record(libc::SIGINT);
        assert!(interrupted());
        clear();
        assert!(!interrupted());
    }
}
