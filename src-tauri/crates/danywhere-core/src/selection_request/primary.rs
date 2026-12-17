//! DanyWhere: the selection on request where the system keeps it apart
//! from every application, as Linux does with its primary selection (the
//! text last highlighted, which the middle mouse button pastes): the rule
//! that turns what the platform found there into an answer
//! ([`SelectionAnswer`]), over a port ([`PrimaryPort`]) that tests replace.
//!
//! **What the primary selection can tell.** On X11 it has an owner, a
//! window of the program that holds it, whose process can be asked
//! (X-Resource), and the time it was taken; on Wayland nothing but its
//! text. Neither says whether the person still sees it highlighted: it
//! stays after a click elsewhere, until another text is highlighted. So the
//! rule takes it as it is and says right after the press what it took (the
//! application where it is known, and the length), and the same text as the
//! newest piece isn't added again without saying so
//! (`NotTaken::AlreadyAdded`, decided where the collection is,
//! `context_keys::press`, for a reader whose
//! [`SelectionOnRequest::keeps_old_selections`](super::SelectionOnRequest::keeps_old_selections)).
//!
//! **Never DanyWhere's own text.** DanyWhere writes a dictation there for
//! Shift+Insert and puts the earlier text back afterwards
//! (`danywhere_platform::primary_selection`); whatever it wrote last is no
//! selection ([`PrimaryPort::own_text`]): "nothing selected". A selection
//! in DanyWhere's own window is DanyWhere's (`OwnApp`).
//!
//! **Where there is none to read.** A Wayland compositor without the
//! primary selection, or without the data-control protocol a program needs
//! to read it without a window in front of its own (GNOME's Mutter), gives
//! [`PrimaryRead::NotOffered`]. Then the clipboard is taken instead only
//! where it is certain that another program put it there since the last
//! piece ([`ClipboardSince::Others`]); where that can't be told, nothing is
//! taken and the answer says that nothing could be read
//! (`NoSelection::NoPrimarySelection`). DanyWhere never presses a key to
//! copy.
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

/// The program a selection came from, as far as the system tells.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Owner {
    /// The selection belongs to DanyWhere's own process.
    pub own_process: bool,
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
            .field("own_process", &self.own_process)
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
            Self::Own => f.write_str("Own"),
            Self::Concealed => f.write_str("Concealed"),
            Self::Unknown => f.write_str("Unknown"),
        }
    }
}

/// What the rule needs of the platform.
pub trait PrimaryPort {
    /// The primary selection now, within [`READ_LIMIT`].
    fn read(&self) -> PrimaryRead;
    /// Whether `text` is what DanyWhere itself put there last.
    fn own_text(&self, text: &str) -> bool;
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
                _ => no(NoPrimarySelection),
            };
        }
    };
    if !has_words(&text) || port.own_text(&text) {
        return no(NothingSelected);
    }
    if owner.own_process {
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
    /// wrote there last and the clipboard; counts the clipboard's asks.
    struct Session {
        read: PrimaryRead,
        written: Option<&'static str>,
        clipboard: ClipboardSince,
        clipboard_asked: Cell<u32>,
    }

    impl Session {
        fn holding(read: PrimaryRead) -> Self {
            Self {
                read,
                written: None,
                clipboard: ClipboardSince::Unknown,
                clipboard_asked: Cell::new(0),
            }
        }
        fn wrote(mut self, text: &'static str) -> Self {
            self.written = Some(text);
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
        fn own_text(&self, text: &str) -> bool {
            self.written == Some(text)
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
            own_process: false,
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
                own_process: true,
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
            own_process: true,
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
