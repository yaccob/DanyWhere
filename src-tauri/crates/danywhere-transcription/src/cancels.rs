//! DanyWhere: the person's cancels, counted for whatever runs a
//! transcription: this computer's engines and a server's alike. A
//! transcription takes a mark when it begins; every run, stream and chunk of
//! it stops once a cancel came after that mark, also between two of them.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// The cancels so far. Cheap to clone; every clone counts the same ones.
#[derive(Debug, Clone, Default)]
pub struct Cancels(Arc<AtomicU64>);

/// A point to cancel from ([`Cancels::mark`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CancelMark(u64);

impl Cancels {
    /// A point to cancel from: everything given it is cancelled by any
    /// [`cancel`](Self::cancel) after it was taken, so the runs that make up
    /// one transcription (its chunks) stop together, even between runs.
    pub fn mark(&self) -> CancelMark {
        CancelMark(self.0.load(Ordering::SeqCst))
    }

    /// Whether a cancel came since `mark` was taken.
    pub fn since(&self, mark: CancelMark) -> bool {
        self.mark() != mark
    }

    /// Counts a cancel. Whoever runs something heeds it at its next look;
    /// what waits for an engine is stopped by stopping the engine.
    pub fn cancel(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_is_cancelled_by_what_comes_after_it_and_by_nothing_before() {
        let cancels = Cancels::default();
        cancels.cancel();
        let mark = cancels.mark();
        assert!(!cancels.since(mark), "the cancel before it is another's");
        // A clone counts the same cancels.
        cancels.clone().cancel();
        assert!(cancels.since(mark));
        assert!(!cancels.since(cancels.mark()), "what begins now goes on");
    }
}
