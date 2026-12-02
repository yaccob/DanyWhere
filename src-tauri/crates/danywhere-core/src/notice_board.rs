//! DanyWhere: the port through which the adapters raise and clear notices
//! without the app (layer rework, step 1e-a).
//!
//! Every [`NoticeStoreHost`] is a board: `notices::raise` and its siblings
//! keep its store, tell the frontend and show a dictation notice on the
//! overlay. The app's is its `AppSide` (decision N11: one app side for both
//! notice ports); a test passes a `testing::RecordingNotices` and looks at
//! what was raised.

use crate::notices::{self, Notice, NoticeCode, NoticeSource, NoticeStoreHost};

/// Notices, as the adapters raise and clear them. Every method returns at
/// once and may be called from any thread.
pub trait NoticeBoard: Send + Sync {
    /// Replaces the source's previous notice; a dictation notice also
    /// replaces the overlay (`notices::raise`).
    fn raise(&self, notice: Notice);
    /// [`raise`](Self::raise) for a failure that isn't the session on the
    /// overlay (`notices::raise_without_overlay`).
    fn raise_without_overlay(&self, notice: Notice);
    /// Clears the source's notice, but only if it has `code` when one is
    /// given (`notices::clear_matching`).
    fn clear_matching(&self, source: NoticeSource, code: Option<NoticeCode>);
    /// Call when `source` next succeeds, before raising anything about that
    /// run (`notices::clear`).
    fn clear(&self, source: NoticeSource) {
        self.clear_matching(source, None);
    }
}

impl<H: NoticeStoreHost> NoticeBoard for H {
    fn raise(&self, notice: Notice) {
        notices::raise(self, notice);
    }

    fn raise_without_overlay(&self, notice: Notice) {
        notices::raise_without_overlay(self, notice);
    }

    fn clear_matching(&self, source: NoticeSource, code: Option<NoticeCode>) {
        notices::clear_matching(self, source, code);
    }
}

#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use super::NoticeBoard;
    use crate::notices::{Notice, NoticeCode, NoticeSource};
    use std::sync::{Mutex, PoisonError};

    /// A request a [`RecordingNotices`] got.
    #[derive(Clone, Debug, PartialEq)]
    pub enum NoticeCall {
        Raise(Notice),
        RaiseWithoutOverlay(Notice),
        Clear(NoticeSource, Option<NoticeCode>),
    }

    /// A board that keeps every request, in the order they came.
    #[derive(Default)]
    pub struct RecordingNotices(Mutex<Vec<NoticeCall>>);

    impl RecordingNotices {
        /// What was asked for since the last call.
        pub fn take(&self) -> Vec<NoticeCall> {
            std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
        }

        fn push(&self, call: NoticeCall) {
            self.0
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(call);
        }
    }

    impl NoticeBoard for RecordingNotices {
        fn raise(&self, notice: Notice) {
            self.push(NoticeCall::Raise(notice));
        }
        fn raise_without_overlay(&self, notice: Notice) {
            self.push(NoticeCall::RaiseWithoutOverlay(notice));
        }
        fn clear_matching(&self, source: NoticeSource, code: Option<NoticeCode>) {
            self.push(NoticeCall::Clear(source, code));
        }
    }
}
