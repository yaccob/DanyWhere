//! DanyWhere: what DanyWhere itself put on the clipboard while a copy
//! waited for its turn, so the copy can tell its own changes (a paste's
//! dictation, its restore, an earlier copy) from another program's: what
//! the person copied after asking stays (`clipboard_copy`).
//!
//! Every write of DanyWhere's runs through [`own_write`], which notes the
//! change count before and after it, but only while a copy waits
//! ([`OwnChanges::ask`]): a paste without a copy reads no more counts than
//! before. A copy then walks from the count it saw when it was asked
//! through DanyWhere's writes since; a count none of them explains is
//! another program's. Where the platform counts nothing (GNOME's Wayland)
//! or counts only DanyWhere's own offers (Linux: 0 once another program
//! holds the clipboard), nothing can be told, and the copy is written as
//! before.
//!
//! Known: a write is noted from its start to its end, and an external
//! script ("External Script" as the paste method) is one such write for as
//! long as it runs. Whatever another program copies meanwhile counts as
//! DanyWhere's, so a copy that waits for that script doesn't see it and is
//! written over it.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::platform_host::PlatformHost;

/// How many of DanyWhere's writes are kept: far more than happen while a
/// copy waits its two seconds at most.
const KEPT: usize = 64;

/// DanyWhere's writes to the clipboard while copies wait. The app keeps
/// one in its [`crate::clipboard_restore::PendingRestore`].
#[derive(Default)]
pub struct OwnChanges {
    /// How many copies wait now.
    waiting: AtomicUsize,
    log: Mutex<Log>,
}

#[derive(Default)]
struct Log {
    /// The number the next write gets.
    next: u64,
    writes: VecDeque<Write>,
}

/// One write of DanyWhere's: the change count before and after it, each
/// where it was read (while a copy waited).
#[derive(Debug, Clone, Copy)]
struct Write {
    number: u64,
    before: Option<i64>,
    after: Option<i64>,
}

/// Where the clipboard stood when a copy was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Mark {
    /// The number of the next write of DanyWhere's at that moment.
    next: u64,
    count: i64,
}

/// What happened to the clipboard since a [`Mark`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Since {
    /// Nothing, or DanyWhere's own writes only.
    Own,
    /// Another program put something there.
    Others,
    /// Can't be told: too many writes, or one whose counts weren't read.
    Unknown,
}

impl OwnChanges {
    fn log(&self) -> MutexGuard<'_, Log> {
        self.log.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A copy is asked for: from now on DanyWhere's writes are noted, until
    /// [`OwnChanges::done`]. `count` is the clipboard's change count now;
    /// gives the mark to compare with later, none where there is no count.
    pub fn ask(&self, count: impl FnOnce() -> Option<i64>) -> Option<Mark> {
        self.waiting.fetch_add(1, Ordering::SeqCst);
        let next = self.log().next;
        count().map(|count| Mark { next, count })
    }

    /// A copy asked for with [`OwnChanges::ask`] is over.
    pub fn done(&self) {
        self.waiting.fetch_sub(1, Ordering::SeqCst);
    }

    fn watched(&self) -> bool {
        self.waiting.load(Ordering::SeqCst) > 0
    }

    fn note(&self, before: Option<i64>, after: Option<i64>) {
        let mut log = self.log();
        let number = log.next;
        log.next += 1;
        log.writes.push_back(Write {
            number,
            before,
            after,
        });
        while log.writes.len() > KEPT {
            log.writes.pop_front();
        }
    }

    /// Whether anybody but DanyWhere changed the clipboard between `mark`
    /// and now, when its change count is `now`.
    pub fn since(&self, mark: Mark, now: Option<i64>) -> Since {
        let Some(now) = now else {
            return Since::Unknown;
        };
        let log = self.log();
        if log.next.saturating_sub(mark.next) > KEPT as u64 {
            return Since::Unknown;
        }
        let mut count = mark.count;
        for write in log.writes.iter().filter(|w| w.number >= mark.next) {
            match (write.before, write.after) {
                (Some(before), Some(after)) if before == count => count = after,
                // The mark was read after this write had landed.
                (_, Some(after)) if after == count => {}
                // Under way when the copy was asked for.
                (None, Some(after)) => count = after,
                (Some(_), Some(_)) => return Since::Others,
                (_, None) => return Since::Unknown,
            }
        }
        if count == now {
            Since::Own
        } else {
            Since::Others
        }
    }
}

