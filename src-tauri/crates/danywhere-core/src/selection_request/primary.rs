//! DanyWhere: the selection on request where the system keeps it apart
//! from every application, as Linux does with its primary selection (the
//! text last highlighted, which the middle mouse button pastes): the rule
//! that turns what the platform found there into an answer
//! ([`SelectionAnswer`]), over a port ([`PrimaryPort`]) that tests replace.
//!
//! **What the primary selection can tell.** On X11 it has an owner, a
//! window of the program that holds it, whose process can be asked
//! (X-Resource), and the time it was taken; on Wayland nothing but its
//! text and the types it is offered as. Neither says whether the person
//! still sees it highlighted: it stays after a click elsewhere, until
//! another text is highlighted. So the rule takes it as it is and says
//! right after the press what it took (the application where it is known,
//! and the length), and the same text as the newest piece isn't added
//! again without saying so (`NotTaken::AlreadyAdded`, decided where the
//! collection is, `context_keys::press`, for a reader whose
//! [`SelectionOnRequest::keeps_old_selections`](super::SelectionOnRequest::keeps_old_selections)).
//!
//! **Never a password.** A password manager that copies a password puts it
//! into the primary selection too, and marks it with KDE's type
//! `x-kde-passwordManagerHint` with the value `secret` (KeePassXC, among
//! others). The platform asks for the offered types first and doesn't read
//! the text of a selection, or a clipboard, that carries the mark
//! ([`PrimaryRead::Secret`], [`ClipboardSince::Secret`]): the answer is
//! [`NoSelection::MarkedSecret`].
//!
//! **Never DanyWhere's own text.** DanyWhere writes a dictation there for
//! Shift+Insert and puts the earlier text back afterwards
//! (`danywhere_platform::primary_selection`). The dictation is no
//! selection: "nothing selected". What it put back is the person's
//! selection still, from the program it came from ([`Written::PutBack`]).
//! What DanyWhere wrote is compared only where the owner isn't known to be
//! another program ([`OwnerProcess::Other`]): a text the person selected
//! in another program is theirs, also where it is the dictation's.
//!
//! **DanyWhere's own window.** A selection there is DanyWhere's
//! (`OwnApp`): on X11 by its owner's process; on Wayland, which names no
//! owner, by the window's own word of what is selected in it
//! ([`PrimaryPort::own_window_selected`]). The applications excluded from
//! context can be told only where the owner is named (X11 with a window
//! manager); on Wayland a selection in an excluded application is taken,
//! which the page "Pieces" and the manual say.
//!
//! **Where there is none to read.** A Wayland compositor without the
//! primary selection, or without the data-control protocol a program needs
//! to read it without a window in front of its own (GNOME's Mutter), gives
//! [`PrimaryRead::NotOffered`]. Then the clipboard is taken instead only
//! where it is certain that another program put it there since the last
//! piece ([`ClipboardSince::Others`]) and it carries no password's mark;
//! where that can't be told, nothing is taken and the answer says that
//! nothing could be read (`NoSelection::NoPrimarySelection`). DanyWhere
//! never presses a key to copy.
//!
//! **Time.** The platform's read ends after [`READ_LIMIT`] whatever the
//! selection's owner does; it runs on the thread of the collected context's
//! shortcuts, where no other shortcut waits for it.

use std::time::Duration;

use super::{NoSelection, SelectionAnswer};
use crate::context_collection::NewPiece;
use crate::dictation_context;

/// The longest the platform waits for the selection's owner to hand its
/// text over. A program that answers does so within milliseconds; one that
/// hangs costs no more than this.
pub const READ_LIMIT: Duration = Duration::from_millis(500);

/// Whose process holds the selection, as far as the system tells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OwnerProcess {
    /// The system doesn't say (Wayland; X11 without X-Resource and
    /// `_NET_WM_PID`, or a program on another machine).
    #[default]
    Unknown,
    /// DanyWhere's own process.
    DanyWhere,
    /// Another program's.
    Other,
}

/// The program a selection came from, as far as the system tells.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Owner {
    /// Whose process it is.
    pub process: OwnerProcess,
    /// The application's name, where known.
    pub app_name: Option<String>,
    /// The application's identifier (X11: its `WM_CLASS` class), where
    /// known.
    pub app_id: Option<String>,
    /// The title of its window, where it is the window in front.
    pub window_title: Option<String>,
}

/// Without the window's title.
impl std::fmt::Debug for Owner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Owner")
            .field("process", &self.process)
            .field("app_name", &self.app_name)
            .field("app_id", &self.app_id)
            .field(
                "window_title_chars",
                &self.window_title.as_deref().map(|t| t.chars().count()),
            )
            .finish()
    }
}

