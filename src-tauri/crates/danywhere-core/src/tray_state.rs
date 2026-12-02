//! The recording state the tray shows, a value type in the core. The
//! dictation reports it (`dictation_flow::ports::Report::tray`,
//! `dictation_start`) and the tray (`tray`) draws it. Every start, finish and
//! cancel of a dictation sets it, so it's also the record of whether one is
//! running (`surface::Surface::dictation_phase`).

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
