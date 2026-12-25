//! DanyWhere: the collected pieces in the menu bar (the tray), both
//! collections, text and context, under the names the overlay and the page
//! "Pieces" give them.
//!
//! Beside the icon, where the system shows text there (macOS, and Linux
//! where the desktop shows an indicator's label), the numbers of both as
//! "text · context" ("2 · 3"), else in the tooltip (Windows); nothing while
//! both are empty. The menu has a line for each collection with its pieces
//! and characters, which opens the page, below it each of its pieces with
//! its application and the beginning of its text ([`TrayPiece`]), whose
//! submenu looks at it, moves it to the other collection, moves it up and
//! removes it, and "Clear Text", "Clear Context" and "Remove Last Piece",
//! greyed out where there is nothing to remove. What was removed a moment ago
//! has a line there that brings it back ([`tray_undos`]).
//!
//! Disabled text (`crate::context_collection::disabled`) stays in the menu,
//! its line and each of its pieces saying so in words, which a screen
//! reader reads and which need no colour; the numbers beside the icon and
//! in the tooltip count only what goes along with the next dictation, and
//! show nothing where nothing goes.
//!
//! A piece's beginning is the only text of a piece that leaves the
//! collection here; it goes to the menu and never to the log.

use crate::append_text::KeyPlatform;
use crate::context_collection::{CollectedPiece, RemovedPieces, Role, Tally};
use crate::tray_i18n::TrayStrings;

/// How many pieces of one collection the menu lists; the rest are on the
/// page, which the line after them opens.
pub const MENU_PIECES: usize = 10;

/// How many characters of a piece's text its line shows, before "…".
pub const BEGINNING_CHARS: usize = 32;

/// One piece as the menu lists it.
#[derive(Clone, PartialEq, Eq)]
pub struct TrayPiece {
    pub id: String,
    /// Its application and the beginning of its text, on one line.
    pub label: String,
    /// It is the first of its collection: it can't move up.
    pub first: bool,
}

/// Without the label, which holds the beginning of a text.
impl std::fmt::Debug for TrayPiece {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrayPiece")
            .field("id", &self.id)
            .field("label_chars", &self.label.chars().count())
            .field("first", &self.first)
            .finish()
    }
}

/// One collection as the menu shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayRole {
    /// The line with its numbers, or that it is empty.
    pub line: String,
    /// Its first pieces, in its order ([`MENU_PIECES`] at most).
    pub pieces: Vec<TrayPiece>,
    /// The line for the pieces the menu leaves out; `None`: none left out.
    pub more: Option<String>,
    /// Whether it has pieces: "Clear Text" or "Clear Context" can be chosen.
    pub can_clear: bool,
}

/// The collected pieces as the tray shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayCount {
    /// The text beside the icon; `None`: none.
    pub title: Option<String>,
    /// What the tooltip adds on its own line; `None`: nothing.
    pub tooltip: Option<String>,
    pub text: TrayRole,
    pub context: TrayRole,
    /// Whether "Remove Last Piece" can be chosen.
    pub can_remove: bool,
    /// What was removed a moment ago and can be brought back, the newest
    /// first ([`tray_undos`]).
    pub undos: Vec<TrayUndo>,
}

/// One removal the menu can take back.
#[derive(Clone, PartialEq, Eq)]
pub struct TrayUndo {
    /// `context_collection::RemovedPieces::removal`.
    pub removal: u32,
    /// "Bring Back: Mail · Dear Ingrid, … (+2)".
    pub label: String,
}

/// Without the label, which holds the beginning of a text.
impl std::fmt::Debug for TrayUndo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TrayUndo")
            .field("removal", &self.removal)
            .field("label_chars", &self.label.chars().count())
            .finish()
    }
}

/// How many removals the menu offers to take back.
pub const MENU_UNDOS: usize = 3;

/// The menu's lines that bring back what was removed (`removed`, the newest
/// last), the newest first: the first piece of each and how many more came
/// with it.
pub fn tray_undos(removed: &[RemovedPieces], strings: &TrayStrings) -> Vec<TrayUndo> {
    removed
        .iter()
        .rev()
        .take(MENU_UNDOS)
        .map(|held| {
            let mut piece = named(held.app_name.as_deref(), &held.text, strings);
            if held.pieces > 1 {
                piece = format!("{piece} (+{})", held.pieces - 1);
            }
            TrayUndo {
                removal: held.removal,
                label: strings.bring_back_piece.replace("{{piece}}", &piece),
            }
        })
        .collect()
}

