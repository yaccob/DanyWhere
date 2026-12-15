//! The recording state the tray shows, a value type in the core. It is
//! what the coordinator's phase looks like in the tray
//! (`transcription_coordinator::DictationPhase::tray`), which the tray
//! (`tray`) draws and `surface::Surface::dictation_phase` answers with.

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
