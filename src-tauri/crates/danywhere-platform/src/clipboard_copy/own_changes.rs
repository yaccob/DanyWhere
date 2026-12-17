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
//!
//! One mark may also be followed for as long as it is wanted
//! ([`OwnChanges::follow`], the selection's way out through the clipboard):
//! each write is walked as it is noted, so how many writes come before the
//! next look doesn't matter, as it does for a copy's mark (`KEPT`). The
//! followed mark asks a narrower question: whose content the clipboard
//! holds now. Each write says what it leaves there ([`OwnWrite`]): content
//! of DanyWhere's, which ends whatever another program put there before,
//! or the content a paste's restore puts back, whose it was before the
//! paste.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::platform_host::PlatformHost;
use danywhere_core::selection_request::automation::ClipboardOwner;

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
    /// The followed mark's walk so far, none where nothing is followed.
    followed: Option<Followed>,
}

/// The followed mark's walk: the change count it reached (none: lost),
/// whose content the clipboard holds at it, and whose content DanyWhere's
/// last [`OwnWrite::Own`] took the place of, which a restore puts back;
/// with the program each came from, where it was read as it was replaced
/// (a restore writes without an owner, so it has to be noted then).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Followed {
    count: Option<i64>,
    holds: Since,
    under: Since,
    holds_owner: Option<ClipboardOwner>,
    under_owner: Option<ClipboardOwner>,
}

impl Followed {
    /// At `count`, with what the clipboard holds there seen.
    fn seen_at(count: Option<i64>) -> Self {
        let holds = if count.is_some() {
            Since::Own
        } else {
            Since::Unknown
        };
        Self {
            count,
            holds,
            under: holds,
            holds_owner: None,
            under_owner: None,
        }
    }

    /// One more write of DanyWhere's.
    fn step(self, write: &Write) -> Self {
        // The mark was read after this write had landed.
        if write.after.is_some() && write.after == self.count {
            return self;
        }
        // Whose content was there when the write began, and its program.
        let (before, before_owner) = match (self.count, write.before) {
            (None, _) => (Since::Unknown, None),
            (Some(count), Some(before)) if before != count => {
                (Since::Others, write.owner_before.clone())
            }
            // Matching, or under way when the mark was set.
            (Some(_), _) => (self.holds, self.holds_owner.clone()),
        };
        // A write that moved no count wrote nothing (a restore that found
        // another program's copy and left it).
        let wrote = !(write.before.is_some() && write.before == write.after);
        let (holds, holds_owner, under, under_owner) = match write.kind {
            _ if !wrote => (before, before_owner, self.under, self.under_owner),
            // A paste that took an earlier paste's restore over: what goes
            // back is still what that one replaced, whatever was copied
            // in between.
            OwnWrite::PastedOver => (Since::Own, None, self.under, self.under_owner),
            OwnWrite::Own | OwnWrite::Pasted => (Since::Own, None, before, before_owner),
            OwnWrite::PutBack => (
                self.under,
                self.under_owner.clone(),
                self.under,
                self.under_owner,
            ),
            OwnWrite::Round => (before, before_owner, self.under, self.under_owner),
        };
        match write.after {
            Some(after) => Self {
                count: Some(after),
                holds,
                under,
                holds_owner,
                under_owner,
            },
            None => Self {
                count: None,
                holds: Since::Unknown,
                under,
                holds_owner: None,
                under_owner,
            },
        }
    }

    /// Whose content it is when the change count is `now`.
    fn at(&self, now: i64) -> Since {
        match self.count {
            Some(count) if count == now => self.holds,
            Some(_) => Since::Others,
            None => Since::Unknown,
        }
    }

    /// The program another program's content at `now` came from, where
    /// it was noted as DanyWhere's write replaced it.
    fn owner_at(&self, now: i64) -> Option<ClipboardOwner> {
        (self.count == Some(now) && self.holds == Since::Others)
            .then(|| self.holds_owner.clone())
            .flatten()
    }
}

/// A walk from a mark through DanyWhere's writes: the count the chain has
/// reached, or what broke it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Walk {
    At(i64),
    Ended(Since),
}

impl Walk {
    /// One more write of DanyWhere's.
    fn step(self, write: &Write) -> Walk {
        let Walk::At(count) = self else {
            return self;
        };
        match (write.before, write.after) {
            (Some(before), Some(after)) if before == count => Walk::At(after),
            // The mark was read after this write had landed.
            (_, Some(after)) if after == count => self,
            // Under way when the copy was asked for.
            (None, Some(after)) => Walk::At(after),
            (Some(_), Some(_)) => Walk::Ended(Since::Others),
            (_, None) => Walk::Ended(Since::Unknown),
        }
    }

