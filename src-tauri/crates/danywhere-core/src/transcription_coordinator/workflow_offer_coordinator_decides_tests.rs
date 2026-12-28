//! The coordinator decides ([`WHO`]) in the tests of "Insert" on the
//! real thread; `workflow_offer_rules_decide_tests.rs` plays the same with the
//! other run.

use super::*;

/// Who decides what a key does to a dictation here.
const WHO: DecidedBy = DecidedBy::Coordinator;

// The same file on purpose: not one test may be missing with either.
#[allow(clippy::duplicate_mod)]
#[path = "workflow_offer_thread_tests.rs"]
mod on_its_thread;
