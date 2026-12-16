//! DanyWhere: the selected text of a dictation as values, and the decisions
//! about it that need no platform: what it goes along as
//! ([`selection_use`]), whether it is replaced ([`before_insert`],
//! [`may_insert`]) and where the text goes ([`Placement`]). Reading the
//! selection and moving the cursor are the platforms' (`selected_text`).
//!
//! Switched off by [`LOOKED_AT_BY_DICTATION`]: a dictation and a spoken
//! instruction no longer look at what is selected. What stays here behind
//! that switch goes with the old way (the card "Kontextablage löst
//! ‚Markierung als Kontext' ab"); the values History keeps of an entry from
//! before ([`SelectionUse`], `history_entry::EntrySelection`) stay.

use std::any::Any;
use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

pub use crate::prompt_frame::SelectionUse;

/// At most this many characters of a selection go along; a longer one is
/// cut ([`SelectedText::truncated`]).
pub const CHAR_LIMIT: usize = 8000;

/// How long the end of a recording waits for a read still under way.
pub const TAKE_LIMIT: Duration = Duration::from_millis(1000);

/// Whether a dictation or a spoken instruction looks at the text selected
/// in the application in front: reads it at the recording's start or at an
/// instruction's cut, sends it along, reworks it or places its text by it.
/// Never (user, 2026-12-16: "DanyWhere sollte sich überhaupt nicht mehr um
/// markierten Text kümmern, außer um ihn als Baustein zu erfassen"): a
/// selection goes along only as a piece, by "Add to Context" or "Add to Text"
/// (`selection_request`, `context_keys`), which this switch doesn't touch.
///
/// The one switch, which no system and no setting gets around: the start
/// asks for no read (`dictation_start`), the platform starts none whoever
/// asks, without Accessibility too (`selected_text::wanted`, which every
/// read and the copy with ⌘C after an instruction's cut go through), and
/// the flow takes none (`dictation_flow`), so no request carries a
/// selection and the text goes in as without one. Everything it leaves
/// unused goes with the old way.
pub const LOOKED_AT_BY_DICTATION: bool = false;

/// Where a selection was read from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SelectionSource {
    /// The focused element's `AXSelectedText` (macOS).
    Accessibility,
    /// The text markers of the element or of the web area above it (macOS:
    /// Safari, Mail, Chromium).
    TextMarkers,
    /// A copy with ⌘C, the clipboard put back afterwards.
    CopyKeys,
    /// The primary selection (Linux).
    Primary,
    /// The focused field's selection through DanyWhere's input method,
    /// without Accessibility (`without_accessibility`).
    InputMethod,
    /// iTerm2's session variable `selection`, by Apple event, without
    /// Accessibility.
    AppleEvent,
}

/// A range of text in UTF-16 code units, as `AXSelectedTextRange` has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextRange {
    pub location: usize,
    pub length: usize,
}

/// What a platform keeps of the element a selection was read from, to find
/// it again when the text goes in (macOS: the retained `AXUIElementRef` and
/// its text markers). Opaque here: the platform puts a type of its own in
/// ([`AnchorHandle::new`]) and takes it out again ([`AnchorHandle::get`]);
/// that type releases what it holds when the last clone goes.
#[derive(Clone)]
pub struct AnchorHandle(Arc<dyn Any + Send + Sync>);

impl AnchorHandle {
    pub fn new<T: Any + Send + Sync>(handle: T) -> Self {
        Self(Arc::new(handle))
    }

    /// The platform's handle, if it is a `T`.
    pub fn get<T: Any>(&self) -> Option<&T> {
        self.0.downcast_ref()
    }
}

impl fmt::Debug for AnchorHandle {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AnchorHandle(..)")
    }
}

/// Where a selection was, to tell at the end whether it is still selected.
#[derive(Debug, Clone)]
pub struct SelectionAnchor {
    /// The application's process.
    pub pid: i32,
    /// The selected range; `None` where the application gives none (Mail,
    /// a copy with ⌘C, Linux).
    pub range: Option<TextRange>,
    /// The platform's handle on the element; `None` in tests.
    pub handle: Option<AnchorHandle>,
}