/// The tray's count for `pieces` (both collections, each in its order) on
/// `platform`, in `strings`' language.
pub fn tray_count(
    pieces: &[CollectedPiece],
    platform: KeyPlatform,
    strings: &TrayStrings,
) -> TrayCount {
    let text = role(pieces, Role::Text, strings);
    let context = role(pieces, Role::Context, strings);
    let going = |role: Role| tally_of(pieces, role).pieces;
    let tally = |role: Role| going(role).to_string();
    let any = !pieces.is_empty();
    let goes = going(Role::Text) + going(Role::Context) > 0;
    let (title, tooltip) = match (goes, platform) {
        (false, _) => (None, None),
        (true, KeyPlatform::Macos | KeyPlatform::Linux) => (
            Some(format!("{} · {}", tally(Role::Text), tally(Role::Context))),
            None,
        ),
        (true, KeyPlatform::Windows) => (
            None,
            Some(
                strings
                    .collected_tooltip
                    .replace("{{text}}", &tally(Role::Text))
                    .replace("{{context}}", &tally(Role::Context)),
            ),
        ),
    };
    TrayCount {
        title,
        tooltip,
        text,
        context,
        can_remove: any,
        undos: Vec::new(),
    }
}

/// What of `role` goes along with the next dictation: disabled text
/// doesn't.
fn tally_of(pieces: &[CollectedPiece], role: Role) -> Tally {
    let of_role = pieces
        .iter()
        .filter(|piece| piece.role == role && !piece.is_disabled_text());
    Tally {
        pieces: of_role.clone().count(),
        chars: of_role.map(|piece| piece.text.chars().count()).sum(),
    }
}

fn role(pieces: &[CollectedPiece], role: Role, strings: &TrayStrings) -> TrayRole {
    let new = tally_of(pieces, role);
    let all = pieces.iter().filter(|piece| piece.role == role);
    let disabled = Tally {
        pieces: all.clone().filter(|piece| piece.is_disabled_text()).count(),
        chars: all
            .clone()
            .filter(|piece| piece.is_disabled_text())
            .map(|piece| piece.text.chars().count())
            .sum(),
    };
    let (filled, empty) = match role {
        Role::Text => (&strings.collected_text_tally, &strings.collected_text_empty),
        Role::Context => (
            &strings.collected_context_tally,
            &strings.collected_context_empty,
        ),
    };
    let (filled, tally) = if new.pieces == 0 && disabled.pieces > 0 {
        (&strings.collected_text_disabled_tally, disabled)
    } else {
        (filled, new)
    };
    let count = all.count();
    if count == 0 {
        return TrayRole {
            line: empty.clone(),
            ..TrayRole::default()
        };
    }
    let listed: Vec<TrayPiece> = pieces
        .iter()
        .filter(|piece| piece.role == role)
        .take(MENU_PIECES)
        .enumerate()
        .map(|(index, piece)| TrayPiece {
            id: piece.id.clone(),
            label: label(piece, role, strings),
            first: index == 0,
        })
        .collect();
    let left_out = count - listed.len();
    TrayRole {
        line: filled
            .replace("{{pieces}}", &tally.pieces.to_string())
            .replace("{{chars}}", &tally.chars.to_string()),
        pieces: listed,
        more: (left_out > 0).then(|| {
            strings
                .collected_more
                .replace("{{count}}", &left_out.to_string())
        }),
        can_clear: true,
    }
}

/// A piece's line: its collection, its application and the beginning of its
/// text, its white space (line breaks too) made single spaces. The
/// collection comes first, so a screen reader that reads the line alone
/// says where the piece is.
pub fn label(piece: &CollectedPiece, role: Role, strings: &TrayStrings) -> String {
    let in_role = match role {
        Role::Text if piece.disabled => &strings.piece_in_text_disabled,
        Role::Text => &strings.piece_in_text,
        Role::Context => &strings.piece_in_context,
    };
    in_role.replace(
        "{{piece}}",
        &named(piece.app_name.as_deref(), &piece.text, strings),
    )
}

/// The application `app` and the beginning of `text`.
fn named(app: Option<&str>, text: &str, strings: &TrayStrings) -> String {
    let app = app
        .filter(|name| !name.trim().is_empty())
        .unwrap_or(&strings.piece_unknown_app);
    format!("{app} · {}", beginning(text))
}

/// The first [`BEGINNING_CHARS`] characters of `text` on one line, with
/// "…" where it goes on.
pub fn beginning(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let line = words.join(" ");
    let mut chars = line.chars();
    let head: String = chars.by_ref().take(BEGINNING_CHARS).collect();
    if chars.next().is_some() {
        format!("{}…", head.trim_end())
    } else {
        head
    }
}
