//! The state a dictation keeps between the calls that make it up: the
//! recording session, what the last dictation was made with, the overlay's
//! look, the hold on the input source, the spoken instruction, the
//! instruction field's wait, the dictation whose text goes on the
//! clipboard, the keys sent after a text, when the live overlay's text
//! was complete, the wait for a language model that "Insert" ends, the run of audio the overlay's sign of a server is
//! about and the overlay's following of the screen with the focus. The app owns one
//! [`DictationState`] in its state and hands it (or one of its parts) to
//! the code that needs it; tests make their own, so they no longer share
//! it.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use crate::app_profiles::OverlayProfile;
use crate::collected_pill::CollectedPill;
use crate::delivery::RecordingHold;
use crate::dictation_flow::instruction::InstructionSlot;
use crate::dictation_key_inserts::ClipboardRequest;
use crate::field_dictation::FieldWait;
use crate::history_versions::StepServer;
use crate::live_text_end::TextOnScreen;
use crate::notices::Notice;
use crate::overlay_look::SessionLook;
use crate::own_keys::OwnKeys;
use crate::profile_redo::LastDictation;
use crate::server_sign::{RedoSign, SignPort, SignRun, SignTold};
use crate::settings::AppSettings;
use crate::transcription_coordinator::PhaseBoard;

pub mod notice_return;
mod overlay_turn;
pub use overlay_turn::OverlayVoice;

use notice_return::NoticeReturn;

/// How long an owed notice may be missing from the active ones before it
/// counts as dismissed ([`DictationState::notice_owed`]): far longer than
/// the moment between owing a notice and raising it.
pub const NOTICE_RAISED_WITHIN: std::time::Duration = std::time::Duration::from_secs(1);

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
    /// Since when the restart's looks found the owed notice not among the
    /// active ones ([`RecordingSessions::notice_owed_while`]).
    owed_missing_since: Mutex<Option<std::time::Instant>>,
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
    delivery_turn: crate::end_run::DeliveryTurn,
    overlay_follow: crate::overlay_follow::OverlayFollow,
    name_check_told: crate::word_check_failure::Told,
    insert_now: crate::insert_now::InsertNow,
    offered_recording: crate::offered_recording::RecordingOffer,
}

impl DictationState {
    /// The recording sessions.
    pub fn sessions(&self) -> &RecordingSessions {
        &self.sessions
    }

    /// Whether a notice waits for the overlay to be free at `now`: a
    /// dictation's that a newer session kept from it, or that of keys not
    /// sent, while it is still `active` (the notices hold one of its source
    /// and code, as read before this question). One the person dismissed,
    /// or a newer notice replaced, waits no more and is forgotten, whatever
    /// became of the overlay meanwhile; but only once the looks found it
    /// missing for [`NOTICE_RAISED_WITHIN`]: each place that owes a notice
    /// owes it first and raises it after, and a look in between finds it
    /// owed and not raised yet.
    pub fn notice_owed(
        &self,
        active: impl Fn(crate::notices::NoticeSource, crate::notices::NoticeCode) -> bool,
        now: std::time::Instant,
    ) -> bool {
        let sessions = self.sessions.notice_owed_while(&active, now);
        let keys = self.own_keys.notice_owed_while(&active, now);
        sessions || keys
    }

    /// What the last dictation was made with.
    pub fn last_dictation(&self) -> &LastDictation {
        &self.last_dictation
    }

    /// The look of the dictation the overlay shows.
    pub fn overlay_look(&self) -> &SessionLook {
        &self.overlay_look
    }

    /// The overlay following the screen with the focus, and the profile
    /// its pill names while the recording runs (`overlay_follow`).
    pub fn overlay_follow(&self) -> &crate::overlay_follow::OverlayFollow {
        &self.overlay_follow
    }

    /// The turn the steps of a dictation's end run in
    /// (`end_run::DeliveryTurn`).
    pub fn delivery_turn(&self) -> &crate::end_run::DeliveryTurn {
        &self.delivery_turn
    }

    /// When each failure of the word lists' check was last told
    /// (`word_check_failure`).
    pub fn name_check_told(&self) -> &crate::word_check_failure::Told {
        &self.name_check_told
    }

    /// The dictation whose wait for a language model "Insert" ends now
    /// (`insert_now`).
    pub fn insert_now(&self) -> &crate::insert_now::InsertNow {
        &self.insert_now
    }

