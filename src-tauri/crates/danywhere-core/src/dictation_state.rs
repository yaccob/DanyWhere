//! The state a dictation keeps between the calls that make it up: the
//! recording session, what the last dictation was made with, the overlay's
//! look, the hold on the input source, the spoken instruction, the
//! instruction field's wait, the dictation whose text goes on the
//! clipboard, the keys sent after a text, when the live overlay's text
//! was complete and the run of audio the overlay's sign of a server is
//! about. The app owns one
//! [`DictationState`] in its state and hands it (or one of its parts) to
//! the code that needs it; tests make their own, so they no longer share
//! it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::collected_pill::CollectedPill;
use crate::delivery::RecordingHold;
use crate::dictation_flow::instruction::InstructionSlot;
use crate::dictation_key_inserts::ClipboardRequest;
use crate::field_dictation::FieldWait;
use crate::live_text_end::TextOnScreen;
use crate::notices::Notice;
use crate::overlay_look::SessionLook;
use crate::own_keys::OwnKeys;
use crate::profile_redo::LastDictation;
use crate::server_sign::{SignPort, SignRun, SignTold};
use crate::settings::AppSettings;
use crate::transcription_coordinator::PhaseBoard;

pub mod notice_return;
mod overlay_turn;
pub use overlay_turn::OverlayVoice;

use notice_return::NoticeReturn;

/// Counts the recording sessions, so a late step of an earlier session
/// (a paste, a hidden overlay) doesn't touch a newer one: the newest
/// session has the overlay ([`overlay_turn`]).
#[derive(Default)]
pub struct RecordingSessions {
    current: AtomicU64,
    /// The newest session and the start that began it
    /// ([`PhaseBoard::start`]), read together.
    begun: Mutex<Begun>,
    /// Held while a session begins and while a dictation looks whether it
    /// is still the newest and changes the overlay.
    turn: Mutex<()>,
    /// An older dictation's notice that waits for the overlay to be free.
    owed: Mutex<Option<Notice>>,
    /// When the newest session began, in milliseconds since the Unix epoch:
    /// a text piece collected after it goes after what is spoken in it
    /// (`context_collection::text`).
    began_at_ms: std::sync::atomic::AtomicI64,
}

/// A recording session and the start that began it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Begun {
    pub session: u64,
    pub start: u64,
}

impl RecordingSessions {
    /// The current recording session.
    pub fn current(&self) -> u64 {
        self.current.load(Ordering::SeqCst)
    }

    /// The current recording session with the start that began it.
    pub fn begun(&self) -> Begun {
        *self.begun.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A new recording session begins, outside any start (tests); its
    /// number.
    #[cfg(test)]
    pub fn begin(&self) -> u64 {
        self.begin_in(0)
    }

    /// The start `board` published last begins its recording session; its
    /// number. Waits for an older dictation's change of the overlay under
    /// way ([`RecordingSessions::if_current`]).
    pub fn begin_for(&self, board: &PhaseBoard) -> u64 {
        self.begin_in(board.start())
    }

    fn begin_in(&self, start: u64) -> u64 {
        let _turn = self.turn();
        let mut begun = self.begun.lock().unwrap_or_else(PoisonError::into_inner);
        let session = self.current.fetch_add(1, Ordering::SeqCst) + 1;
        *begun = Begun { session, start };
        self.began_at_ms
            .store(chrono::Utc::now().timestamp_millis(), Ordering::SeqCst);
        session
    }

    /// When the newest session began, in milliseconds since the Unix
    /// epoch; 0 before the first.
    pub fn began_at_ms(&self) -> i64 {
        self.began_at_ms.load(Ordering::SeqCst)
    }
}

/// The app's state of the dictation in progress (see the module).
#[derive(Default)]
pub struct DictationState {
    sessions: RecordingSessions,
    last_dictation: LastDictation,
    overlay_look: SessionLook,
    recording_hold: RecordingHold,
    instruction: InstructionSlot,
    field: FieldWait,
    clipboard_request: ClipboardRequest,
    collected_pill: CollectedPill,
    own_keys: OwnKeys,
    text_on_screen: TextOnScreen,
    notice_return: NoticeReturn,
    server_sign: SignTold,
}

impl DictationState {
    /// The recording sessions.
    pub fn sessions(&self) -> &RecordingSessions {
        &self.sessions
    }

    /// What the last dictation was made with.
    pub fn last_dictation(&self) -> &LastDictation {
        &self.last_dictation
    }

    /// The look of the dictation the overlay shows.
    pub fn overlay_look(&self) -> &SessionLook {
        &self.overlay_look
    }

    /// The hold the running recording took on the input source.
    pub fn recording_hold(&self) -> &RecordingHold {
        &self.recording_hold
    }

    /// The spoken instruction waiting for its dictation's end.
    pub fn instruction(&self) -> &InstructionSlot {
        &self.instruction
    }

