//! DanyWhere: the clipboard as the way out of a request for the selection
//! (`danywhere_core::selection_request::automation`): whether another
//! program put what it holds there since the last piece, told from
//! DanyWhere's own writes (a paste's dictation and its restore, a copy) by
//! the change counts `clipboard_copy::own_changes` notes. No `cfg` here;
//! only Windows asks it today, whose count moves at every change of any
//! program.
//!
//! The watch is held from the reader's start on: from then on every write
//! of DanyWhere's reads the count before and after it (a cheap call on
//! Windows). A text handed out as a piece moves the mark to now
//! ([`ClipboardWay::taken`]), so the same copy is never taken twice; so does
//! every selection read, since a piece came of it. What can't be told
//! (a write whose count can't be read, a change while the text was read) is [`ClipboardSince::Unknown`], and nothing is taken.
//! The mark is followed write by write (`OwnChanges::follow`), so any
//! number of dictations between two pieces leaves it able to tell.
//! A copy marked as kept out of clipboard monitors and the history (a
//! password manager's) is [`ClipboardSince::Concealed`], and one whose
//! marks can't be read is not taken either. No text reaches
//! the log.

use std::sync::{Mutex, PoisonError};

use danywhere_core::selection_request::automation::{Clipboard, ClipboardOwner};
use danywhere_core::selection_request::primary::ClipboardSince;

use crate::clipboard_copy::own_changes::Since;
use crate::platform_host::PlatformHost;

/// Where the clipboard stood at the last piece.
pub struct ClipboardWay {
    watch: Mutex<Watch>,
}

/// Whether the watch is held open (`OwnChanges::ask`, which wants its
/// `done`); its mark is followed by `OwnChanges`.
#[derive(Default)]
struct Watch {
    open: bool,
}

impl ClipboardWay {
    /// Watches from now on.
    pub fn start(host: &dyn PlatformHost) -> Self {
        let way = Self {
            watch: Mutex::new(Watch::default()),
        };
        way.taken(host);
        way
    }

    /// What is on the clipboard now, as far as it is certain who put it
    /// there since the last piece, with the program it came from: as noted
    /// when DanyWhere's write replaced it (a paste's restore puts it back
    /// without its program), else the one that holds it now.
    pub fn since_last_piece(&self, host: &dyn PlatformHost) -> Clipboard {
        let unknown = |since| Clipboard {
            since,
            owner: ClipboardOwner::Unknown,
        };
        let Some(own) = host.pending_restore().map(|pending| &pending.own) else {
            return unknown(ClipboardSince::Unknown);
        };
        let before = host.clipboard_change_count();
        match own.since_followed(before) {
            Since::Own => return unknown(ClipboardSince::Own),
            Since::Unknown => return unknown(ClipboardSince::Unknown),
            Since::Others => {}
        }
        match host.clipboard_concealed() {
            Some(false) => {}
            Some(true) => return unknown(ClipboardSince::Concealed),
            // What can't be checked isn't taken.
            None => return unknown(ClipboardSince::Unknown),
        }
        let owner = own
            .followed_owner(before)
            .unwrap_or_else(|| host.clipboard_owner());
        let Ok(text) = host.clipboard_read_text() else {
            return unknown(ClipboardSince::Unknown);
        };
        // Changed while it was read: whose it is now isn't known.
        if host.clipboard_change_count() != before || host.clipboard_concealed() != Some(false) {
            return unknown(ClipboardSince::Unknown);
        }
        Clipboard {
            since: ClipboardSince::Others(text),
            owner,
        }
    }

    /// A piece was taken: the clipboard as it is now counts as seen.
    pub fn taken(&self, host: &dyn PlatformHost) {
        let Some(own) = host.pending_restore().map(|pending| &pending.own) else {
            return;
        };
        // The new watch begins before the old one ends, so DanyWhere's
        // writes are noted all along.
        let mark = own.ask(|| host.clipboard_change_count());
        let mut watch = self.watch.lock().unwrap_or_else(PoisonError::into_inner);
        own.follow(mark);
        if watch.open {
            own.done();
        }
        *watch = Watch { open: true };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clipboard_copy::{own_write, own_write_as, OwnWrite};
    use crate::platform_host::testing::{Clip, FakeHost};
    use danywhere_core::settings::get_default_settings;

    fn fake() -> std::sync::Arc<FakeHost> {
        FakeHost::with_settings(&get_default_settings()).host().0
    }

    fn others(text: &str) -> ClipboardSince {
        ClipboardSince::Others(text.to_string())
    }

    #[test]
    fn nothing_copied_since_the_start_is_nothing_of_anothers() {
        let host = fake();
        host.copy(Clip::Text("copied before the start".into()));
        let way = ClipboardWay::start(&*host);
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Own);
    }

