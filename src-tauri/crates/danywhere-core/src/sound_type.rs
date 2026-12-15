//! The events a feedback sound marks, for the decisions which one plays
//! (`delivery::sound_after_dictation`); `audio_feedback` plays them (moved
//! from there in strand W4c, 2026-12-02).

/// The events a feedback sound marks. DanyWhere: each has a pitch of its own,
/// rising from the first to the last (user, 2026-11-27): start E4,
/// instruction B4, stop E5, done G♯5, and the waiting sound as the done one;
/// a cancel falls below them all, to B3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundType {
    /// DanyWhere: a dictation was cancelled (Escape, the overlay's ✕, the
    /// tray's Cancel; `app_ports::cancel::cancel_current_operation`).
    Cancel,
    Start,
    /// DanyWhere: an instruction key cut the recording for a spoken
    /// instruction (`dictation_flow::instruction::begin`).
    Instruction,
    Stop,
    /// DanyWhere: the transcript was left on the clipboard, and the user has
    /// to paste it; "waiting" in the sound file.
    Clipboard,
    /// DanyWhere: a dictation is completely done, post-processing included,
    /// however it was delivered (`delivery::sound_after_dictation`).
    Done,
}

impl SoundType {
    /// Every event, in the order a dictation plays them and the cancel last,
    /// as the sound file lists them.
    pub const ALL: [SoundType; 6] = [
        SoundType::Start,
        SoundType::Instruction,
        SoundType::Stop,
        SoundType::Done,
        SoundType::Clipboard,
        SoundType::Cancel,
    ];

    /// The event's name in the sound file (`sound_file`).
    pub fn event_name(self) -> &'static str {
        match self {
            SoundType::Cancel => "cancel",
            SoundType::Start => "start",
            SoundType::Instruction => "instruction",
            SoundType::Stop => "stop",
            SoundType::Done => "done",
            SoundType::Clipboard => "waiting",
        }
    }
}