    /// The instruction field's wait.
    pub fn field(&self) -> &FieldWait {
        &self.field
    }

    /// The dictation whose text goes on the clipboard ("Copy Last
    /// Transcript", or an app in front that missed the shortcut).
    pub fn clipboard_request(&self) -> &ClipboardRequest {
        &self.clipboard_request
    }

    /// The collected context's number in the pill of the dictation the
    /// overlay shows.
    pub fn collected_pill(&self) -> &CollectedPill {
        &self.collected_pill
    }

    /// The keys DanyWhere sent after a dictation's text and hasn't heard
    /// back from yet, which no shortcut takes for the person's.
    pub fn own_keys(&self) -> &OwnKeys {
        &self.own_keys
    }

    /// When the live overlay's text was complete, so the overlay stays a
    /// moment for its last words (`live_text_end`).
    pub fn text_on_screen(&self) -> &TextOnScreen {
        &self.text_on_screen
    }

    /// What the overlay shows once a notice on it is over
    /// ([`notice_return`]).
    pub fn notice_return(&self) -> &NoticeReturn {
        &self.notice_return
    }

    /// The run of audio the overlay's sign of a server is about, and what
    /// the overlay was last told of it (`server_sign::told`).
    pub fn server_sign(&self) -> &SignTold {
        &self.server_sign
    }

    /// A dictation's profile goes on the overlay with a run of audio that
    /// begins (a dictation starts, its profile changes at its end, a redo
    /// for another profile starts): its pills take `look`, the settings of
    /// their place and style, and, where the overlay shows with that look,
    /// the sign of a server is asked about `run` and told through `sign`,
    /// whatever it was told before. Whether the overlay shows: only then
    /// does the app hand it the profile. The one way to both, so that no
    /// profile reaches the overlay without its run's sign.
    ///
    /// `run` is `None` where the profile changes on the overlay of a
    /// dictation that runs while nothing of the dictation's own run changes
    /// ("Paste Last Transcript" during a recording, which shows a redo's
    /// run aside of it at most, [`Self::sign_aside`]): the signs stay the
    /// dictation's.
    pub fn dictation_profile(
        &self,
        look: &AppSettings,
        run: Option<SignRun<'_>>,
        sign: &dyn SignPort,
    ) -> bool {
        let Some(run) = run else {
            return self.overlay_look.enabled(true);
        };
        self.overlay_look.begin(look);
        // The look just begun decides; the settings in use don't count.
        let shows = self.overlay_look.enabled(true);
        self.server_sign.begin(run, shows, sign);
        shows
    }

    /// A redo with audio of its own runs while a dictation does: the
    /// overlay's signs are about its `run` until it ends (`None`), and then
    /// the dictation's again (`SignTold::aside`, `SignTold::back`).
    pub fn sign_aside(&self, run: Option<SignRun<'_>>, sign: &dyn SignPort) {
        match run {
            Some(run) => self.server_sign.aside(run, sign),
            None => self.server_sign.back(sign),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_states_count_their_own_sessions() {
        let one = DictationState::default();
        let other = DictationState::default();
        let before = other.sessions().current();
        let begun = one.sessions().begin();
        assert_eq!(one.sessions().current(), begun);
        assert_eq!(
            other.sessions().current(),
            before,
            "the other state's session stays"
        );
    }

    /// A dictation's profile reaches the overlay only together with its
    /// run's sign of a server: where the overlay shows with the look, the
    /// sign is asked about the run and told; where it doesn't, nothing is
    /// asked, and the tray's looks ask nothing either.
    #[test]
    fn a_profile_on_the_overlay_begins_its_runs_sign_where_the_overlay_shows() {
        use crate::server_sign::told::testing::SignBoard;
        use crate::settings::OverlayStyle;
        let board = SignBoard::default();
        let state = DictationState::default();
        let mut look = crate::settings::get_default_settings();
        look.selected_model = "whisper-small".to_string();

        look.overlay_style = OverlayStyle::None;
        assert!(!state.dictation_profile(
            &look,
            Some(SignRun::dictation(&look, Some(false))),
            &board
        ));
        state.server_sign().look(&board);
        assert_eq!(board.told(), vec![]);
        assert_eq!(state.server_sign().run_model(), None);

        for style in [OverlayStyle::Minimal, OverlayStyle::Live] {
            look.overlay_style = style;
            assert!(state.dictation_profile(
                &look,
                Some(SignRun::dictation(&look, Some(false))),
                &board
            ));
            assert_eq!(
                state.server_sign().run_model().as_deref(),
                Some("whisper-small"),
                "{style:?}"
            );
        }
        // Told at each run's start, whatever it was told before.
        assert_eq!(board.told(), vec![None, None]);
        let no_audio = SignRun {
            audio: None,
            text: &look,
            post_process: Some(false),
        };
        assert!(state.dictation_profile(&look, Some(no_audio), &board));
        assert_eq!(state.server_sign().run_model(), None);
    }
}
