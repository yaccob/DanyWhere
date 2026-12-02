//! DanyWhere: the tray icon's state, as the dictation reports it
//! (`dictation_flow::ports::Report::tray`, `dictation_start`). A value of the
//! core; the tray (`tray`) draws it.

/// What the tray icon shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayIconState {
    Idle,
    Recording,
    Transcribing,
}

impl TrayIconState {
    /// Recording and Transcribing share the same menu ("Cancel" instead of the
    /// model submenu), so only the idle/busy distinction matters for the menu.
    pub fn is_busy(self) -> bool {
        self != TrayIconState::Idle
    }
}