    #[test]
    fn a_copy_of_another_program_is_taken_once() {
        let host = fake();
        let way = ClipboardWay::start(&*host);
        host.copy(Clip::Text("copied".into()));
        assert_eq!(way.since_last_piece(&*host).since, others("copied"));
        assert_eq!(
            way.since_last_piece(&*host).since,
            others("copied"),
            "asking takes nothing"
        );
        way.taken(&*host);
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Own);
    }

    /// Windows right after the sign-in, where nothing was copied yet.
    fn windows_after_the_sign_in() -> std::sync::Arc<FakeHost> {
        let mut host = FakeHost::with_settings(&get_default_settings());
        host.counts_as_windows = true;
        host.host().0
    }

    #[test]
    fn the_first_copy_after_the_sign_in_is_its_programs() {
        let host = windows_after_the_sign_in();
        let way = ClipboardWay::start(&*host);
        host.copy_from("Code.exe", Clip::Text("copied".into()));
        let clipboard = way.since_last_piece(&*host);
        assert_eq!(clipboard.since, others("copied"));
        assert_eq!(clipboard.owner, program("Code.exe"));
        // And so is every later one, as the person copies again.
        host.copy(Clip::Text("copied again".into()));
        assert_eq!(way.since_last_piece(&*host).since, others("copied again"));
        way.taken(&*host);
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Own);
    }

    #[test]
    fn the_first_copy_after_the_sign_in_stays_its_programs_through_a_paste() {
        let host = windows_after_the_sign_in();
        let way = ClipboardWay::start(&*host);
        host.copy_from("Code.exe", Clip::Text("copied".into()));
        paste(&host, "copied");
        let clipboard = way.since_last_piece(&*host);
        assert_eq!(clipboard.since, others("copied"));
        assert_eq!(clipboard.owner, program("Code.exe"));
    }

    #[test]
    fn before_the_first_copy_after_the_sign_in_nothing_is_anothers_nor_is_a_dictation() {
        let host = windows_after_the_sign_in();
        let way = ClipboardWay::start(&*host);
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Own);
        own_write(&*host, || host.clipboard_write_text("dictated").unwrap());
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Own);
    }

    #[test]
    fn danywheres_own_writes_are_not_anothers_and_a_copy_between_them_is() {
        let host = fake();
        let way = ClipboardWay::start(&*host);
        // A paste: the dictation, then the restore.
        paste(&host, "restored");
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Own);
        host.copy(Clip::Text("then copied".into()));
        paste(&host, "then copied");
        assert_eq!(way.since_last_piece(&*host).since, others("then copied"));
    }

    #[test]
    fn a_password_managers_copy_is_concealed() {
        let host = fake();
        let way = ClipboardWay::start(&*host);
        host.copy(Clip::MarkedText {
            text: "hunter2".into(),
            marks: vec!["ExcludeClipboardContentFromMonitorProcessing".into()],
        });
        assert_eq!(
            way.since_last_piece(&*host).since,
            ClipboardSince::Concealed
        );
    }

    fn program(app_id: &str) -> ClipboardOwner {
        ClipboardOwner::Program {
            app_id: app_id.into(),
            app_name: app_id.trim_end_matches(".exe").into(),
            own: false,
            frame: None,
        }
    }

    #[test]
    fn a_copy_comes_with_its_program_also_after_pastes_put_it_back() {
        let host = fake();
        let way = ClipboardWay::start(&*host);
        host.copy_from("Code.exe", Clip::Text("copied".into()));
        assert_eq!(way.since_last_piece(&*host).owner, program("Code.exe"));
        // Each restore writes it back without its program.
        for _ in 0..3 {
            paste(&host, "copied");
        }
        assert_eq!(host.clipboard_owner(), ClipboardOwner::Unknown);
        let clipboard = way.since_last_piece(&*host);
        assert_eq!(clipboard.since, others("copied"));
        assert_eq!(clipboard.owner, program("Code.exe"));
        // A copy after them is its own program's.
        host.copy_from("KeePass.exe", Clip::Text("secret".into()));
        assert_eq!(way.since_last_piece(&*host).owner, program("KeePass.exe"));
        paste(&host, "secret");
        assert_eq!(way.since_last_piece(&*host).owner, program("KeePass.exe"));
    }

    #[test]
    fn a_clipboard_whose_marks_cant_be_read_is_not_taken() {
        let mut host = FakeHost::with_settings(&get_default_settings());
        host.marks_readable = false;
        let (host, _) = host.host();
        let way = ClipboardWay::start(&*host);
        host.copy(Clip::Text("copied".into()));
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Unknown);
    }

    #[test]
    fn without_a_count_nothing_can_be_told() {
        let mut host = FakeHost::with_settings(&get_default_settings());
        host.counts_changes = false;
        let (host, _) = host.host();
        let way = ClipboardWay::start(&*host);
        host.copy(Clip::Text("copied".into()));
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Unknown);
    }

    #[test]
    fn a_change_while_the_text_is_read_is_not_taken() {
        let host = fake();
        let way = ClipboardWay::start(&*host);
        host.copy(Clip::Text("first".into()));
        let again = host.clone();
        // Right after the first read of the count, another copy lands.
        *host.after_change_count.lock().unwrap() = Some(Box::new(move || {
            again.copy(Clip::Text("second".into()));
        }));
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Unknown);
    }

    /// One dictation that is pasted: its text, then the restore of what
    /// was on the clipboard before.
    fn paste(host: &FakeHost, restored: &str) {
        own_write(host, || host.clipboard_write_text("dictation").unwrap());
        own_write_as(host, OwnWrite::PutBack, || {
            host.clipboard_write_text(restored).unwrap()
        });
    }

    #[test]
    fn a_dictation_left_on_the_clipboard_after_a_copy_is_danywheres() {
        let host = fake();
        let way = ClipboardWay::start(&*host);
        host.copy(Clip::Text("copied".into()));
        assert_eq!(way.since_last_piece(&*host).since, others("copied"));
        // "End Without Inserting": the dictation stays on the clipboard.
        own_write(&*host, || host.clipboard_write_text("dictated").unwrap());
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Own);
        // A paste after it puts the dictation back: still DanyWhere's.
        paste(&host, "dictated");
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Own);
        // A copy after that is another's again.
        host.copy(Clip::Text("copied again".into()));
        paste(&host, "copied again");
        assert_eq!(way.since_last_piece(&*host).since, others("copied again"));
    }

    #[test]
    fn a_restore_that_wrote_nothing_leaves_a_copy_made_meanwhile_anothers() {
        let host = fake();
        let way = ClipboardWay::start(&*host);
        own_write(&*host, || host.clipboard_write_text("dictation").unwrap());
        // Copied during the paste; the restore sees it and leaves it.
        host.copy(Clip::Text("copied".into()));
        own_write_as(&*host, OwnWrite::PutBack, || ());
        assert_eq!(way.since_last_piece(&*host).since, others("copied"));
    }

    #[test]
    fn many_dictations_without_a_piece_keep_a_copy_after_them_anothers() {
        let host = fake();
        let way = ClipboardWay::start(&*host);
        // More of DanyWhere's writes than `OwnChanges` keeps.
        for _ in 0..40 {
            paste(&host, "before");
        }
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Own);
        host.copy(Clip::Text("copied".into()));
        assert_eq!(way.since_last_piece(&*host).since, others("copied"));
    }

    #[test]
    fn a_copy_followed_by_many_dictations_stays_anothers() {
        let host = fake();
        let way = ClipboardWay::start(&*host);
        host.copy(Clip::Text("copied".into()));
        // Each restore writes the copy back.
        for _ in 0..40 {
            paste(&host, "copied");
        }
        assert_eq!(way.since_last_piece(&*host).since, others("copied"));
    }

    #[test]
    fn the_watch_stays_open_as_one() {
        let host = fake();
        let way = ClipboardWay::start(&*host);
        way.taken(&*host);
        way.taken(&*host);
        // Writes are noted: one watch is open, not three.
        own_write(&*host, || host.clipboard_write_text("dictation").unwrap());
        assert_eq!(way.since_last_piece(&*host).since, ClipboardSince::Own);
        assert_eq!(host.pending.own.watches(), 1);
    }
}