/// A selection as read when a recording started.
#[derive(Debug, Clone)]
pub struct SelectedText {
    /// At most [`CHAR_LIMIT`] characters, cut at a character boundary.
    pub text: String,
    /// Its length in characters before it was cut (the overlay's count).
    pub chars: usize,
    /// It was longer than [`CHAR_LIMIT`].
    pub truncated: bool,
    // Read where selections are read (the read's log, the reader), which
    // Windows doesn't do yet.
    #[allow(dead_code)]
    pub source: SelectionSource,
    /// The application it was selected in.
    #[allow(dead_code)]
    pub app_id: String,
    pub app_name: String,
    pub anchor: Option<SelectionAnchor>,
}

impl SelectedText {
    /// The selection `raw` read from `source` in application `app` (id,
    /// name), cut to [`CHAR_LIMIT`] characters; `None` when it is blank.
    pub fn new(
        raw: &str,
        source: SelectionSource,
        app: (&str, &str),
        anchor: Option<SelectionAnchor>,
    ) -> Option<Self> {
        if raw.trim().is_empty() {
            return None;
        }
        let chars = raw.chars().count();
        // Cut after CHAR_LIMIT characters, never inside one.
        let text = match raw.char_indices().nth(CHAR_LIMIT) {
            Some((cut, _)) => raw[..cut].to_string(),
            None => raw.to_string(),
        };
        Some(Self {
            text,
            chars,
            truncated: chars > CHAR_LIMIT,
            source,
            app_id: app.0.to_string(),
            app_name: app.1.to_string(),
            anchor,
        })
    }

    /// A selection `text` in TextEdit, read through Accessibility, at
    /// `range`.
    #[cfg(any(test, feature = "test-support"))]
    pub fn for_test(text: &str, range: Option<TextRange>) -> Self {
        Self::new(
            text,
            SelectionSource::Accessibility,
            ("com.apple.TextEdit", "TextEdit"),
            Some(SelectionAnchor {
                pid: 4242,
                range,
                handle: None,
            }),
        )
        .expect("a test selection has text")
    }
}

/// What a dictation does with a selection read at its start: nothing
/// without "Send Context" (`sends`); with it, the selection is reworked when
/// `transcript` is blank and a `spoken_instruction` was heard, and goes
/// along as context otherwise.
pub fn selection_use(
    sends: bool,
    transcript: &str,
    spoken_instruction: Option<&str>,
) -> Option<SelectionUse> {
    if !sends {
        return None;
    }
    let instruction_alone = transcript.trim().is_empty()
        && crate::prompt_frame::spoken_instruction_text(spoken_instruction).is_some();
    Some(if instruction_alone {
        SelectionUse::Rework
    } else {
        SelectionUse::Context
    })
}

/// Where the cursor is when the text goes in, compared with the selection
/// read at the start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorAtEnd {
    /// The selection of the start is still selected.
    SameSelection,
    /// Another text is selected.
    OtherSelection,
    /// Nothing is selected: a caret.
    Caret,
    /// Can't be told.
    #[default]
    Unknown,
}

/// What happens to the cursor before the text goes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BeforeInsert {
    /// Nothing: the text goes where the cursor is, replacing a selection.
    Nothing,
    /// The selection collapses to its end, so the text goes after it.
    CollapseToEnd,
}

/// Whether the selection collapses before the text goes in, for a
/// selection `used` as it was (`None`: none went along), `truncated` or
/// not, with the cursor `at_end`. A selection that went along as context is
/// never replaced; a reworked one is, unless the model saw only part of it:
/// then, as for context, whatever is selected collapses to its end.
pub fn before_insert(
    used: Option<SelectionUse>,
    truncated: bool,
    at_end: CursorAtEnd,
) -> BeforeInsert {
    let after_a_selection = match at_end {
        CursorAtEnd::SameSelection | CursorAtEnd::OtherSelection => BeforeInsert::CollapseToEnd,
        CursorAtEnd::Caret | CursorAtEnd::Unknown => BeforeInsert::Nothing,
    };
    match used {
        // As before the selection went along: the text replaces it.
        None => BeforeInsert::Nothing,
        Some(SelectionUse::Context) => after_a_selection,
        // The result replaces the selection; where the cursor moved, it
        // goes there and the original stays.
        Some(SelectionUse::Rework) if !truncated => BeforeInsert::Nothing,
        Some(SelectionUse::Rework) => after_a_selection,
    }
}

