//! DanyWhere: what the person is told when the word lists' name check was
//! asked and failed (`word_list_check`): which kind of failure it was, as
//! an id that carries no word of a provider's or of the text, and how
//! often the same kind is told (`Told`). The check's own behaviour is not
//! changed by any of this: the text goes in as heard, as before.

use std::collections::HashMap;
use std::sync::Mutex;

use crate::notices::{Notice, NoticeCode, NoticeSource};

/// The same kind is told again only after this long (seconds); in between
/// History's line is all there is.
pub const REPEAT_AFTER_SECS: i64 = 10 * 60;

/// Why the check failed, as far as the person can be told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FailureKind {
    /// The provider refused, couldn't be reached, or answered without
    /// content (a wrong key included).
    Provider,
    /// No answer within the check's time limit.
    Timeout,
    /// An answer came that DanyWhere couldn't read.
    Unreadable,
    /// The server refused the check, didn't answer or lost it.
    Server,
}

impl FailureKind {
    /// The id the notice's detail carries (`errors.wordListCheckFailed.<id>`).
    pub const fn id(self) -> &'static str {
        match self {
            Self::Provider => "provider",
            Self::Timeout => "timeout",
            Self::Unreadable => "unreadable",
            Self::Server => "server",
        }
    }

    /// The notice that tells it.
    pub fn notice(self) -> Notice {
        Notice::new(NoticeCode::WordListCheckFailed, NoticeSource::Dictation)
            .with_detail(self.id().to_string())
    }
}

/// When each kind was last told, for [`REPEAT_AFTER_SECS`]. Kept by the
/// dictation's state; the time is handed in.
#[derive(Default)]
pub struct Told {
    last: Mutex<HashMap<FailureKind, i64>>,
}

impl Told {
    /// Whether `kind` is to be told at `now` (seconds): not within
    /// [`REPEAT_AFTER_SECS`] of the last time, a clock set back counting
    /// as due. Notes the telling.
    pub fn due(&self, kind: FailureKind, now: i64) -> bool {
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match last.get(&kind) {
            Some(&then) if now >= then && now - then < REPEAT_AFTER_SECS => false,
            _ => {
                last.insert(kind, now);
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_kind_is_told_once_in_ten_minutes() {
        let told = Told::default();
        assert!(told.due(FailureKind::Provider, 1000));
        assert!(!told.due(FailureKind::Provider, 1000 + REPEAT_AFTER_SECS - 1));
        assert!(told.due(FailureKind::Provider, 1000 + REPEAT_AFTER_SECS));
    }

    #[test]
    fn another_kind_is_told_at_once() {
        let told = Told::default();
        assert!(told.due(FailureKind::Provider, 1000));
        assert!(told.due(FailureKind::Timeout, 1001));
    }

    #[test]
    fn a_clock_set_back_tells_again() {
        let told = Told::default();
        assert!(told.due(FailureKind::Server, 5000));
        assert!(told.due(FailureKind::Server, 100));
    }

    #[test]
    fn the_notice_names_the_kind_and_nothing_else() {
        let notice = FailureKind::Unreadable.notice();
        assert_eq!(notice.code, NoticeCode::WordListCheckFailed);
        assert_eq!(notice.detail.as_deref(), Some("unreadable"));
    }
}
