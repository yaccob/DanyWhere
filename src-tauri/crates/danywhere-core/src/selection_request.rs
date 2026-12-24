//! DanyWhere: reading the selected text of the application in front on
//! request, for the collected context ([`crate::context_collection`]), and
//! the reasons there can be none.
//!
//! The answer ([`SelectionAnswer`]) holds either a [`NewPiece`], which is
//! what `ContextCollection::add` takes, or the one reason ([`NoSelection`])
//! why there is no text. The port [`SelectionOnRequest`] is what the
//! platform does; it reads through the system's accessibility interface
//! (Accessibility on macOS, UI Automation on Windows), never with a key
//! press, and gives the text whole and exactly as the application has it.
//! The clipboard is read only as a way out on Windows, where the
//! application gave nothing and another program certainly put the text
//! there since the last piece ([`SelectionAnswer::FromClipboard`],
//! [`automation`]).
//!
//! With one of DanyWhere's own windows in front the window itself is asked,
//! on every system ([`own_window`]).
//!
//! **Which of "nothing is selected" and "doesn't give it away" is said:**
//! [`NoSelection::NothingSelected`] when the application answered and the
//! selection is empty or white space only; [`NoSelection::NotGivenAway`]
//! whenever it didn't answer: no answer at all, no focused element after
//! the time allowed, or elements that answer neither with their selected
//! text nor with their text markers nor with a selected range. A guess
//! between the two is never made on a silence.
//!
//! **How long it waits** for an application that builds its accessibility
//! tree, or its selection, only once asked (the browsers, on every system),
//! is [`patience`]'s rule; while it waits, the overlay says so
//! (`SelectionOnRequest::read_now`'s `waiting`).
//!
//! Neither the answer's `Debug` output nor a reason holds a text or a
//! window's title; [`NewPiece`] prints their lengths only.

use crate::append_text::KeyPlatform;
use crate::context_collection::NewPiece;

pub mod automation;
pub mod clipboard_owner;
pub mod own_window;
pub mod patience;
pub mod primary;

/// Why a request got no text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoSelection {
    /// The application answered: nothing is selected.
    NothingSelected,
    /// The application doesn't give its selected text away, or didn't
    /// answer in time.
    NotGivenAway,
    /// The application is excluded from context
    /// (`dictation_context::is_excluded_app`).
    ExcludedApp,
    /// A password field has the focus, or Secure Input is on.
    SecretField,
    /// DanyWhere itself is in front, and no text field in its window has the
    /// focus ([`own_window`]); on Linux also a selection made in DanyWhere's
    /// window that is no longer in front.
    OwnApp,
    /// Accessibility isn't granted.
    NoAccessibility,
    /// This system doesn't read selections.
    Unavailable,
    /// Another application came to the front while the first was still
    /// being read: nothing of either is taken.
    AppChanged,
    /// The desktop keeps no selection a program can read, and the
    /// clipboard can't be told to be another program's (a Wayland
    /// compositor without the primary selection or data-control,
    /// [`primary`]).
    NoPrimarySelection,
    /// The selection, or the clipboard in its place, carries a password
    /// manager's mark (`x-kde-passwordManagerHint: secret`, [`primary`]):
    /// its text isn't read.
    MarkedSecret,
    /// The program in front runs as administrator while DanyWhere
    /// doesn't: the system lets DanyWhere read nothing of it
    /// ([`automation`]).
    RunsAsAdministrator,
    /// The application gives its selection away to no reader, and the
    /// clipboard holds nothing another program put there since the last
    /// piece: copying the text first lets the next press take it
    /// ([`automation`]).
    CopyFirst,
}

/// What a request for the selection came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionAnswer {
    /// The selected text, whole, with where it came from.
    Text(NewPiece),
    /// There is none, for this reason.
    None(NoSelection),
    /// The application gave nothing, and the clipboard's text, which
    /// another program put there since the last piece, is taken instead;
    /// the notice says where it came from ([`automation`]).
    FromClipboard(NewPiece),
}

/// Reads the selection of the application in front now. Blocks for up to
/// [`ANSWER_LIMIT_MS`] milliseconds: call it from a thread that may wait,
/// never from the main thread.
pub trait SelectionOnRequest: Send + Sync {
    /// `excluded`: the applications excluded from context;
    /// `accessibility_granted`: DanyWhere may read other applications;
    /// `waiting`: called once, on the calling thread, when the read begins
    /// a wait of [`patience::SHOW_READING`] or more.
    fn read_now(
        &self,
        excluded: &[String],
        accessibility_granted: bool,
        waiting: &dyn Fn(),
    ) -> SelectionAnswer;

    /// Whether a text this reader gives may have been selected long ago
    /// and still be there (Linux's primary selection, [`primary`]): then
    /// the same text as the newest piece isn't added again
    /// (`context_keys::press`). Readers that ask the application in front
    /// for what it shows selected now say no.
    fn keeps_old_selections(&self) -> bool {
        false
    }

    /// A piece was taken past this reader, from DanyWhere's own window
    /// ([`own_window`]): what it notes since the last piece begins anew.
    fn piece_taken(&self) {}
}

/// The longest a request takes before it says
/// [`NoSelection::NotGivenAway`]: [`patience::READ_LIMIT`] and room for the
/// reading after it.
pub const ANSWER_LIMIT_MS: u64 = 6500;

/// Whether a selection can be read on request on `platform` at all: the
/// one answer for the shortcuts of the collected context
/// (`context_keys`), the settings and the first setup. Where it is no, the
/// platform's [`SelectionOnRequest`] answers every request with
/// [`NoSelection::Unavailable`] (`danywhere-platform`'s `selected_text`,
/// whose test holds the two together). macOS reads through Accessibility,
/// Windows through UI Automation ([`automation`]; an application that
/// gives nothing says so at the press, or gives what was copied from it),
/// Linux takes the primary selection, on X11 and Wayland alike
/// ([`primary`], which leaves out a password a password manager marked):
/// every system reads.
pub const fn reads_on_request(platform: KeyPlatform) -> bool {
    matches!(
        platform,
        KeyPlatform::Macos | KeyPlatform::Windows | KeyPlatform::Linux
    )
}

/// A system that reads nothing: the answer is always
/// [`NoSelection::Unavailable`].
pub struct NoSelectionReading;

impl SelectionOnRequest for NoSelectionReading {
    fn read_now(&self, _: &[String], _: bool, _: &dyn Fn()) -> SelectionAnswer {
        SelectionAnswer::None(NoSelection::Unavailable)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_system_reads_a_selection_on_request() {
        assert!(reads_on_request(KeyPlatform::Macos));
        assert!(reads_on_request(KeyPlatform::Windows));
        assert!(reads_on_request(KeyPlatform::Linux));
    }

    #[test]
    fn a_system_without_reading_says_so() {
        assert_eq!(
            NoSelectionReading.read_now(&[], true, &|| panic!("nothing waits")),
            SelectionAnswer::None(NoSelection::Unavailable)
        );
    }

    #[test]
    fn the_debug_output_of_an_answer_holds_no_text() {
        let answer = SelectionAnswer::Text(NewPiece {
            text: "secret words".into(),
            app_name: Some("Notes".into()),
            app_id: Some("com.apple.Notes".into()),
            window_title: Some("private title".into()),
        });
        let shown = format!("{answer:?}");
        assert!(
            !shown.contains("secret") && !shown.contains("private"),
            "{shown}"
        );
    }
}
