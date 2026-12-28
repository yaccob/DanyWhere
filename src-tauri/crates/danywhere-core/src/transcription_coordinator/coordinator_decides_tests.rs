//! The coordinator decides ([`WHO`]) in the tests of the real thread;
//! `rules_decide_tests.rs` plays the same with the other run.

use super::*;

/// Who decides what a key does to a dictation here.
const WHO: DecidedBy = DecidedBy::Coordinator;

// The same file on purpose: not one test may be missing with either.
#[allow(clippy::duplicate_mod)]
#[path = "thread_tests.rs"]
mod thread;