/// Whether the text may go in where the cursor is now, for a selection
/// `used` as it was, `truncated` or not, with the cursor `at_end`, in the
/// application the selection was read in or not (`same_app`), once
/// collapsing gave `collapsed` (`None`: none was tried). With context, the
/// user's selection is never replaced in its application (coordinator,
/// 2026-11-30): unless nothing is selected there or the selection was
/// collapsed, the text waits on the clipboard; another application in
/// front as before. A rework the model saw all of replaces on purpose. One
/// it saw only the beginning of goes in only where it replaces nothing,
/// whatever application is in front (review of 2026-12-05, finding 3):
/// at a caret, or after a selection that collapsed; where that can't be
/// told (Linux and Windows always), it waits on the clipboard too, since
/// `same_app` is `false` there also when the selection's application is in
/// front.
pub fn may_insert(
    used: SelectionUse,
    truncated: bool,
    at_end: CursorAtEnd,
    same_app: bool,
    collapsed: Option<Collapsed>,
) -> bool {
    let collapsed_or_nothing_selected = || match at_end {
        CursorAtEnd::Caret => true,
        CursorAtEnd::SameSelection | CursorAtEnd::OtherSelection => {
            collapsed.is_some_and(|collapsed| collapsed != Collapsed::NotPossible)
        }
        CursorAtEnd::Unknown => false,
    };
    match used {
        SelectionUse::Rework if !truncated => true,
        SelectionUse::Rework => collapsed_or_nothing_selected(),
        SelectionUse::Context if !same_app => true,
        SelectionUse::Context => collapsed_or_nothing_selected(),
    }
}

/// How a selection was collapsed to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Collapsed {
    /// `AXSelectedTextRange` set to the range's end.
    #[default]
    ByRange,
    /// The text markers set to the range's end.
    ByTextMarkers,
    /// The → key.
    ByArrowKey,
    NotPossible,
}

/// What the text's insertion needs to know of the selection that went
/// along.
#[derive(Debug, Clone)]
pub struct Placement {
    pub used: SelectionUse,
    pub truncated: bool,
    pub anchor: Option<SelectionAnchor>,
    /// Where it was read from: without Accessibility
    /// ([`Placement::read_without_accessibility`]) the cursor can't be
    /// looked at, and the input method places the text.
    pub source: SelectionSource,
}

impl Placement {
    /// It was read without Accessibility (the input method, an Apple event).
    pub fn read_without_accessibility(&self) -> bool {
        matches!(
            self.source,
            SelectionSource::InputMethod | SelectionSource::AppleEvent
        )
    }

    /// A rework the model saw only the beginning of: its answer never takes
    /// the selection's place.
    pub fn cut_rework(&self) -> bool {
        self.used == SelectionUse::Rework && self.truncated
    }