    /// "Insert" of the recording that runs, where no key ends it with its
    /// text (`offered_recording`).
    pub fn offered_recording(&self) -> &crate::offered_recording::RecordingOffer {
        &self.offered_recording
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

    /// A dictation's profile goes on the overlay with its run (it starts,
    /// its profile changes at its end), in the newest recording session:
    /// its pills take `look`, the settings of their place and style, and,
    /// where the overlay shows with that look, the session's run on the
    /// board of signs is `run`, shown with `profile` (`SignTold::begin`).
    /// Whether the overlay shows: only then does the app hand it a profile
    /// without a run. The one way to both, so that no profile reaches the
    /// overlay without its run's signs.
    ///
    /// `run` is `None` where the profile changes on the overlay while
    /// nothing of the dictation's own run changes: the signs stay.
    pub fn dictation_profile(
        &self,
        look: &AppSettings,
        profile: Option<&OverlayProfile>,
        run: Option<SignRun<'_>>,
        sign: &dyn SignPort,
    ) -> bool {
        let Some(run) = run else {
            return self.overlay_look.enabled(true);
        };
        self.overlay_look.begin(look);
        // The look just begun decides; the settings in use don't count.
        let shows = self.overlay_look.enabled(true);
        self.server_sign
            .begin(self.sessions.current(), run, shows, profile, sign);
        shows
    }

    /// A redo for the application's profile takes the place of the
    /// dictation of recording session `session` at its end: that session's
    /// run is `run` from now on, with `profile` (`SignTold::begin`). The
    /// pills take `look` only while that session is the newest; an older
    /// one's run is taken over only where it has one. Its run's id; `None`
    /// where the overlay doesn't show.
    pub fn redo_at_end(
        &self,
        session: u64,
        look: &AppSettings,
        profile: Option<&OverlayProfile>,
        run: SignRun<'_>,
        sign: &dyn SignPort,
    ) -> Option<u64> {
        let shows = self
            .sessions
            .if_current(session, || {
                self.overlay_look.begin(look);
                self.overlay_look.enabled(true)
            })
            .unwrap_or_else(|| self.server_sign.has_run(session));
        self.server_sign.begin(session, run, shows, profile, sign)
    }

    /// A redo outside a dictation's end begins its own run on the board of
    /// signs, with `profile` (`SignTold::redo`): with no dictation running
    /// when it looked, in recording session `session`, the pills take
    /// `outside`, its look, unless a dictation began since; beside one that
    /// runs (`outside` `None`) they keep the dictation's. Its run's id;
    /// `None` where the overlay doesn't show.
    pub fn redo_run(
        &self,
        session: u64,
        outside: Option<&AppSettings>,
        profile: Option<&OverlayProfile>,
        run: SignRun<'_>,
        sign: &dyn SignPort,
    ) -> Option<u64> {
        if let Some(look) = outside {
            self.sessions
                .if_current(session, || self.overlay_look.begin(look));
        }
        self.overlay_look
            .enabled(true)
            .then(|| self.server_sign.redo(run, profile, sign))
    }

    /// The redo's run `run` is over (`SignTold::over`).
    pub fn redo_over(&self, run: u64, sign: &dyn SignPort) {
        self.server_sign.over(run, sign);
    }

    /// The profile's provider took the post-processing of the redo `redo`
    /// says over from the server: its ➤ names it, while its run is on the
    /// board (`SignTold::redo_fell_back`).
    pub fn redo_fell_back(&self, redo: RedoSign, sign: &dyn SignPort) {
        if let Some(run) = redo.run {
            self.server_sign.redo_fell_back(run, sign);
        }
    }

    /// The transcript of the redo `redo` says is in, written as `written`
    /// says, and showed whether its check of the names asks somebody
    /// (`asks`), while its run is on the board
    /// (`SignTold::redo_name_check`).
    pub fn redo_name_check(
        &self,
        redo: RedoSign,
        asks: bool,
        written: Option<&StepServer>,
        sign: &dyn SignPort,
    ) {
        if let Some(run) = redo.run {
            self.server_sign.redo_name_check(run, asks, written, sign);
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
            None,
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
                None,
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
            transcribed: false,
        };
        assert!(state.dictation_profile(&look, None, Some(no_audio), &board));
        assert_eq!(state.server_sign().run_model(), None);
    }
}