/// What the platform found of the primary selection.
#[derive(Clone, PartialEq, Eq)]
pub enum PrimaryRead {
    /// Its text, whole, with its owner as far as known.
    Text { text: String, owner: Owner },
    /// Its owner offers it with a password manager's mark
    /// (`x-kde-passwordManagerHint: secret`); its text wasn't read.
    Secret,
    /// Nobody holds it, or it holds no text.
    Empty,
    /// Its owner didn't hand it over within [`READ_LIMIT`], or the read
    /// failed on the way.
    NoAnswer,
    /// This session has none a program can read: a Wayland compositor
    /// without the primary selection or without data-control.
    NotOffered,
    /// No display to ask (no X server and no Wayland compositor).
    NoDisplay,
}

/// Without the text.
impl std::fmt::Debug for PrimaryRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text { text, owner } => f
                .debug_struct("Text")
                .field("chars", &text.chars().count())
                .field("owner", owner)
                .finish(),
            Self::Secret => f.write_str("Secret"),
            Self::Empty => f.write_str("Empty"),
            Self::NoAnswer => f.write_str("NoAnswer"),
            Self::NotOffered => f.write_str("NotOffered"),
            Self::NoDisplay => f.write_str("NoDisplay"),
        }
    }
}

/// Who put what is on the clipboard there, since the last piece.
#[derive(Clone, PartialEq, Eq)]
pub enum ClipboardSince {
    /// Another program, certainly: its text.
    Others(String),
    /// Another program, with a password manager's mark; its text wasn't
    /// read.
    Secret,
    /// DanyWhere, or nobody.
    Own,
    /// Another program put it there marked as not to be kept or watched
    /// (a password manager's copy): never taken.
    Concealed,
    /// Can't be told.
    Unknown,
}

/// Without the text.
impl std::fmt::Debug for ClipboardSince {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Others(text) => write!(f, "Others({} chars)", text.chars().count()),
            Self::Secret => f.write_str("Secret"),
            Self::Own => f.write_str("Own"),
            Self::Concealed => f.write_str("Concealed"),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

/// What a text in the primary selection is of what DanyWhere wrote there
/// itself last ([`PrimaryPort::written`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Written {
    /// Not DanyWhere's: whatever it wrote last is another text, or it
    /// wrote nothing.
    Not,
    /// The dictation DanyWhere put there for Shift+Insert.
    Dictation,
    /// The person's selection, which DanyWhere saved before a dictation and
    /// put back after it, with the owner it had then.
    PutBack(Owner),
    /// The same, where it carried a password manager's mark when it was
    /// saved: put back, it is still a password.
    PutBackMarked,
}

/// What the rule needs of the platform.
pub trait PrimaryPort {
    /// The primary selection now, within [`READ_LIMIT`].
    fn read(&self) -> PrimaryRead;
    /// What `text` is of what DanyWhere itself put there last.
    fn written(&self, text: &str) -> Written;
    /// Whether `text` is what DanyWhere's own window has selected, as the
    /// window told: asked only where the selection's owner isn't named.
    fn own_window_selected(&self, text: &str) -> bool;
    /// The clipboard, as far as it is certain who put it there. Asked only
    /// where the primary selection is [`PrimaryRead::NotOffered`].
    fn clipboard_since_last_piece(&self) -> ClipboardSince;
}

/// The answer to a request, from what `port` finds; `excluded`: the
/// applications excluded from context.
pub fn answer(port: &dyn PrimaryPort, excluded: &[String]) -> SelectionAnswer {
    use NoSelection::*;
    let no = SelectionAnswer::None;
    let (text, owner) = match port.read() {
        PrimaryRead::Text { text, owner } => (text, owner),
        PrimaryRead::Secret => return no(MarkedSecret),
        PrimaryRead::Empty => return no(NothingSelected),
        PrimaryRead::NoAnswer => return no(NotGivenAway),
        PrimaryRead::NoDisplay => return no(Unavailable),
        PrimaryRead::NotOffered => {
            return match port.clipboard_since_last_piece() {
                ClipboardSince::Others(text) if has_words(&text) => {
                    SelectionAnswer::Text(NewPiece {
                        text,
                        app_name: None,
                        app_id: None,
                        window_title: None,
                    })
                }
                ClipboardSince::Secret => no(MarkedSecret),
                _ => no(NoPrimarySelection),
            };
        }
    };
    if !has_words(&text) {
        return no(NothingSelected);
    }
    // Another program's selection is the person's, whatever DanyWhere
    // wrote: it isn't compared.
    let owner = if owner.process == OwnerProcess::Other {
        owner
    } else {
        match port.written(&text) {
            Written::Dictation => return no(NothingSelected),
            Written::PutBack(before) => before,
            Written::PutBackMarked => return no(MarkedSecret),
            Written::Not => owner,
        }
    };
    let own_window = match owner.process {
        OwnerProcess::DanyWhere => true,
        OwnerProcess::Unknown => port.own_window_selected(&text),
        OwnerProcess::Other => false,
    };
    if own_window {
        return no(OwnApp);
    }
    let id = owner.app_id.as_deref().unwrap_or_default();
    let name = owner.app_name.as_deref().unwrap_or_default();
    if (!id.is_empty() || !name.is_empty())
        && dictation_context::is_excluded_app(id, name, excluded)
    {
        return no(ExcludedApp);
    }
    SelectionAnswer::Text(NewPiece {
        text,
        app_name: owner.app_name,
        app_id: owner.app_id,
        window_title: owner.window_title,
    })
}