    /// Where it stands when the change count is `now`.
    fn at(self, now: i64) -> Since {
        match self {
            Walk::At(count) if count == now => Since::Own,
            Walk::At(_) => Since::Others,
            Walk::Ended(since) => since,
        }
    }
}

/// One write of DanyWhere's: the change count before and after it, each
/// where it was read (while a copy waited).
#[derive(Debug, Clone)]
struct Write {
    number: u64,
    before: Option<i64>,
    after: Option<i64>,
    kind: OwnWrite,
    /// The program that held the clipboard as an [`OwnWrite::Own`] began.
    owner_before: Option<ClipboardOwner>,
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

    /// How many watches are open.
    #[cfg(test)]
    pub(crate) fn watches(&self) -> usize {
        self.waiting.load(Ordering::SeqCst)
    }

    fn watched(&self) -> bool {
        self.waiting.load(Ordering::SeqCst) > 0
    }

    #[cfg(test)]
    fn note(&self, before: Option<i64>, after: Option<i64>) {
        self.note_as(before, after, OwnWrite::Own);
    }

    #[cfg(test)]
    fn note_as(&self, before: Option<i64>, after: Option<i64>, kind: OwnWrite) {
        self.note_with(before, after, kind, None);
    }

    #[cfg(test)]
    fn note_with(
        &self,
        before: Option<i64>,
        after: Option<i64>,
        kind: OwnWrite,
        owner_before: Option<ClipboardOwner>,
    ) {
        self.note_write(before, after, kind, owner_before);
    }

    fn note_write(
        &self,
        before: Option<i64>,
        after: Option<i64>,
        kind: OwnWrite,
        owner_before: Option<ClipboardOwner>,
    ) {
        let mut log = self.log();
        let number = log.next;
        log.next += 1;
        let write = Write {
            number,
            before,
            after,
            kind,
            owner_before,
        };
        log.followed = log.followed.take().map(|walk| walk.step(&write));
        log.writes.push_back(write);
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
        match Self::walk_from(&log, mark) {
            Some(walk) => walk.at(now),
            None => Since::Unknown,
        }
    }

    /// The walk from `mark` through the writes kept, none where some of
    /// them are no longer kept.
    fn walk_from(log: &Log, mark: Mark) -> Option<Walk> {
        if log.next.saturating_sub(mark.next) > KEPT as u64 {
            return None;
        }
        Some(
            log.writes
                .iter()
                .filter(|w| w.number >= mark.next)
                .fold(Walk::At(mark.count), |walk, write| walk.step(write)),
        )
    }

    /// Follows `mark` from now on in place of the mark followed before,
    /// with what the clipboard held at it seen (none: nothing can be told
    /// until a write of DanyWhere's own content). Its watch has to stay
    /// open with [`OwnChanges::ask`] for as long as it is followed.
    pub fn follow(&self, mark: Option<Mark>) {
        let mut log = self.log();
        let walk = match mark {
            Some(mark) if log.next.saturating_sub(mark.next) <= KEPT as u64 => log
                .writes
                .iter()
                .filter(|w| w.number >= mark.next)
                .fold(Followed::seen_at(Some(mark.count)), |walk, write| {
                    walk.step(write)
                }),
            _ => Followed::seen_at(None),
        };
        log.followed = Some(walk);
    }

    /// Whose content the clipboard holds when its change count is `now`,
    /// by the mark followed, however many writes came since: [`Since::Own`]
    /// for what was seen at the mark and DanyWhere's own content,
    /// [`Since::Others`] for another program's.
    pub fn since_followed(&self, now: Option<i64>) -> Since {
        match (&self.log().followed, now) {
            (Some(walk), Some(now)) => walk.at(now),
            _ => Since::Unknown,
        }
    }

    /// The program another program's content came from where the mark
    /// followed noted it (DanyWhere replaced it and put it back since);
    /// none where it wasn't, or where the content isn't another's.
    pub fn followed_owner(&self, now: Option<i64>) -> Option<ClipboardOwner> {
        match (&self.log().followed, now) {
            (Some(walk), Some(now)) => walk.owner_at(now),
            _ => None,
        }
    }
}

