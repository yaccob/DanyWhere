//! DanyWhere: the collected context in the menu bar (the tray): how many
//! pieces there are, beside the icon where the system shows text there
//! (macOS, and Linux where the desktop shows an indicator's label), else in
//! the tooltip (Windows); nothing at zero. The menu gets one line with the
//! pieces and the characters, and "Remove Last Piece" and "Remove All
//! Pieces", greyed out at zero. It counts the pieces of both collections,
//! text and context (`Tallies::all`).

use crate::append_text::KeyPlatform;
use crate::context_collection::Tally;
use crate::tray_i18n::TrayStrings;

/// The collected context as the tray shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrayCount {
    /// The text beside the icon; `None`: none.
    pub title: Option<String>,
    /// What the tooltip adds on its own line; `None`: nothing.
    pub tooltip: Option<String>,
    /// The menu's line.
    pub line: String,
    /// Whether "Remove Last Piece" and "Remove All Pieces" can be chosen.
    pub can_remove: bool,
}

/// The tray's count for `tally` on `platform`, in `strings`' language.
pub fn tray_count(tally: Tally, platform: KeyPlatform, strings: &TrayStrings) -> TrayCount {
    if tally.pieces == 0 {
        return TrayCount {
            title: None,
            tooltip: None,
            line: strings.collected_context_empty.clone(),
            can_remove: false,
        };
    }
    let pieces = tally.pieces.to_string();
    let (title, tooltip) = match platform {
        KeyPlatform::Macos | KeyPlatform::Linux => (Some(pieces.clone()), None),
        KeyPlatform::Windows => (
            None,
            Some(
                strings
                    .collected_context_tooltip
                    .replace("{{pieces}}", &pieces),
            ),
        ),
    };
    TrayCount {
        title,
        tooltip,
        line: strings
            .collected_context_tally
            .replace("{{pieces}}", &pieces)
            .replace("{{chars}}", &tally.chars.to_string()),
        can_remove: true,
    }
}