/// Whether `text` holds anything but white space.
fn has_words(text: &str) -> bool {
    !text.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A made-up session: what the primary selection holds, what DanyWhere
    /// wrote there last (a dictation, or a selection it put back), what its
    /// own window has selected and the clipboard; counts the asks.
    struct Session {
        read: PrimaryRead,
        written: Option<(&'static str, Written)>,
        own_window: Option<&'static str>,
        clipboard: ClipboardSince,
        clipboard_asked: Cell<u32>,
        written_asked: Cell<u32>,
    }

    impl Session {
        fn holding(read: PrimaryRead) -> Self {
            Self {
                read,
                written: None,
                own_window: None,
                clipboard: ClipboardSince::Unknown,
                clipboard_asked: Cell::new(0),
                written_asked: Cell::new(0),
            }
        }
        /// DanyWhere put the dictation `text` there for Shift+Insert.
        fn wrote(mut self, text: &'static str) -> Self {
            self.written = Some((text, Written::Dictation));
            self
        }
        /// DanyWhere put the person's `text` back, which `before` held.
        fn put_back(mut self, text: &'static str, before: Owner) -> Self {
            self.written = Some((text, Written::PutBack(before)));
            self
        }
        /// DanyWhere's own window has `text` selected.
        fn own_window(mut self, text: &'static str) -> Self {
            self.own_window = Some(text);
            self
        }
        fn clipboard(mut self, since: ClipboardSince) -> Self {
            self.clipboard = since;
            self
        }
    }

    impl PrimaryPort for Session {
        fn read(&self) -> PrimaryRead {
            self.read.clone()
        }
        fn written(&self, text: &str) -> Written {
            self.written_asked.set(self.written_asked.get() + 1);
            match &self.written {
                Some((wrote, what)) if *wrote == text => what.clone(),
                _ => Written::Not,
            }
        }
        fn own_window_selected(&self, text: &str) -> bool {
            self.own_window == Some(text)
        }
        fn clipboard_since_last_piece(&self) -> ClipboardSince {
            self.clipboard_asked.set(self.clipboard_asked.get() + 1);
            self.clipboard.clone()
        }
    }

    fn selected(text: &str, owner: Owner) -> PrimaryRead {
        PrimaryRead::Text {
            text: text.to_string(),
            owner,
        }
    }

    fn terminal() -> Owner {
        Owner {
            process: OwnerProcess::Other,
            app_name: Some("kitty".into()),
            app_id: Some("kitty".into()),
            window_title: Some("~/notes".into()),
        }
    }

    fn none(reason: NoSelection) -> SelectionAnswer {
        SelectionAnswer::None(reason)
    }

    // 1: the primary selection is the selection.
    #[test]
    fn a_selection_in_another_program_is_taken_whole_with_its_application() {
        let session = Session::holding(selected("  zwei Zeilen\nGrüße  ", terminal()));
        assert_eq!(
            answer(&session, &[]),
            SelectionAnswer::Text(NewPiece {
                text: "  zwei Zeilen\nGrüße  ".into(),
                app_name: Some("kitty".into()),
                app_id: Some("kitty".into()),
                window_title: Some("~/notes".into()),
            })
        );
        assert_eq!(session.clipboard_asked.get(), 0);
    }

    // 6: without an owner the system names, the piece has none.
    #[test]
    fn a_selection_whose_owner_is_unknown_has_no_application() {
        let session = Session::holding(selected("Wayland text", Owner::default()));
        assert_eq!(
            answer(&session, &[]),
            SelectionAnswer::Text(NewPiece {
                text: "Wayland text".into(),
                app_name: None,
                app_id: None,
                window_title: None,
            })
        );
    }

    #[test]
    fn an_empty_or_blank_selection_is_nothing_selected() {
        for read in [PrimaryRead::Empty, selected(" \n\t", terminal())] {
            let session = Session::holding(read.clone());
            assert_eq!(
                answer(&session, &[]),
                none(NoSelection::NothingSelected),
                "{read:?}"
            );
        }
    }

    // 2: never DanyWhere's own text, also where the owner is unknown.
    #[test]
    fn what_danywhere_wrote_last_is_nothing_selected() {
        for owner in [
            Owner::default(),
            Owner {
                process: OwnerProcess::DanyWhere,
                ..Owner::default()
            },
        ] {
            let session =
                Session::holding(selected("the dictation", owner.clone())).wrote("the dictation");
            assert_eq!(
                answer(&session, &[]),
                none(NoSelection::NothingSelected),
                "{owner:?}"
            );
        }
    }

    // 2: another text than DanyWhere's last is the person's, by its owner.
    #[test]
    fn another_program_selecting_after_danywhere_wrote_is_taken() {
        let session = Session::holding(selected("new words", terminal())).wrote("the dictation");
        assert!(matches!(answer(&session, &[]), SelectionAnswer::Text(_)));
    }

    #[test]
    fn a_selection_in_danywheres_own_window_is_its_own_app() {
        let own = Owner {
            process: OwnerProcess::DanyWhere,
            ..Owner::default()
        };
        let session = Session::holding(selected("settings text", own)).wrote("the dictation");
        assert_eq!(answer(&session, &[]), none(NoSelection::OwnApp));
    }

    #[test]
    fn an_excluded_application_gives_nothing() {
        let session = Session::holding(selected("secret", terminal()));
        assert_eq!(
            answer(&session, &["kitty".to_string()]),
            none(NoSelection::ExcludedApp)
        );
        // Another application isn't caught by it.
        assert!(matches!(
            answer(&session, &["firefox".to_string()]),
            SelectionAnswer::Text(_)
        ));
    }

    // Acceptance 2: an owner that didn't answer within the limit.
    #[test]
    fn an_owner_that_does_not_answer_is_not_given_away() {
        let session = Session::holding(PrimaryRead::NoAnswer);
        assert_eq!(answer(&session, &[]), none(NoSelection::NotGivenAway));
        assert_eq!(session.clipboard_asked.get(), 0);
    }

    // 4 and 5: no primary selection, and the clipboard can't say who.
    #[test]
    fn without_a_primary_selection_the_clipboard_is_taken_only_when_certain() {
        for (since, expected) in [
            (
                ClipboardSince::Others("copied elsewhere".into()),
                SelectionAnswer::Text(NewPiece {
                    text: "copied elsewhere".into(),
                    app_name: None,
                    app_id: None,
                    window_title: None,
                }),
            ),
            (
                ClipboardSince::Unknown,
                none(NoSelection::NoPrimarySelection),
            ),
            (ClipboardSince::Own, none(NoSelection::NoPrimarySelection)),
            (
                ClipboardSince::Others("   ".into()),
                none(NoSelection::NoPrimarySelection),
            ),
        ] {
            let session = Session::holding(PrimaryRead::NotOffered).clipboard(since.clone());
            assert_eq!(answer(&session, &[]), expected);
            assert_eq!(session.clipboard_asked.get(), 1);
        }
    }

    // 5: the clipboard is never asked where the primary selection answered.
    #[test]
    fn the_clipboard_is_never_asked_where_the_primary_selection_answers() {
        for read in [
            PrimaryRead::Empty,
            PrimaryRead::NoAnswer,
            selected("x", terminal()),
        ] {
            let session =
                Session::holding(read.clone()).clipboard(ClipboardSince::Others("copied".into()));
            let _ = answer(&session, &[]);
            assert_eq!(session.clipboard_asked.get(), 0, "{read:?}");
        }
    }

    #[test]
    fn without_a_display_nothing_is_read() {
        let session = Session::holding(PrimaryRead::NoDisplay);
        assert_eq!(answer(&session, &[]), none(NoSelection::Unavailable));
    }

    fn danywhere() -> Owner {
        Owner {
            process: OwnerProcess::DanyWhere,
            ..Owner::default()
        }
    }

    // Point 1: a password manager's mark is never a piece, and nothing of
    // the clipboard is asked in its place.
    #[test]
    fn a_selection_marked_as_a_password_is_never_taken() {
        let session =
            Session::holding(PrimaryRead::Secret).clipboard(ClipboardSince::Others("x".into()));
        assert_eq!(answer(&session, &[]), none(NoSelection::MarkedSecret));
        assert_eq!(session.clipboard_asked.get(), 0);
    }

    // Point 1: the same for the clipboard where it stands in for the
    // primary selection.
    #[test]
    fn a_clipboard_marked_as_a_password_is_never_taken() {
        let session = Session::holding(PrimaryRead::NotOffered).clipboard(ClipboardSince::Secret);
        assert_eq!(answer(&session, &[]), none(NoSelection::MarkedSecret));
    }

    // Point 2: what DanyWhere put back after a dictation is the person's
    // selection, with the application it came from.
    #[test]
    fn a_selection_danywhere_put_back_is_the_persons_again() {
        for now in [Owner::default(), danywhere()] {
            let session =
                Session::holding(selected("Text A", now.clone())).put_back("Text A", terminal());
            assert_eq!(
                answer(&session, &[]),
                SelectionAnswer::Text(NewPiece {
                    text: "Text A".into(),
                    app_name: Some("kitty".into()),
                    app_id: Some("kitty".into()),
                    window_title: Some("~/notes".into()),
                }),
                "{now:?}"
            );
        }
    }

    // Point 2: put back, it keeps what its application was: excluded stays
    // excluded, DanyWhere's own window stays its own, unknown stays unknown.
    #[test]
    fn a_selection_put_back_keeps_its_applications_rules() {
        let session =
            Session::holding(selected("Text A", danywhere())).put_back("Text A", terminal());
        assert_eq!(
            answer(&session, &["kitty".to_string()]),
            none(NoSelection::ExcludedApp)
        );
        let session =
            Session::holding(selected("Text A", danywhere())).put_back("Text A", danywhere());
        assert_eq!(answer(&session, &[]), none(NoSelection::OwnApp));
        let session = Session::holding(selected("Text A", Owner::default()))
            .put_back("Text A", Owner::default());
        assert!(matches!(answer(&session, &[]), SelectionAnswer::Text(_)));
    }

    // Point 1 with the paste: a password DanyWhere saved and put back
    // around a dictation is still a password.
    #[test]
    fn a_password_put_back_is_still_a_password() {
        for now in [Owner::default(), danywhere()] {
            let mut session = Session::holding(selected("hunter2", now.clone()));
            session.written = Some(("hunter2", Written::PutBackMarked));
            assert_eq!(
                answer(&session, &[]),
                none(NoSelection::MarkedSecret),
                "{now:?}"
            );
        }
    }

    // Point 2: where the owner is known to be another program, what
    // DanyWhere wrote isn't compared: the person selected it.
    #[test]
    fn another_programs_selection_is_never_compared_with_danywheres_text() {
        let session =
            Session::holding(selected("the dictation", terminal())).wrote("the dictation");
        assert!(matches!(answer(&session, &[]), SelectionAnswer::Text(_)));
        assert_eq!(session.written_asked.get(), 0);
    }

    // Point 3: on Wayland, which names no owner, DanyWhere's own window
    // says what it has selected.
    #[test]
    fn an_unnamed_selection_that_danywheres_window_has_selected_is_its_own() {
        let session = Session::holding(selected("settings text", Owner::default()))
            .own_window("settings text");
        assert_eq!(answer(&session, &[]), none(NoSelection::OwnApp));
        // Another text than the window's is taken.
        let session =
            Session::holding(selected("other text", Owner::default())).own_window("settings text");
        assert!(matches!(answer(&session, &[]), SelectionAnswer::Text(_)));
        // Where another program is named, the window's word doesn't count.
        let session =
            Session::holding(selected("settings text", terminal())).own_window("settings text");
        assert!(matches!(answer(&session, &[]), SelectionAnswer::Text(_)));
    }

    // Point 3: without an owner, no excluded application can be told.
    #[test]
    fn an_unnamed_selection_is_taken_whatever_is_excluded() {
        let session = Session::holding(selected("from somewhere", Owner::default()));
        assert!(matches!(
            answer(&session, &["kitty".to_string()]),
            SelectionAnswer::Text(_)
        ));
    }

    #[test]
    fn the_debug_output_of_a_read_holds_no_text_or_title() {
        let shown = format!("{:?}", selected("secret words", terminal()));
        assert!(
            !shown.contains("secret") && !shown.contains("notes"),
            "{shown}"
        );
    }

    #[test]
    fn has_words_is_false_for_white_space_only() {
        assert!(!has_words(" \n"));
        assert!(has_words(" a "));
    }
}