/// What one of DanyWhere's writes leaves on the clipboard, for the mark
/// followed ([`OwnChanges::follow`]): whose content it holds afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnWrite {
    /// DanyWhere's own content that stays: a dictation left on the
    /// clipboard, a copy, what an external script writes.
    Own,
    /// DanyWhere's own content only there to be pasted: a dictation whose
    /// restore ([`OwnWrite::PutBack`]) is to come.
    Pasted,
    /// [`OwnWrite::Pasted`] by a paste that took an earlier paste's restore
    /// over (`clipboard_restore::take_saved`): the restore to come puts
    /// back what that one replaced.
    PastedOver,
    /// Puts back what DanyWhere's last [`OwnWrite::Own`] took the place
    /// of: a paste's restore.
    PutBack,
    /// Saves the clipboard and puts it back within itself (macOS's ⌘C for
    /// the selection): afterwards it holds what it held before.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    Round,
}

/// Runs `write`, one of DanyWhere's writes to the clipboard, and notes it
/// for the copies that wait (see the module) as DanyWhere's own content.
pub(crate) fn own_write<T>(host: &dyn PlatformHost, write: impl FnOnce() -> T) -> T {
    own_write_as(host, OwnWrite::Own, write)
}

/// [`own_write`] for a write that leaves `kind` on the clipboard.
pub(crate) fn own_write_as<T>(
    host: &dyn PlatformHost,
    kind: OwnWrite,
    write: impl FnOnce() -> T,
) -> T {
    let Some(own) = host.pending_restore().map(|pending| &pending.own) else {
        return write();
    };
    let count = || {
        own.watched()
            .then(|| host.clipboard_change_count())
            .flatten()
    };
    // Whose content DanyWhere's own takes the place of: a restore later
    // writes it back without its program.
    let owner_before = (matches!(
        kind,
        OwnWrite::Own | OwnWrite::Pasted | OwnWrite::PastedOver
    ) && own.watched())
    .then(|| host.clipboard_owner());
    let before = count();
    let written = write();
    let after = count();
    if before.is_some() || after.is_some() {
        own.note_write(before, after, kind, owner_before);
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
    fn a_followed_mark_is_walked_past_the_writes_kept() {
        let own = OwnChanges::default();
        own.follow(Some(asked(&own, 0)));
        for count in 0..=KEPT as i64 * 2 {
            own.note(Some(count), Some(count + 1));
        }
        let last = KEPT as i64 * 2 + 1;
        assert_eq!(own.since_followed(Some(last)), Since::Own);
        assert_eq!(own.since_followed(Some(last + 1)), Since::Others);
        assert_eq!(own.since_followed(None), Since::Unknown);

        // Another program's copy in a gap stays its own through any
        // number of pastes that put it back.
        let mut count = last + 1;
        for _ in 0..KEPT * 2 {
            own.note_as(Some(count), Some(count + 1), OwnWrite::Own);
            own.note_as(Some(count + 1), Some(count + 2), OwnWrite::PutBack);
            count += 2;
        }
        assert_eq!(own.since_followed(Some(count)), Since::Others);
    }

    #[test]
    fn content_of_danywheres_ends_another_programs_copy_and_a_restore_brings_it_back() {
        let own = OwnChanges::default();
        own.follow(Some(asked(&own, 0)));
        // Another program copied (0 → 1), then a dictation stays (1 → 2).
        own.note_as(Some(1), Some(2), OwnWrite::Own);
        assert_eq!(own.since_followed(Some(2)), Since::Own);
        // The paste of the next dictation puts that one back.
        own.note_as(Some(2), Some(3), OwnWrite::Own);
        own.note_as(Some(3), Some(4), OwnWrite::PutBack);
        assert_eq!(own.since_followed(Some(4)), Since::Own);
        // A copy between a dictation and its restore is written over: the
        // restore puts back what was there before the dictation.
        own.note_as(Some(5), Some(6), OwnWrite::Own);
        own.note_as(Some(7), Some(8), OwnWrite::PutBack);
        assert_eq!(
            own.since_followed(Some(8)),
            Since::Others,
            "copied at 4 → 5"
        );
        // A restore that found the copy and wrote nothing leaves it.
        own.note_as(Some(8), Some(9), OwnWrite::Own);
        own.note_as(Some(10), Some(10), OwnWrite::PutBack);
        assert_eq!(own.since_followed(Some(10)), Since::Others);
        // A round trip leaves whose it was.
        own.note_as(Some(10), Some(12), OwnWrite::Round);
        assert_eq!(own.since_followed(Some(12)), Since::Others);
        // A write whose count after can't be read: nothing told until the
        // next write of DanyWhere's; its restore puts back what it took the
        // place of, whatever happened between.
        own.note_as(Some(12), None, OwnWrite::Own);
        assert_eq!(own.since_followed(Some(13)), Since::Unknown);
        own.note_as(Some(13), Some(14), OwnWrite::PutBack);
        assert_eq!(own.since_followed(Some(14)), Since::Others);
        own.note_as(Some(14), None, OwnWrite::Round);
        assert_eq!(own.since_followed(Some(15)), Since::Unknown);
        own.note_as(Some(15), Some(16), OwnWrite::Round);
        assert_eq!(
            own.since_followed(Some(16)),
            Since::Unknown,
            "round of what?"
        );
        own.note_as(Some(16), Some(17), OwnWrite::Own);
        assert_eq!(own.since_followed(Some(17)), Since::Own);
    }

    #[test]
    fn a_paste_over_a_paste_whose_restore_is_due_keeps_what_goes_back() {
        let own = OwnChanges::default();
        own.follow(Some(asked(&own, 0)));
        // VS Code copied (0 → 1); a paste (1 → 2), and another before the
        // first was put back, which takes its restore over (2 → 3); the
        // restore puts the copy back (3 → 4).
        let vs_code = ClipboardOwner::Program {
            app_id: "Code.exe".into(),
            app_name: "Visual Studio Code".into(),
            own: false,
            frame: None,
        };
        own.note_with(Some(1), Some(2), OwnWrite::Pasted, Some(vs_code.clone()));
        own.note_with(Some(2), Some(3), OwnWrite::PastedOver, None);
        own.note_as(Some(3), Some(4), OwnWrite::PutBack);
        assert_eq!(own.since_followed(Some(4)), Since::Others);
        assert_eq!(own.followed_owner(Some(4)), Some(vs_code));
    }

    #[test]
    fn a_paste_that_took_a_restore_over_keeps_its_program_whatever_was_copied_just_before() {
        let own = OwnChanges::default();
        own.follow(Some(asked(&own, 0)));
        // KeePass copied (0 → 1); a paste (1 → 2); the next paste takes
        // its restore over, VS Code copies right before its write (2 → 3)
        // and the write replaces that copy (3 → 4); the restore puts
        // KeePass's copy back (4 → 5), not VS Code's.
        let keepass = ClipboardOwner::Program {
            app_id: "KeePass.exe".into(),
            app_name: "KeePass".into(),
            own: false,
            frame: None,
        };
        let vs_code = ClipboardOwner::Program {
            app_id: "Code.exe".into(),
            app_name: "Visual Studio Code".into(),
            own: false,
            frame: None,
        };
        own.note_with(Some(1), Some(2), OwnWrite::Pasted, Some(keepass.clone()));
        own.note_with(Some(3), Some(4), OwnWrite::PastedOver, Some(vs_code));
        own.note_as(Some(4), Some(5), OwnWrite::PutBack);
        assert_eq!(own.since_followed(Some(5)), Since::Others);
        assert_eq!(own.followed_owner(Some(5)), Some(keepass));
    }

    #[test]
    fn a_paste_after_a_dictation_left_on_the_clipboard_puts_that_dictation_back() {
        let own = OwnChanges::default();
        own.follow(Some(asked(&own, 0)));
        // Another program copied (0 → 1); a paste and its restore; a
        // dictation stays on the clipboard; the next paste puts that back.
        own.note_as(Some(1), Some(2), OwnWrite::Pasted);
        own.note_as(Some(2), Some(3), OwnWrite::PutBack);
        assert_eq!(own.since_followed(Some(3)), Since::Others);
        own.note_as(Some(3), Some(4), OwnWrite::Own);
        own.note_as(Some(4), Some(5), OwnWrite::Pasted);
        own.note_as(Some(5), Some(6), OwnWrite::PutBack);
        assert_eq!(own.since_followed(Some(6)), Since::Own);
    }

    #[test]
    fn following_a_mark_walks_the_writes_since_it_and_none_is_unknown() {
        let own = OwnChanges::default();
        assert_eq!(
            own.since_followed(Some(0)),
            Since::Unknown,
            "nothing followed"
        );
        let mark = asked(&own, 5);
        own.note(Some(5), Some(6));
        own.follow(Some(mark));
        own.note(Some(6), Some(7));
        assert_eq!(own.since_followed(Some(7)), Since::Own);
        own.follow(None);
        assert_eq!(own.since_followed(Some(7)), Since::Unknown);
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