/// Runs `write`, one of DanyWhere's writes to the clipboard, and notes it
/// for the copies that wait (see the module).
pub(crate) fn own_write<T>(host: &dyn PlatformHost, write: impl FnOnce() -> T) -> T {
    let Some(own) = host.pending_restore().map(|pending| &pending.own) else {
        return write();
    };
    let count = || {
        own.watched()
            .then(|| host.clipboard_change_count())
            .flatten()
    };
    let before = count();
    let written = write();
    let after = count();
    if before.is_some() || after.is_some() {
        own.note(before, after);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(own: &OwnChanges, count: i64) -> Mark {
        own.ask(|| Some(count)).unwrap()
    }

    #[test]
    fn nothing_since_the_mark_is_own() {
        let own = OwnChanges::default();
        let mark = asked(&own, 5);
        assert_eq!(own.since(mark, Some(5)), Since::Own);
        assert_eq!(own.since(mark, Some(6)), Since::Others);
        assert_eq!(own.since(mark, None), Since::Unknown);
    }

    #[test]
    fn a_chain_of_own_writes_is_own_and_a_gap_in_it_is_another_programs() {
        let own = OwnChanges::default();
        let mark = asked(&own, 5);
        own.note(Some(5), Some(6)); // the dictation
        own.note(Some(6), Some(7)); // the restore
        assert_eq!(own.since(mark, Some(7)), Since::Own);
        assert_eq!(own.since(mark, Some(8)), Since::Others, "after the restore");

        let own = OwnChanges::default();
        let mark = asked(&own, 5);
        own.note(Some(6), Some(7)); // somebody copied before the paste
        assert_eq!(own.since(mark, Some(7)), Since::Others);
    }

    #[test]
    fn a_write_that_landed_before_the_mark_or_was_under_way_is_own() {
        let own = OwnChanges::default();
        let mark = asked(&own, 6);
        own.note(Some(5), Some(6));
        assert_eq!(own.since(mark, Some(6)), Since::Own);

        let own = OwnChanges::default();
        let mark = asked(&own, 5);
        own.note(None, Some(6));
        assert_eq!(own.since(mark, Some(6)), Since::Own);
    }

    #[test]
    fn writes_before_the_mark_dont_count() {
        let own = OwnChanges::default();
        own.ask(|| None);
        own.note(Some(1), Some(2));
        let mark = asked(&own, 3);
        assert_eq!(own.since(mark, Some(3)), Since::Own);
    }

    #[test]
    fn too_many_writes_or_one_without_its_count_after_cant_be_told() {
        let own = OwnChanges::default();
        let mark = asked(&own, 0);
        for count in 0..=KEPT as i64 {
            own.note(Some(count), Some(count + 1));
        }
        assert_eq!(own.since(mark, Some(KEPT as i64 + 1)), Since::Unknown);

        let own = OwnChanges::default();
        let mark = asked(&own, 0);
        own.note(Some(0), None);
        assert_eq!(own.since(mark, Some(1)), Since::Unknown);
    }

    #[test]
    fn counts_are_read_only_while_a_copy_waits() {
        use crate::platform_host::testing::FakeHost;
        use danywhere_core::settings::get_default_settings;
        let (fake, _host) = FakeHost::with_settings(&get_default_settings()).host();
        own_write(&*fake, || ());
        assert_eq!(fake.pending.own.log().next, 0, "nothing noted");
        let mark = fake
            .pending
            .own
            .ask(|| fake.clipboard_change_count())
            .unwrap();
        own_write(&*fake, || {
            fake.copy(crate::platform_host::testing::Clip::Empty)
        });
        assert_eq!(
            fake.pending.own.since(mark, fake.clipboard_change_count()),
            Since::Own
        );
        fake.pending.own.done();
        assert!(!fake.pending.own.watched());
    }
}