    /// Whether the input method puts the text right after the field's
    /// selection rather than over it: for context, which is never replaced,
    /// and for a rework the model saw only part of (`before_insert`).
    pub fn insert_after_selection(&self) -> bool {
        match self.used {
            SelectionUse::Context => true,
            SelectionUse::Rework => self.truncated,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(raw: &str) -> Option<SelectedText> {
        SelectedText::new(
            raw,
            SelectionSource::Accessibility,
            ("com.apple.TextEdit", "TextEdit"),
            None,
        )
    }

    // --- SelectedText::new ---

    #[test]
    fn a_selection_longer_than_the_limit_is_cut_at_a_character_boundary_and_says_so() {
        // Two bytes a character: a cut by bytes would split one.
        let long = "ä".repeat(CHAR_LIMIT + 1);
        let selection = read(&long).expect("a selection");
        assert_eq!(selection.text.chars().count(), CHAR_LIMIT);
        assert_eq!(selection.text, "ä".repeat(CHAR_LIMIT));
        assert_eq!(selection.chars, CHAR_LIMIT + 1);
        assert!(selection.truncated);
        // Exactly the limit isn't cut.
        let exact = read(&"ä".repeat(CHAR_LIMIT)).expect("a selection");
        assert_eq!(exact.chars, CHAR_LIMIT);
        assert!(!exact.truncated);
        // A short one goes as it is, with its spaces.
        let short = read(" Hallo Welt\n").expect("a selection");
        assert_eq!(short.text, " Hallo Welt\n");
        assert_eq!(short.chars, 12);
        assert!(!short.truncated);
    }

    #[test]
    fn a_blank_selection_is_none() {
        for blank in ["", " ", "\n\t "] {
            assert!(read(blank).is_none(), "{blank:?}");
        }
    }

    // --- selection_use ---

    #[test]
    fn without_send_context_the_selection_takes_no_part() {
        assert_eq!(selection_use(false, "a dictation", None), None);
        assert_eq!(selection_use(false, "", Some("translate it")), None);
        assert_eq!(selection_use(false, "", None), None);
    }

    #[test]
    fn a_dictation_with_text_uses_the_selection_as_context() {
        assert_eq!(
            selection_use(true, "a dictation", None),
            Some(SelectionUse::Context)
        );
        assert_eq!(
            selection_use(true, "a dictation", Some("make it formal")),
            Some(SelectionUse::Context)
        );
        // Without text and without an instruction there is nothing to
        // rework.
        assert_eq!(selection_use(true, "", None), Some(SelectionUse::Context));
        assert_eq!(
            selection_use(true, "", Some("  ")),
            Some(SelectionUse::Context)
        );
    }

    #[test]
    fn an_instruction_alone_reworks_the_selection() {
        assert_eq!(
            selection_use(true, "", Some("translate it into Polish")),
            Some(SelectionUse::Rework)
        );
        assert_eq!(
            selection_use(true, " \n", Some("translate it into Polish")),
            Some(SelectionUse::Rework)
        );
    }

    // --- before_insert ---

    const CURSORS: [CursorAtEnd; 4] = [
        CursorAtEnd::SameSelection,
        CursorAtEnd::OtherSelection,
        CursorAtEnd::Caret,
        CursorAtEnd::Unknown,
    ];

    #[test]
    fn before_insert_never_replaces_a_selection_sent_as_context() {
        for truncated in [false, true] {
            for (at_end, expected) in [
                (CursorAtEnd::SameSelection, BeforeInsert::CollapseToEnd),
                (CursorAtEnd::OtherSelection, BeforeInsert::CollapseToEnd),
                (CursorAtEnd::Caret, BeforeInsert::Nothing),
                (CursorAtEnd::Unknown, BeforeInsert::Nothing),
            ] {
                assert_eq!(
                    before_insert(Some(SelectionUse::Context), truncated, at_end),
                    expected,
                    "{at_end:?}, truncated {truncated}"
                );
            }
        }
    }

    #[test]
    fn a_reworked_selection_is_replaced_unless_it_was_cut() {
        for at_end in CURSORS {
            assert_eq!(
                before_insert(Some(SelectionUse::Rework), false, at_end),
                BeforeInsert::Nothing,
                "{at_end:?}"
            );
        }
        // The model saw only part of it: the cursor is placed as for
        // context, after whatever is selected.
        for (at_end, expected) in [
            (CursorAtEnd::SameSelection, BeforeInsert::CollapseToEnd),
            (CursorAtEnd::OtherSelection, BeforeInsert::CollapseToEnd),
            (CursorAtEnd::Caret, BeforeInsert::Nothing),
            (CursorAtEnd::Unknown, BeforeInsert::Nothing),
        ] {
            assert_eq!(
                before_insert(Some(SelectionUse::Rework), true, at_end),
                expected,
                "{at_end:?}, cut"
            );
        }
    }

    #[test]
    fn an_end_without_context_leaves_the_cursor_alone() {
        for truncated in [false, true] {
            for at_end in CURSORS {
                assert_eq!(
                    before_insert(None, truncated, at_end),
                    BeforeInsert::Nothing,
                    "{at_end:?}, truncated {truncated}"
                );
            }
        }
    }

    const COLLAPSED: [Collapsed; 3] = [
        Collapsed::ByRange,
        Collapsed::ByTextMarkers,
        Collapsed::ByArrowKey,
    ];

    #[test]
    fn with_context_the_selection_is_never_replaced_in_its_application() {
        use CursorAtEnd::*;
        use SelectionUse::*;
        // Cut or not makes no difference to a selection sent as context.
        for cut in [false, true] {
            // In its application: only once collapsed, or with nothing selected.
            for done in COLLAPSED {
                assert!(may_insert(Context, cut, SameSelection, true, Some(done)));
                assert!(may_insert(Context, cut, OtherSelection, true, Some(done)));
            }
            for at_end in [SameSelection, OtherSelection] {
                assert!(
                    !may_insert(Context, cut, at_end, true, Some(Collapsed::NotPossible)),
                    "{at_end:?}"
                );
            }
            assert!(
                !may_insert(Context, cut, Unknown, true, None),
                "can't be told"
            );
            assert!(may_insert(Context, cut, Caret, true, None));
            // Another application in front: as before.
            for at_end in CURSORS {
                assert!(may_insert(Context, cut, at_end, false, None), "{at_end:?}");
                assert!(
                    may_insert(Context, cut, at_end, false, Some(Collapsed::NotPossible)),
                    "{at_end:?}"
                );
            }
        }
    }

    #[test]
    fn a_rework_the_model_saw_all_of_replaces_on_purpose() {
        for at_end in CURSORS {
            for same_app in [true, false] {
                for done in [None, Some(Collapsed::NotPossible), Some(Collapsed::ByRange)] {
                    assert!(
                        may_insert(SelectionUse::Rework, false, at_end, same_app, done),
                        "{at_end:?}, same app {same_app}, {done:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_cut_rework_goes_in_only_where_it_replaces_nothing() {
        use CursorAtEnd::*;
        let cut = |at_end, same_app, collapsed| {
            may_insert(SelectionUse::Rework, true, at_end, same_app, collapsed)
        };
        // Whatever application is in front, and where that can't be told
        // (`same_app` is `false` there too): the model saw only the
        // selection's beginning, so its answer never takes a selection's
        // place.
        for same_app in [true, false] {
            // Nothing is selected: nothing to replace.
            assert!(cut(Caret, same_app, None), "same app {same_app}");
            for at_end in [SameSelection, OtherSelection] {
                // Collapsed: the text goes after it.
                for done in COLLAPSED {
                    assert!(
                        cut(at_end, same_app, Some(done)),
                        "{at_end:?}, same app {same_app}, {done:?}"
                    );
                }
                // Still selected: it waits.
                for failed in [Some(Collapsed::NotPossible), None] {
                    assert!(
                        !cut(at_end, same_app, failed),
                        "{at_end:?}, same app {same_app}, {failed:?}"
                    );
                }
            }
            // Can't be told (Linux and Windows always): it waits.
            for done in [None, Some(Collapsed::NotPossible)] {
                assert!(
                    !cut(Unknown, same_app, done),
                    "same app {same_app}, {done:?}"
                );
            }
        }
    }

    #[test]
    fn only_a_cut_rework_is_a_rework_that_stays() {
        let placement = |used, truncated| Placement {
            used,
            truncated,
            anchor: None,
            source: SelectionSource::Accessibility,
        };
        assert!(placement(SelectionUse::Rework, true).cut_rework());
        assert!(!placement(SelectionUse::Rework, false).cut_rework());
        assert!(!placement(SelectionUse::Context, true).cut_rework());
        assert!(!placement(SelectionUse::Context, false).cut_rework());
    }
}
