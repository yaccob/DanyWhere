use crate::end_keys::EndChoice;
use crate::start_keys::Roles;
use log::{debug, error, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant};

const DEBOUNCE: Duration = Duration::from_millis(30);
const RELEASE_GRACE: Duration = Duration::from_millis(50);

/// Recording phase events for windows that follow along (onboarding's Try it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "lowercase")]
pub enum RecordingPhase {
    /// Recording began.
    Started,
    /// The key came up before the hold threshold (or the binding toggles):
    /// recording stays on until the next press.
    Locked,
    /// Recording ended; transcription follows.
    Stopped,
    /// The session was cancelled.
    Cancelled,
    /// DanyWhere: a press was heard, but its recording didn't begin (no
    /// microphone, one that won't open, a model that doesn't load); the
    /// app says why with its notice. The first setup's key test takes it
    /// as heard keys, not as keys that didn't arrive.
    #[serde(rename = "start_failed")]
    StartFailed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PttAction {
    Passthrough,
    DeferRelease,
    CancelRelease,
}

/// DanyWhere: how a press drives a recording, from the lists its
/// combination is in (`start_keys::Roles`; user, 2026-11-26). Handy's three
/// activation modes, now one per press instead of one per profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PressMode {
    /// Only start shortcuts (and remote control): the press starts and the
    /// recording locks until an end shortcut (Handy's "Toggle").
    Tap,
    /// Only hold shortcuts: the press starts; a release from the threshold
    /// on ends with the hold shortcut's values, a shorter one discards the
    /// recording, as a cancel would (question 3 a).
    Hold,
    /// Start and hold shortcuts: a short press locks, a long one ends with
    /// the hold shortcut on its release (Handy's "Auto").
    Auto,
}

/// DanyWhere: a press's mode, and the hold shortcut whose values its
/// release ends with.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Press {
    mode: PressMode,
    hold_id: Option<String>,
    /// A key's press, not remote control's or a service's
    /// ([`EffectRunner::tapped`]).
    by_key: bool,
}

impl Press {
    /// A press that locks at once: a start shortcut's alone, remote
    /// control's, a service's.
    fn tap() -> Self {
        Self {
            mode: PressMode::Tap,
            hold_id: None,
            by_key: false,
        }
    }

    /// How a release of the key that made this press ends the recording
    /// of `binding_id`: with the hold shortcut's values.
    fn held_end(&self, binding_id: &str) -> EndChoice {
        match &self.hold_id {
            Some(id) => EndChoice::Held(id.clone()),
            None => crate::start_keys::end_as_press(binding_id)
                .unwrap_or_else(|| EndChoice::Start(binding_id.to_string())),
        }
    }
}

/// A key-up deferred by `RELEASE_GRACE` so a synthesized X11 auto-repeat
/// press can cancel it (#1539). When the grace elapses the hold is resolved
/// by [`CoordinatorState::finish_hold`] (recording) or
/// [`CoordinatorState::finish_pending_hold`] (press remembered while busy).
struct PendingRelease {
    binding_id: String,
    hotkey_string: String,
    deadline: Instant,
    /// When the key actually went up. The hold duration is measured to this
    /// instant, not to the grace expiry.
    released_at: Instant,
    /// Holds at least this long end the recording with the hold shortcut;
    /// a shorter one locks it ([`PressMode::Auto`]) or discards it
    /// ([`PressMode::Hold`]).
    hold_threshold: Duration,
    /// DanyWhere: an instruction key was down when the key went up, so the
    /// end is the instruction key's ([`CoordinatorState::finish_hold`]).
    /// Taken at the key-up, not at the grace expiry: the instruction key's
    /// own release within the window doesn't hand the end back.
    instruction_key_down: bool,
}

/// A press that arrived while the pipeline was still busy processing the
/// previous transcription. Toggle-style triggers (SIGUSR2, CLI flags, some
/// pedal setups) flip state on every edge, so dropping a busy press desyncs
/// the parity: the next edge starts a recording nobody will ever stop.
struct PendingPress {
    binding_id: String,
    hotkey_string: String,
    /// The real key-down time, so a hold that straddles the drain is still
    /// measured from when the user pressed, not from when recording began.
    pressed_at: Instant,
    /// The recording will start locked on when the pipeline drains: set from
    /// the start for a tap, and for "Auto" once the key came back up within
    /// the threshold. An unlocked pending press is a key we believe is still
    /// held.
    locked: bool,
    /// DanyWhere: how it drives the recording it starts.
    press: Press,
    /// DanyWhere: a hold shortcut's tap-through press
    /// ([`TapThroughPhase`]): the keyboard library decides whether it is a
    /// hold, and a tap took it back.
    tap_through: bool,
    /// DanyWhere: the library reported the hold ([`TapThroughPhase::Held`]):
    /// the recording it starts shows at once.
    held: bool,
    /// DanyWhere: from how long a hold it is one, for the audio its
    /// recording holds back ([`CoordinatorState::held_back`]).
    hold_threshold: Duration,
}

impl PendingPress {
    fn remembered(&self) -> Remembered {
        if self.locked {
            Remembered::Locked
        } else {
            Remembered::Held
        }
    }
}

/// What kind of press is already waiting for the pipeline to drain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Remembered {
    /// The key is still down as far as we know.
    Held,
    /// A toggle press or a classified tap: it will start a locked session.
    Locked,
}

/// Bookkeeping for the key press that started the current recording.
struct Hold {
    pressed_at: Instant,
    /// Recording outlives the key: the next press stops it, releases are
    /// ignored. Always set for a tap; set for "Auto" once a release has been
    /// classified as a tap.
    locked: bool,
    /// DanyWhere: how the press that started it drives it.
    press: Press,
    /// DanyWhere: started secretly by a tap-through press
    /// ([`TapThroughPhase::Pressed`]): only the microphone runs, nothing
    /// shows, until the hold is reported.
    secret: bool,
}

/// What to do with an input that arrives while the pipeline is busy
/// (`Stage::Processing`). `remembered` is the press for the same binding
/// already waiting for the pipeline to drain, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BusyAction {
    /// Ignore the input entirely.
    Ignore,
    /// Remember the press; start recording when the pipeline finishes.
    Remember,
    /// This press cancels a previously remembered press: two presses during
    /// one busy window net to no-op, exactly as a press stops a locked
    /// session once recording.
    Forget,
}

fn classify_busy_input(
    is_pressed: bool,
    mode: PressMode,
    remembered: Option<Remembered>,
) -> BusyAction {
    use PressMode::*;
    match (mode, is_pressed, remembered) {
        // Tap: presses alternate remember/forget to preserve parity.
        (Tap, true, Some(_)) => BusyAction::Forget,
        (Tap, true, None) => BusyAction::Remember,
        // A tap ignores releases.
        (Tap, false, _) => BusyAction::Ignore,
        // Hold modes: a press while busy means the user is holding the key —
        // start as soon as the pipeline drains. A press on a queued tap stops
        // it (parity); a press while the key is already down is a repeat.
        (Hold | Auto, true, None) => BusyAction::Remember,
        (Hold | Auto, true, Some(Remembered::Locked)) => BusyAction::Forget,
        (Hold | Auto, true, Some(Remembered::Held)) => BusyAction::Ignore,
        // Releases of a held pending press are deferred by the grace window
        // before reaching here and resolved by `finish_pending_hold`; any
        // other release (no press remembered, or already locked) is noise.
        (Hold | Auto, false, _) => BusyAction::Ignore,
    }
}

/// Pipeline lifecycle.
#[derive(Debug, PartialEq, Eq)]
enum Stage {
    Idle,
    Recording(String), // binding_id
    /// DanyWhere: "Recording: instruction" (user, 2026-11-26; sidecar note
    /// `2026-11-26_1720_nachbearbeitung-gesprochene-anweisung`): the
    /// recording of the binding went on to a spoken instruction with an
    /// instruction key ([`CoordinatorState::instruction`]). The microphone
    /// records the instruction now (`dictation_flow::instruction`); it ends
    /// as a recording ends, and its press's release can end it too.
    Instruction(String),
    Processing,
}

/// DanyWhere: the instruction key's press that switched the recording to
/// its instruction.
#[derive(Debug, Clone, PartialEq, Eq)]
struct InstructionPress {
    /// The instruction key's id (`instruction_keys`).
    id: String,
    pressed_at: Instant,
    /// Tapped (released before `threshold`): an end shortcut sends the
    /// dictation; its next release means nothing.
    locked: bool,
    /// The start or hold shortcut binding it came as, when it has exactly
    /// that one's combination (`start_keys::Roles::instruction`); `None`
    /// for its own binding (`instruction_key:<id>`).
    via: Option<String>,
    /// Held at least this long, its release sends the dictation with the
    /// instruction key's values.
    threshold: Duration,
    /// When `via`'s key went up, while that release waits out
    /// `RELEASE_GRACE` (X11 repeats a held key as release/press pairs,
    /// #1539; Linux reaches the instruction only this way, user,
    /// 2026-11-28): a press of `via` within it was a repeat and takes it
    /// back, else [`CoordinatorState::on_grace_expired`] resolves it.
    released_at: Option<Instant>,
}

/// A keyboard/signal edge for a start or hold shortcut.
struct InputEvent {
    binding_id: String,
    hotkey_string: String,
    is_pressed: bool,
    /// A press of a combination in both lists held at least this long holds;
    /// a hold shortcut alone released sooner discards its recording.
    hold_threshold: Duration,
    /// External triggers (SIGUSR2, CLI flags) rather than physical keys,
    /// with how their toggle during a recording ends it (DanyWhere). They
    /// fire on every edge by design and must never be debounced — dropping
    /// one desyncs toggle parity and wedges recording on.
    external: Option<EndChoice>,
    /// When the key moved, as the sender knows it, not when the coordinator
    /// thread dequeues it. The coordinator executes `Effect::Start` inline, and the
    /// first activation after startup spends hundreds of milliseconds
    /// initializing the microphone; a release queued behind that block must
    /// still be measured from the real key-up, or a short tap classifies as
    /// a hold and the just-started recording stops with zero samples
    /// (#2089). The loop passes this as the `now` of `on_input`.
    received_at: Instant,
    /// DanyWhere: what the pressed combination is in the profile that
    /// applies now (`start_keys::roles_now`), filled in by the coordinator
    /// thread for a key's press: its start, hold and end shortcut.
    roles: Roles,
}

impl InputEvent {
    /// How this press drives a recording: a tap for remote control, else by
    /// the lists its combination is in; `None` when it is in none now (the
    /// profile changed since it was registered).
    fn press(&self) -> Option<Press> {
        if self.external.is_some() {
            return Some(Press::tap());
        }
        let mode = match (self.roles.start.is_some(), self.roles.hold.is_some()) {
            (true, true) => PressMode::Auto,
            (true, false) => PressMode::Tap,
            (false, true) => PressMode::Hold,
            (false, false) => return None,
        };
        Some(Press {
            mode,
            hold_id: self.roles.hold.clone(),
            by_key: true,
        })
    }
}

/// A side effect decided by [`CoordinatorState`]; the coordinator thread is
/// the only executor. Keeping decisions pure lets tests drive the exact
/// production transitions without a Tauri `AppHandle` or real timers.
#[derive(Debug, PartialEq, Eq)]
enum Effect {
    Start {
        binding_id: String,
        hotkey_string: String,
    },
    Stop {
        /// The binding whose recording is stopped.
        binding_id: String,
        hotkey_string: String,
        /// DanyWhere: how the recording ends (`end_keys`): the hold
        /// shortcut's values when it was released, else the end shortcut
        /// pressed (also as a start or hold shortcut with its combination),
        /// or as a press of a start shortcut for the services and remote
        /// control.
        end: EndChoice,
    },
    /// DanyWhere: the recording of `binding_id` is dropped, as a cancel
    /// would drop it (a hold shortcut alone released before the threshold).
    Discard { binding_id: String },
    /// DanyWhere: the recording of `binding_id` goes on to a spoken
    /// instruction with instruction key `instruction_id`: it is cut, and
    /// the microphone records the instruction (`dictation_flow::instruction`).
    BeginInstruction {
        binding_id: String,
        instruction_id: String,
        /// DanyWhere: the moment of the key's press, by the edge's own
        /// stamp, for the section before it (`after_start_sound`).
        pressed_at: Instant,
    },
    /// DanyWhere: a tap-through press began: only the microphone opens,
    /// nothing shows or sounds (user, 2026-12-06, T1 (2)).
    StartSecret {
        binding_id: String,
        hotkey_string: String,
    },
    /// DanyWhere: the secret recording's hold time passed: everything a
    /// start does besides the microphone happens now.
    Reveal { binding_id: String },
    /// DanyWhere: the secret recording's key was tapped: dropped without a
    /// trace, no sound, no History entry.
    DiscardSecret { binding_id: String },
    /// DanyWhere: a cancel was handed in (Escape, the overlay, the tray,
    /// the command, the remote control): what it found.
    Cancel(Cancelling),
}

/// DanyWhere: what a cancel found when the coordinator took it, for the
/// executor that cleans up after it ([`EffectRunner::cancel`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cancelling {
    /// A recording ran, shown or secret; it is dropped, no stop follows.
    pub recording: bool,
    /// The dictation flow was working on a stopped recording; it is cut
    /// short and ends by itself.
    pub processing: bool,
    /// That flow had been cancelled before.
    pub again: bool,
    /// The flow had ended and its paste thread put the text in
    /// (`DictationPhase::Inserting`); it is cut short where it still can be.
    pub inserting: bool,
}

impl Cancelling {
    /// Whether the cancel ends a dictation the person sees running: it
    /// sounds, and the output muted while recording comes back. A second
    /// cancel of a dictation already cancelled doesn't.
    pub fn ends_a_running_dictation(&self) -> bool {
        self.recording || (self.processing && !self.again) || self.inserting
    }

    /// Whether the windows that follow along hear `Cancelled`.
    fn told(&self) -> bool {
        self.recording || self.processing
    }
}

/// Commands processed sequentially by the coordinator thread.
enum Command {
    Input(InputEvent),
    /// DanyWhere: a report of the keyboard library on a hold shortcut's
    /// tap-through press ([`TapThroughPhase`]).
    TapThrough {
        input: InputEvent,
        phase: TapThroughPhase,
    },
    /// DanyWhere: every way to cancel hands in this one command; the
    /// coordinator's [`Effect::Cancel`] cleans up after it.
    Cancel,
    ProcessingFinished,
    /// DanyWhere: the dictation flow went on to this step.
    FlowStep(FlowStep),
    /// DanyWhere: the flow handed a text to its paste thread
    /// ([`TranscriptionCoordinator::inserting`]).
    Inserting,
    /// DanyWhere: that paste thread ended, however.
    Inserted,
    /// DanyWhere: end the running recording, if any (DanyWhere's services,
    /// which then insert its text), with `end`, or as a press of its own
    /// key without one.
    Finish {
        end: Option<EndChoice>,
    },
    /// DanyWhere: start a locked recording if nothing records (an "end
    /// dictation" service called while idle).
    StartLocked {
        binding_id: String,
    },
    /// DanyWhere: an end shortcut (`end_keys`) was pressed.
    EndKey {
        end_id: String,
    },
    /// DanyWhere: an instruction key's edge (`instruction_keys`), stamped
    /// when it was observed, as a key's edge is.
    InstructionKey {
        instruction_id: String,
        is_pressed: bool,
        hold_threshold: Duration,
        received_at: Instant,
    },
}

/// Decide whether a key-up should be deferred (so auto-repeat can cancel it)
/// or a key-down cancels a deferred release. `hold_to_talk` is whether a
/// release currently ends the session: true for an unlocked session that
/// holds, false for a tap and a locked session. `held_binding` is the
/// binding whose key we believe is down — the one recording, or the one
/// remembered while the pipeline is busy.
fn classify_ptt_event(
    pending_release_binding: Option<&str>,
    is_pressed: bool,
    hold_to_talk: bool,
    binding_id: &str,
    held_binding: Option<&str>,
) -> PttAction {
    if !hold_to_talk {
        return PttAction::Passthrough;
    }

    if is_pressed {
        if pending_release_binding == Some(binding_id) {
            PttAction::CancelRelease
        } else {
            PttAction::Passthrough
        }
    } else if held_binding == Some(binding_id) && pending_release_binding.is_none() {
        PttAction::DeferRelease
    } else {
        PttAction::Passthrough
    }
}

/// Pure lifecycle state machine: owns every transition decision (release
/// grace, hold-vs-tap classification, debounce, busy-pipeline
/// remember/forget, cancel, drain). Produces [`Effect`]s instead of touching
/// the app, so unit tests exercise the real production logic.
///
/// All three modes of a press ([`PressMode`]) run through one machine. A
/// recording starts on key-down in every mode; what differs is how it ends:
///
/// * hold — a release from the threshold on ends it with the hold
///   shortcut, a shorter one discards it
/// * tap — releases are ignored, the next press of an end shortcut stops
///   (locked from the start)
/// * auto — a release after a long hold ends it with the hold shortcut; a
///   release after a short tap locks the session
///
/// During a recording a press of a start or hold shortcut ends it only as
/// the end shortcut with exactly its combination (`Roles::end`).
///
/// DanyWhere: an instruction key pressed during a recording (its own
/// binding, or a start or hold shortcut with exactly its combination,
/// `Roles::instruction`) goes on to `Stage::Instruction` once; tapped, an
/// end shortcut sends the dictation, held, its release does
/// (`EndChoice::Instruction`); while the instruction key is down the end is
/// its own, so the release of the key that holds the recording does nothing
/// then; once it was tapped, that release sends the dictation as that key's
/// end; Escape drops everything.
struct CoordinatorState {
    stage: Stage,
    hold: Option<Hold>,
    last_press: Option<Instant>,
    pending_release: Option<PendingRelease>,
    pending_press: Option<PendingPress>,
    /// DanyWhere: until when the recording holds back what would go to a
    /// server (a hold shortcut alone, whose press released before its hold
    /// time is discarded; user's decision A245): its press and its hold
    /// time. Let go of once the press is a dictation
    /// ([`EffectRunner::server_audio_may_go`]); gone with the recording.
    held_back: Option<Instant>,
    /// DanyWhere: the instruction key's press during `Stage::Instruction`.
    instruction: Option<InstructionPress>,
    /// DanyWhere: the dictation in `Stage::Processing` was cancelled.
    cancelled: bool,
    /// DanyWhere: the flow's step in `Stage::Processing`.
    step: FlowStep,
    /// DanyWhere: paste threads that put a text in now, handed one by the
    /// flow and not ended yet; one may outlive its flow, and even run on
    /// while the next recording starts.
    inserting: u32,
    /// DanyWhere: a cancel came while they ran after their flow's end.
    inserting_cancelled: bool,
}

impl CoordinatorState {
    fn new() -> Self {
        Self {
            stage: Stage::Idle,
            hold: None,
            last_press: None,
            pending_release: None,
            pending_press: None,
            held_back: None,
            instruction: None,
            cancelled: false,
            step: FlowStep::Transcribing,
            inserting: 0,
            inserting_cancelled: false,
        }
    }

    /// DanyWhere: the dictation's state as the coordinator publishes it
    /// ([`DictationPhase`]).
    fn phase(&self) -> DictationPhase {
        match &self.stage {
            Stage::Idle if self.inserting > 0 && !self.inserting_cancelled => {
                DictationPhase::Inserting
            }
            Stage::Idle => DictationPhase::Idle,
            Stage::Processing => DictationPhase::Processing {
                step: self.step,
                cancelled: self.cancelled,
            },
            Stage::Recording(_) | Stage::Instruction(_) => DictationPhase::Recording {
                locked: self.hold.as_ref().is_some_and(|h| h.locked),
                shown: !self.is_secret(),
            },
        }
    }

    /// DanyWhere: the binding of the recording, while it records its text
    /// or its instruction.
    fn recording_binding(&self) -> Option<&str> {
        match &self.stage {
            Stage::Recording(id) | Stage::Instruction(id) => Some(id.as_str()),
            Stage::Idle | Stage::Processing => None,
        }
    }

    /// DanyWhere: an edge of instruction key `instruction_id`, registered as
    /// its own binding (`instruction_key:<id>`, only during a recording).
    /// A press during a recording goes on to the instruction; once only,
    /// another press means nothing. Its release from `threshold` on sends
    /// the dictation with the instruction key's values; a shorter one locks
    /// the instruction until an end shortcut sends it. Nothing while idle
    /// or transcribing.
    fn on_instruction_key(
        &mut self,
        instruction_id: &str,
        is_pressed: bool,
        now: Instant,
        threshold: Duration,
    ) -> Option<Effect> {
        if is_pressed {
            self.begin_instruction(instruction_id, None, now, threshold)
        } else {
            self.instruction_released(instruction_id, None, now)
        }
    }

    /// DanyWhere: an instruction key was pressed (as its own binding, or as
    /// start or hold shortcut binding `via`): from a recording of its text
    /// on to its instruction; nothing in any other stage.
    fn begin_instruction(
        &mut self,
        instruction_id: &str,
        via: Option<String>,
        now: Instant,
        threshold: Duration,
    ) -> Option<Effect> {
        let Stage::Recording(binding_id) = &self.stage else {
            debug!("Instruction key '{instruction_id}' ignored: no recording of a text");
            return None;
        };
        let binding_id = binding_id.clone();
        self.stage = Stage::Instruction(binding_id.clone());
        self.instruction = Some(InstructionPress {
            id: instruction_id.to_string(),
            pressed_at: now,
            locked: false,
            via,
            threshold,
            released_at: None,
        });
        Some(Effect::BeginInstruction {
            binding_id,
            instruction_id: instruction_id.to_string(),
            pressed_at: now,
        })
    }

    /// DanyWhere: the key that switched to the instruction (`via`, see
    /// [`InstructionPress::via`]) came up: held long enough, the dictation
    /// is sent with its values ([`EndChoice::Instruction`]); a tap locks
    /// the instruction. A release of another key, or after the lock, means
    /// nothing.
    fn instruction_released(
        &mut self,
        instruction_id: &str,
        via: Option<&str>,
        now: Instant,
    ) -> Option<Effect> {
        let Stage::Instruction(binding_id) = &self.stage else {
            return None;
        };
        let binding_id = binding_id.clone();
        let press = self
            .instruction
            .as_mut()
            .filter(|press| press.id == instruction_id && press.via.as_deref() == via)?;
        if press.locked {
            return None;
        }
        let held = now.saturating_duration_since(press.pressed_at);
        if held < press.threshold {
            debug!("Instruction key '{instruction_id}' tapped ({held:?}): an end shortcut sends");
            press.locked = true;
            return None;
        }
        // A key-up still in its grace window belongs to this recording.
        self.pending_release = None;
        Some(self.begin_processing_with(
            binding_id,
            "instruction-key".to_string(),
            EndChoice::Instruction(instruction_id.to_string()),
        ))
    }

    /// DanyWhere: whether the recording was cut for its instruction
    /// (`app_ports::dictation_flow::begin_instruction`). Not cut, it stays
    /// a recording of its text, as before the press.
    fn on_instruction_result(&mut self, began: bool) {
        if began {
            return;
        }
        if let Stage::Instruction(binding_id) = &self.stage {
            debug!("The recording of '{binding_id}' was not cut; it records its text on");
            self.stage = Stage::Recording(binding_id.clone());
            self.instruction = None;
        }
    }

    /// DanyWhere: an instruction key is down: it switched the recording to
    /// its instruction and has not come up since (not locked by a tap).
    fn instruction_key_down(&self) -> bool {
        matches!(self.stage, Stage::Instruction(_))
            && self.instruction.as_ref().is_some_and(|press| !press.locked)
    }

    /// Deadline of the deferred release, if any — drives `recv_timeout`.
    /// DanyWhere: the earlier one of it and that of a start or hold
    /// shortcut's release that would end the instruction
    /// ([`InstructionPress::released_at`]).
    fn grace_deadline(&self) -> Option<Instant> {
        let pending = self.pending_release.as_ref().map(|p| p.deadline);
        match (pending, self.instruction_release_deadline()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// DanyWhere: when the release of the start or hold shortcut binding the
    /// instruction key came as is resolved, while it waits out its grace.
    fn instruction_release_deadline(&self) -> Option<Instant> {
        self.instruction
            .as_ref()
            .and_then(|press| press.released_at)
            .map(|released_at| released_at + RELEASE_GRACE)
    }

    /// DanyWhere: the waiting release of the start or hold shortcut binding
    /// the instruction key came as, resolved as that release
    /// ([`CoordinatorState::instruction_released`], measured to the key-up).
    fn on_instruction_grace_expired(&mut self) -> Option<Effect> {
        let press = self.instruction.as_mut()?;
        let released_at = press.released_at.take()?;
        let id = press.id.clone();
        let via = press.via.clone();
        self.instruction_released(&id, via.as_deref(), released_at)
    }

    /// Whether the current session (recording, or remembered for the drain)
    /// outlives the key, so releases are ignored and the next press ends it.
    fn is_locked(&self) -> bool {
        self.hold.as_ref().is_some_and(|h| h.locked)
            || self.pending_press.as_ref().is_some_and(|p| p.locked)
    }

    /// A recording is running and outlives its key (a tap, or toggle mode).
    fn is_recording_locked(&self) -> bool {
        self.recording_binding().is_some() && self.hold.as_ref().is_some_and(|h| h.locked)
    }

    /// DanyWhere: the binding of a recording that counts as tapped by a key
    /// ([`EffectRunner::tapped`]): locked, recording, not cut for an
    /// instruction, and started by a key.
    fn tapped_binding(&self) -> Option<&str> {
        match &self.stage {
            Stage::Recording(binding_id)
                if self.instruction.is_none()
                    && self
                        .hold
                        .as_ref()
                        .is_some_and(|h| h.locked && h.press.by_key) =>
            {
                Some(binding_id)
            }
            _ => None,
        }
    }

    /// Whether the press of the current session (recording, or remembered
    /// for the drain) can end on its release: it isn't a tap.
    fn session_holds(&self) -> bool {
        let mode = match &self.stage {
            Stage::Recording(_) | Stage::Instruction(_) => self.hold.as_ref().map(|h| h.press.mode),
            Stage::Processing => self.pending_press.as_ref().map(|p| p.press.mode),
            Stage::Idle => None,
        };
        mode.is_some_and(|mode| mode != PressMode::Tap)
    }

    fn on_input(&mut self, input: InputEvent, now: Instant) -> Option<Effect> {
        // DanyWhere: a press of the start or hold shortcut binding the
        // instruction key came as, while its release waits out the grace:
        // that release was an X11 repeat's, the key is still held.
        if input.is_pressed && input.external.is_none() {
            if let Some(press) = self.instruction.as_mut().filter(|press| {
                press.released_at.is_some() && press.via.as_deref() == Some(&input.binding_id)
            }) {
                press.released_at = None;
                return None;
            }
        }
        let pending_release_binding = self
            .pending_release
            .as_ref()
            .map(|pending| pending.binding_id.as_str());
        let held_binding = match &self.stage {
            Stage::Recording(id) | Stage::Instruction(id) => Some(id.as_str()),
            Stage::Processing => self.pending_press.as_ref().map(|p| p.binding_id.as_str()),
            Stage::Idle => None,
        };
        let hold_to_talk = self.session_holds() && !self.is_locked();

        match classify_ptt_event(
            pending_release_binding,
            input.is_pressed,
            hold_to_talk,
            &input.binding_id,
            held_binding,
        ) {
            PttAction::CancelRelease => {
                self.pending_release = None;
                return None;
            }
            PttAction::DeferRelease => {
                let instruction_key_down = self.instruction_key_down();
                self.pending_release = Some(PendingRelease {
                    hold_threshold: input.hold_threshold,
                    binding_id: input.binding_id,
                    hotkey_string: input.hotkey_string,
                    deadline: now + RELEASE_GRACE,
                    released_at: now,
                    instruction_key_down,
                });
                return None;
            }
            PttAction::Passthrough => {}
        }

        // Debounce rapid-fire press events (key repeat / double-tap).
        // Releases in the hold modes are deferred above to absorb X11 auto-repeat.
        // External triggers are exempt: each one is a deliberate edge from the
        // user's own integration, and dropping it desyncs toggle parity.
        if input.is_pressed && input.external.is_none() {
            if self
                .last_press
                .is_some_and(|t| now.duration_since(t) < DEBOUNCE)
            {
                debug!("Debounced press for '{}'", input.binding_id);
                return None;
            }
            self.last_press = Some(now);
        }

        let press = input.press();

        // A busy pipeline can't accept lifecycle changes now: classify the
        // input against any already-remembered press instead of dropping it
        // silently.
        if let Stage::Processing = self.stage {
            // Only one press can be remembered. Once a binding has claimed it,
            // inputs for a different binding are ignored — the same rule as a
            // different binding pressed while recording — rather than silently
            // replacing the remembered press and breaking its parity.
            if let Some(pending) = &self.pending_press {
                if pending.binding_id != input.binding_id {
                    debug!(
                        "Ignoring input for '{}': '{}' is already pending",
                        input.binding_id, pending.binding_id
                    );
                    return None;
                }
            }
            let mode = match (&press, input.is_pressed) {
                (Some(press), _) => press.mode,
                (None, true) => {
                    debug!(
                        "Ignoring press for '{}': its combination is in no list now",
                        input.binding_id
                    );
                    return None;
                }
                // Releases aren't remembered in any mode.
                (None, false) => PressMode::Tap,
            };
            let remembered = self.pending_press.as_ref().map(|p| p.remembered());
            match (
                classify_busy_input(input.is_pressed, mode, remembered),
                press,
            ) {
                (BusyAction::Remember, Some(press)) => {
                    debug!(
                        "Remembering press for '{}': pipeline busy",
                        input.binding_id
                    );
                    self.pending_press = Some(PendingPress {
                        // A tap never ends on a release: locked from the start.
                        locked: press.mode == PressMode::Tap,
                        binding_id: input.binding_id,
                        hotkey_string: input.hotkey_string,
                        pressed_at: now,
                        press,
                        tap_through: false,
                        held: false,
                        hold_threshold: input.hold_threshold,
                    });
                }
                (BusyAction::Forget, _) => {
                    debug!("Forgetting remembered press for '{}'", input.binding_id);
                    self.pending_press = None;
                }
                _ => {
                    debug!("Ignoring input for '{}': pipeline busy", input.binding_id);
                }
            }
            return None;
        }

        if input.is_pressed {
            match &self.stage {
                Stage::Idle => {
                    let Some(press) = press else {
                        debug!(
                            "Ignoring press for '{}': its combination is in no list now",
                            input.binding_id
                        );
                        return None;
                    };
                    // A tap never ends on a release: locked from the start.
                    let locked = press.mode == PressMode::Tap;
                    return Some(self.begin_recording(
                        input.binding_id,
                        input.hotkey_string,
                        now,
                        locked,
                        press,
                        input.hold_threshold,
                    ));
                }
                Stage::Recording(id)
                    if id == &input.binding_id && !self.is_locked() && input.external.is_none() =>
                {
                    // The key is still held (its release will end this
                    // recording), so a repeated press means nothing.
                    debug!("Ignoring press for '{}': key is held", input.binding_id);
                }
                // DanyWhere: start, hold and end shortcuts are apart (user,
                // 2026-11-22 and 2026-11-26). A start or hold shortcut's
                // press during a recording, its own second press or another
                // one's, held or locked, is a press of the end shortcut with
                // its combination, if any; the recording stays owned by the
                // binding that started it. Remote control always ends, so
                // its toggles stay paired.
                // DanyWhere: an instruction key with exactly this
                // combination (`start_keys::Roles::instruction`) goes on to
                // the instruction; the key's release can send it then.
                Stage::Recording(_)
                    if input.external.is_none() && input.roles.instruction.is_some() =>
                {
                    let instruction_id = input.roles.instruction.unwrap_or_default();
                    return self.begin_instruction(
                        &instruction_id,
                        Some(input.binding_id),
                        now,
                        input.hold_threshold,
                    );
                }
                // DanyWhere: during the instruction the key still held means
                // nothing, nor does an instruction key's second press.
                Stage::Instruction(id)
                    if input.external.is_none()
                        && ((id == &input.binding_id && !self.is_locked())
                            || input.roles.instruction.is_some()) =>
                {
                    debug!(
                        "Ignoring press for '{}' during the instruction",
                        input.binding_id
                    );
                }
                Stage::Recording(id) | Stage::Instruction(id) => {
                    let end = match (input.roles.end, input.external) {
                        (_, Some(end)) => end,
                        (Some(end_id), None) => EndChoice::Key(end_id),
                        // DanyWhere: while another app holds the keys and
                        // an end shortcut doesn't get through, a start
                        // shortcut ends too (`key_lock`).
                        (None, None) if input.roles.way_out => EndChoice::InsertOnly,
                        (None, None) => {
                            debug!(
                                "Ignoring press for '{}': no end shortcut has its combination",
                                input.binding_id
                            );
                            return None;
                        }
                    };
                    let id = id.clone();
                    // A key-up still in its grace window belongs to this recording.
                    self.pending_release = None;
                    return Some(self.begin_processing_with(id, input.hotkey_string, end));
                }
                Stage::Processing => {}
            }
        } else if let Some(press) = self
            .instruction
            .as_mut()
            .filter(|press| press.via.as_deref() == Some(input.binding_id.as_str()))
        {
            // DanyWhere: the release of the start or hold shortcut binding
            // the instruction key came as waits out the grace window, as a
            // hold shortcut's does (X11's repeats); a tapped, locked one's
            // next release means nothing.
            if !press.locked && press.released_at.is_none() {
                press.released_at = Some(now);
            }
            return None;
        } else if hold_to_talk && self.recording_binding() == Some(input.binding_id.as_str()) {
            // A release that was not deferred (one is already pending for this
            // binding): resolve it immediately rather than dropping it.
            let instruction_key_down = self.instruction_key_down();
            return self.finish_hold(
                input.binding_id,
                input.hotkey_string,
                now,
                input.hold_threshold,
                instruction_key_down,
            );
        }
        None
    }

    /// DanyWhere: when the recording's press becomes a hold, if it still
    /// holds back what would go to a server: never while its release
    /// waits out the grace, which may yet discard it.
    fn held_back_deadline(&self) -> Option<Instant> {
        if self.pending_release.is_some() || self.hold.is_none() {
            return None;
        }
        match self.stage {
            Stage::Recording(_) | Stage::Instruction(_) => self.held_back,
            Stage::Idle | Stage::Processing => None,
        }
    }

    /// DanyWhere: the coordinator thread's next deadline: a release's
    /// grace, or the hold time of a press that holds back its audio.
    fn next_deadline(&self) -> Option<(Instant, Step)> {
        let grace = self.grace_deadline().map(|at| (at, Step::GraceExpired));
        let held = self
            .held_back_deadline()
            .map(|at| (at, Step::HoldTimeReached));
        match (grace, held) {
            (Some(grace), Some(held)) if held.0 < grace.0 => Some(held),
            (Some(grace), _) => Some(grace),
            (None, held) => held,
        }
    }

    /// DanyWhere: whether the recording's audio may go to a server now,
    /// at `now`, having been held back so far: its press is a hold, or it
    /// locked. Asked once; afterwards nothing is held back.
    fn lets_go(&mut self, now: Instant) -> bool {
        let due = self.held_back_deadline().is_some_and(|at| at <= now)
            || (self.held_back.is_some() && self.is_recording_locked());
        if due {
            self.held_back = None;
        }
        due
    }

    /// The `RELEASE_GRACE` window elapsed with no cancelling press arriving:
    /// resolve the deferred release against whatever that binding's key was
    /// holding — the live recording, or a press remembered while busy.
    fn on_grace_expired(&mut self) -> Option<Effect> {
        // DanyWhere: of two waiting releases, the earlier one first; the
        // loop comes back for the other at its deadline.
        if let Some(instruction_deadline) = self.instruction_release_deadline() {
            let pending_first = self
                .pending_release
                .as_ref()
                .is_some_and(|pending| pending.deadline < instruction_deadline);
            if !pending_first {
                return self.on_instruction_grace_expired();
            }
        }
        let pending = self.pending_release.take()?;
        match &self.stage {
            Stage::Recording(id) | Stage::Instruction(id) if *id == pending.binding_id => self
                .finish_hold(
                    pending.binding_id,
                    pending.hotkey_string,
                    pending.released_at,
                    pending.hold_threshold,
                    pending.instruction_key_down,
                ),
            Stage::Processing => {
                self.finish_pending_hold(&pending);
                None
            }
            _ => None,
        }
    }

    /// A press remembered while the pipeline was busy has been released for
    /// real, still before the drain. A completed hold has nothing left to
    /// start, and neither has a hold shortcut's short press, which would be
    /// discarded; an "Auto" tap queues a locked session so the drain starts
    /// it — the same rule as [`CoordinatorState::finish_hold`].
    fn finish_pending_hold(&mut self, release: &PendingRelease) {
        let Some(pending) = self
            .pending_press
            .as_mut()
            .filter(|p| p.binding_id == release.binding_id)
        else {
            return;
        };
        let held = release
            .released_at
            .saturating_duration_since(pending.pressed_at);
        if pending.press.mode == PressMode::Auto && held < release.hold_threshold {
            debug!(
                "Tap ({held:?}) for '{}' while busy: will start locked on when the pipeline drains",
                release.binding_id
            );
            pending.locked = true;
        } else {
            debug!(
                "Forgetting remembered press for '{}': released after {held:?} while busy",
                release.binding_id
            );
            self.pending_press = None;
        }
    }

    /// The key that started the current recording has been released for real.
    /// A hold at least `threshold` long ends recording with the hold
    /// shortcut's values; anything shorter was a tap, which locks the
    /// session on until the next press ("Auto"), or discards it (a hold
    /// shortcut alone).
    ///
    /// DanyWhere: released while an instruction key was down
    /// (`instruction_key_down`, review finding 3), the end is the
    /// instruction key's: nothing happens, and the recording outlives its
    /// key (locked), so the key's next press is the end shortcut with its
    /// combination, not a repeat of a key still held.
    fn finish_hold(
        &mut self,
        binding_id: String,
        hotkey_string: String,
        released_at: Instant,
        threshold: Duration,
        instruction_key_down: bool,
    ) -> Option<Effect> {
        if instruction_key_down {
            debug!("'{binding_id}' released while an instruction key is down: the end is its own");
            if let Some(hold) = &mut self.hold {
                hold.locked = true;
            }
            return None;
        }
        let Some(hold) = &mut self.hold else {
            // No hold bookkeeping means we cannot tell a tap from a hold;
            // stopping is the safe reading (it is what push-to-talk always did).
            let end = Press::tap().held_end(&binding_id);
            return Some(self.begin_processing_with(binding_id, hotkey_string, end));
        };
        let held = released_at.saturating_duration_since(hold.pressed_at);
        if held >= threshold {
            let end = hold.press.held_end(&binding_id);
            return Some(self.begin_processing_with(binding_id, hotkey_string, end));
        }
        match hold.press.mode {
            PressMode::Auto => {
                debug!(
                    "Tap ({held:?}) for '{binding_id}': recording locked on until the next press"
                );
                hold.locked = true;
                None
            }
            PressMode::Hold => {
                debug!("Short press ({held:?}) of hold shortcut '{binding_id}': discarded");
                Some(self.discard(binding_id))
            }
            PressMode::Tap => None,
        }
    }

    /// A cancel was handed in. DanyWhere: it runs here, on the coordinator's
    /// thread, as an effect ([`Effect::Cancel`]), so it sees what the
    /// coordinator knows: a recording runs, or a stopped one is worked on,
    /// or nothing. A recording is dropped and the machine is idle; while
    /// processing it stays busy until the flow ends.
    fn on_cancel(&mut self) -> Effect {
        self.pending_release = None;
        // An explicit cancel abandons any remembered start too — the user
        // asked for silence, not a deferred recording.
        self.pending_press = None;
        let recording = self.recording_binding().is_some();
        let processing = matches!(self.stage, Stage::Processing);
        let again = processing && self.cancelled;
        // DanyWhere: a text that goes in after its flow ended is cut short
        // too, as the person still sees that dictation at work.
        let inserting = self.phase() == DictationPhase::Inserting;
        if inserting {
            self.inserting_cancelled = true;
        }
        if recording {
            self.stage = Stage::Idle;
            self.hold = None;
            self.held_back = None;
            // DanyWhere: the instruction goes with it.
            self.instruction = None;
        }
        // Don't reset during processing — wait for the pipeline to finish.
        if processing {
            self.cancelled = true;
        }
        Effect::Cancel(Cancelling {
            recording,
            processing,
            again,
            inserting,
        })
    }

    /// DanyWhere: the "Insert Last Dictation" service ends the recording, so
    /// that it can insert the text once it's ready. Stops a running recording
    /// however it was started; never starts one and leaves a press remembered
    /// during processing alone.
    #[cfg(test)]
    fn on_finish(&mut self) -> Option<Effect> {
        self.on_finish_as(None)
    }

    /// [`CoordinatorState::on_finish`] for an "end dictation" service: the
    /// recording ends with `end` (`start_keys::service_end`), or without
    /// one as a press of its own key would (`start_keys::end_as_press`).
    fn on_finish_as(&mut self, end: Option<EndChoice>) -> Option<Effect> {
        let binding_id = self.recording_binding()?.to_string();
        // A key-up still in its grace window belongs to this recording.
        self.pending_release = None;
        let end = end
            .or_else(|| crate::start_keys::end_as_press(&binding_id))
            .unwrap_or_else(|| EndChoice::Start(binding_id.clone()));
        Some(self.begin_processing_with(binding_id, "insert-service".to_string(), end))
    }

    /// DanyWhere: an "end dictation" service was called while nothing was
    /// recording (e.g. macOS started DanyWhere to answer it): start a locked
    /// recording for `binding_id`, so the shortcut's next press ends it. Only
    /// from idle; never stops or replaces anything.
    fn on_start_locked(&mut self, binding_id: String, now: Instant) -> Option<Effect> {
        if self.stage != Stage::Idle {
            return None;
        }
        Some(self.begin_recording(
            binding_id,
            "insert-service".to_string(),
            now,
            true,
            Press::tap(),
            Duration::ZERO,
        ))
    }

    /// DanyWhere: an end shortcut (`end_keys`) was pressed: it ends the
    /// recording however it was started, held or locked, with that end.
    /// Nothing while idle or transcribing.
    fn on_end_key(&mut self, end_id: &str) -> Option<Effect> {
        let binding_id = self.recording_binding()?.to_string();
        // A key-up still in its grace window belongs to this recording.
        self.pending_release = None;
        Some(self.begin_processing_with(
            binding_id,
            "end-key".to_string(),
            EndChoice::Key(end_id.to_string()),
        ))
    }

    /// DanyWhere: the flow went on to `step`; it means something only
    /// while it works on a recording.
    fn on_flow_step(&mut self, step: FlowStep) {
        if self.stage == Stage::Processing {
            self.step = step;
        }
    }

    /// DanyWhere: the flow handed a text to a paste thread.
    fn on_inserting(&mut self) {
        self.inserting += 1;
    }

    /// DanyWhere: a paste thread ended; with the last, a cancel of them is
    /// done with.
    fn on_inserted(&mut self) {
        self.inserting = self.inserting.saturating_sub(1);
        if self.inserting == 0 {
            self.inserting_cancelled = false;
        }
    }

    fn on_processing_finished(&mut self) -> Option<Effect> {
        self.stage = Stage::Idle;
        self.hold = None;
        self.cancelled = false;
        self.step = FlowStep::Transcribing;
        let pending = self.pending_press.take()?;
        debug!(
            "Pipeline drained; starting remembered press for '{}'",
            pending.binding_id
        );
        // DanyWhere: a tap-through press whose hold isn't reported yet
        // starts secretly; its tap may still take it back.
        if pending.tap_through && !pending.held && !pending.locked {
            return Some(self.begin_secretly(
                pending.binding_id,
                pending.hotkey_string,
                pending.pressed_at,
                pending.press,
            ));
        }
        Some(self.begin_recording(
            pending.binding_id,
            pending.hotkey_string,
            pending.pressed_at,
            pending.locked,
            pending.press,
            pending.hold_threshold,
        ))
    }

    /// Reconcile the optimistic `Stage::Recording` after the executor reports
    /// whether recording actually began (microphone access can be denied).
    fn on_start_result(&mut self, binding_id: &str, started: bool) {
        if !started && matches!(&self.stage, Stage::Recording(id) if id == binding_id) {
            self.stage = Stage::Idle;
            self.hold = None;
            self.held_back = None;
        }
    }

    /// Optimistic transition to `Recording`; rolled back via
    /// [`CoordinatorState::on_start_result`] if the effect fails to start
    /// recording for real.
    fn begin_recording(
        &mut self,
        binding_id: String,
        hotkey_string: String,
        pressed_at: Instant,
        locked: bool,
        press: Press,
        hold_threshold: Duration,
    ) -> Effect {
        self.stage = Stage::Recording(binding_id.clone());
        // DanyWhere: a hold shortcut alone's press may still be discarded
        // until its hold time; till then nothing of it goes to a server,
        // nor for a release's grace after it, since a release that happened
        // before the hold time may still be on its way here (the keyboard's
        // thread, on macOS the main thread and the main key's look).
        self.held_back = (press.mode == PressMode::Hold && press.by_key && !locked)
            .then(|| pressed_at + hold_threshold + RELEASE_GRACE);
        self.hold = Some(Hold {
            pressed_at,
            locked,
            press,
            secret: false,
        });
        Effect::Start {
            binding_id,
            hotkey_string,
        }
    }

    fn begin_processing_with(
        &mut self,
        binding_id: String,
        hotkey_string: String,
        end: EndChoice,
    ) -> Effect {
        self.stage = Stage::Processing;
        self.hold = None;
        // The dictation's end hands its recording on whole, from the press
        // on (`TranscriptionManager::finalize_live`).
        self.held_back = None;
        self.instruction = None;
        self.cancelled = false;
        self.step = FlowStep::Transcribing;
        // A cancel of a text still going in from before was about that one.
        self.inserting_cancelled = false;
        Effect::Stop {
            binding_id,
            hotkey_string,
            end,
        }
    }

    /// DanyWhere: the recording of `binding_id` is dropped; nothing follows
    /// it, so the machine is idle at once.
    fn discard(&mut self, binding_id: String) -> Effect {
        self.stage = Stage::Idle;
        self.hold = None;
        self.held_back = None;
        self.pending_release = None;
        self.instruction = None;
        Effect::Discard { binding_id }
    }
}

/// Serialises all transcription lifecycle events through a single thread
/// to eliminate race conditions between keyboard shortcuts, signals, and
/// the async transcribe-paste pipeline. The thread is a thin shell: it
/// transports commands to the pure [`CoordinatorState`] and executes the
/// returned [`Effect`]s.
pub struct TranscriptionCoordinator {
    tx: Sender<Command>,
    /// DanyWhere: the dictation's phase as the thread last published it.
    board: PhaseBoard,
}

impl TranscriptionCoordinator {
    /// DanyWhere: the coordinator thread with `runner` as its executor: the
    /// app's is `coordinator_effects::AppEffects` (with `new`), a test's
    /// records what it was asked to do.
    pub fn with_runner(mut runner: impl EffectRunner) -> Self {
        let (tx, rx) = mpsc::channel();
        let board = PhaseBoard::default();
        let thread_board = board.clone();

        thread::spawn(move || {
            let mut state = CoordinatorState::new();
            // DanyWhere: the phase as last published.
            let mut reported = Reported::on(thread_board);

            loop {
                let step = if let Some((deadline, due)) = state.next_deadline() {
                    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                        Ok(cmd) => Step::Command(cmd),
                        Err(mpsc::RecvTimeoutError::Timeout) => due,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                } else {
                    match rx.recv() {
                        Ok(cmd) => Step::Command(cmd),
                        Err(_) => break,
                    }
                };
                // DanyWhere: a panic drops only the take this step was
                // about (review finding 25); before, it ended the thread,
                // and no shortcut started a recording until a restart.
                let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    handle_step(&mut runner, &mut state, &mut reported, step)
                }));
                if handled.is_err() {
                    recover_after_panic(&mut runner, &mut state, &mut reported);
                }
            }
            debug!("Transcription coordinator exited");
        });

        Self { tx, board }
    }

    /// DanyWhere: the dictation's phase now, as the coordinator published
    /// it last; on any thread.
    pub fn phase(&self) -> DictationPhase {
        self.board.now()
    }

    /// DanyWhere: a reader of the phase that outlives a borrow of the
    /// coordinator.
    pub fn phase_board(&self) -> PhaseBoard {
        self.board.clone()
    }

    /// Send a key's edge for a start or hold shortcut (`start_keys`); the
    /// coordinator thread finds what its combination is now.
    /// `hold_threshold` decides between a tap and a hold, measured from `at`,
    /// when the key went down, to its release's: a backend that hears of an
    /// edge late, such as macOS's system shortcuts behind a busy main
    /// thread, says when it was.
    pub fn send_input(
        &self,
        binding_id: &str,
        hotkey_string: &str,
        is_pressed: bool,
        hold_threshold: Duration,
        at: Instant,
    ) {
        self.send(InputEvent {
            binding_id: binding_id.to_string(),
            hotkey_string: hotkey_string.to_string(),
            is_pressed,
            hold_threshold,
            external: None,
            received_at: at,
            roles: Roles::default(),
        });
    }

    /// DanyWhere: a report of the keyboard library on the tap-through press
    /// of hold shortcut `binding_id` (registered so by `handy_keys`). The
    /// library decides tap or hold; nothing here measures it again.
    pub fn send_tap_through(&self, binding_id: &str, hotkey_string: &str, phase: TapThroughPhase) {
        let input = InputEvent {
            binding_id: binding_id.to_string(),
            hotkey_string: hotkey_string.to_string(),
            is_pressed: phase == TapThroughPhase::Pressed,
            hold_threshold: Duration::ZERO,
            external: None,
            received_at: Instant::now(),
            roles: Roles::default(),
        };
        if self.tx.send(Command::TapThrough { input, phase }).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// Send an external trigger (SIGUSR2, CLI flag) as `binding_id`. Always a
    /// toggle press, always exempt from debounce — see
    /// [`InputEvent::external`]; during a recording it ends it with `end`
    /// (`start_keys::remote_toggle`).
    pub fn send_external_input(&self, binding_id: &str, source: &str, end: EndChoice) {
        self.send(InputEvent {
            binding_id: binding_id.to_string(),
            hotkey_string: source.to_string(),
            is_pressed: true,
            hold_threshold: Duration::ZERO,
            external: Some(end),
            received_at: Instant::now(),
            roles: Roles::default(),
        });
    }

    fn send(&self, input: InputEvent) {
        if self.tx.send(Command::Input(input)).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: cancel the dictation, whatever it does now. Every way to
    /// cancel hands this in; the coordinator's thread cleans up
    /// ([`EffectRunner::cancel`]).
    pub fn cancel(&self) {
        if self.tx.send(Command::Cancel).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    pub fn notify_processing_finished(&self) {
        if self.tx.send(Command::ProcessingFinished).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: the dictation flow went on to `step` with the stopped
    /// recording.
    pub fn flow_step(&self, step: FlowStep) {
        if self.tx.send(Command::FlowStep(step)).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: the dictation flow hands its text to a paste thread now;
    /// [`TranscriptionCoordinator::inserted`] follows when that thread
    /// ends, however. Until then the dictation is in progress
    /// (`DictationPhase::Inserting` once the flow ended).
    pub fn inserting(&self) {
        if self.tx.send(Command::Inserting).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: a paste thread [`TranscriptionCoordinator::inserting`]
    /// announced ended.
    pub fn inserted(&self) {
        if self.tx.send(Command::Inserted).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: ends the running recording, however it was started, as the
    /// next press of its shortcut would. Does nothing without a recording.
    pub fn finish_recording(&self) {
        self.finish_recording_as(None);
    }

    /// DanyWhere: starts a locked recording for `binding_id` if nothing is
    /// recording or being transcribed (see `CoordinatorState::on_start_locked`).
    pub fn start_locked_recording(&self, binding_id: &str) {
        if self
            .tx
            .send(Command::StartLocked {
                binding_id: binding_id.to_string(),
            })
            .is_err()
        {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: an end shortcut (`end_keys`) was pressed: ends the running
    /// recording with it; nothing without one.
    pub fn finish_with_end_key(&self, end_id: &str) {
        if self
            .tx
            .send(Command::EndKey {
                end_id: end_id.to_string(),
            })
            .is_err()
        {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: an edge of instruction key `instruction_id`
    /// (`instruction_keys`, registered only during a recording);
    /// `hold_threshold` decides between a tap and a hold, as in
    /// [`TranscriptionCoordinator::send_input`].
    pub fn send_instruction_key(
        &self,
        instruction_id: &str,
        is_pressed: bool,
        hold_threshold: Duration,
        at: Instant,
    ) {
        let command = Command::InstructionKey {
            instruction_id: instruction_id.to_string(),
            is_pressed,
            hold_threshold,
            received_at: at,
        };
        if self.tx.send(command).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: [`TranscriptionCoordinator::finish_recording`] for an "end
    /// dictation" service: ends the recording with `end`
    /// (`start_keys::service_end`), or as a press of its own key without one
    /// (see `CoordinatorState::on_finish_as`).
    pub fn finish_recording_as(&self, end: Option<EndChoice>) {
        if self.tx.send(Command::Finish { end }).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }
}

/// DanyWhere: everything the coordinator thread does to the app, so tests
/// can run the real thread with a fake (`coordinator_effects::AppEffects` in
/// the app).
pub trait EffectRunner: Send + 'static {
    /// Start recording for `binding_id`; whether it began.
    fn start(&mut self, binding_id: &str, hotkey: &str) -> bool;
    /// Stop the recording of `binding_id`, ending it with `end`.
    fn stop(&mut self, binding_id: &str, hotkey: &str, end: &EndChoice);
    /// Drop the recording of `binding_id`, as a cancel would, without a
    /// transcription (a hold shortcut alone released before the threshold).
    fn discard(&mut self, binding_id: &str);
    /// DanyWhere: that discard was of a hold shortcut alone released before
    /// its threshold, which nothing but a short press ends that way (not a
    /// cancel, not a tap-through key's tap): the app may say why nothing
    /// came of it (`key_hints::tell_too_short`).
    fn held_too_short(&mut self, _binding_id: &str) {}
    /// DanyWhere: whether the recording the next start begins holds back
    /// what would go to a server for its live preview until it is a
    /// dictation (`held_back`: a hold shortcut alone, whose short press is
    /// discarded); told before every start and reveal.
    fn hold_back_server_audio(&mut self, _held_back: bool) {}
    /// DanyWhere: the held-back recording is a dictation now (held past
    /// the hold time and a release's grace, or locked): what it holds back
    /// may go to a server, from the press on.
    fn server_audio_may_go(&mut self) {}
    /// Tell the windows that follow along (onboarding's Try it).
    fn phase(&mut self, phase: RecordingPhase);
    /// DanyWhere: the recording of `binding_id` came to count as tapped by
    /// a key (a start shortcut's press, or a press of a start and hold
    /// combination released before the threshold): it will end with the end
    /// on its combination, which what shows may follow now
    /// (`dictation_start::plan_tapped`). Never for remote control or a
    /// service, which end with an end of their own.
    fn tapped(&mut self, _binding_id: &str) {}
    /// DanyWhere: the dictation's phase changed from `from` to `to`, told
    /// once per change and in order, after the step's effects ran
    /// ([`PhaseChange::between`] says what that means to whom).
    fn phase_changed(&mut self, from: DictationPhase, to: DictationPhase);
    /// DanyWhere: clean up after a cancel that found `cancelling`: stop the
    /// recorder, cut a transcription short, hide what shows. Nothing else
    /// cleans up beside it.
    fn cancel(&mut self, cancelling: &Cancelling);
    /// What the combination registered as `binding_id` is in the profile
    /// that applies now (`start_keys::roles_now`).
    fn roles(&mut self, binding_id: &str) -> Roles;
    /// A running recording was cancelled (Escape) or discarded: no stop
    /// follows, so its dictation ends here, and with it its own hold on
    /// DanyWhere's input source, if its start took one
    /// (`delivery::RecordingHold::take`). A stopped recording's dictation
    /// ends its hold itself (`dictation_flow`).
    fn recording_cancelled(&mut self) {}
    /// The recording of `binding_id` goes on to a spoken instruction with
    /// instruction key `instruction_id`, pressed at `pressed_at`; whether
    /// it was cut (STUB).
    fn begin_instruction(
        &mut self,
        _binding_id: &str,
        _instruction_id: &str,
        _pressed_at: Instant,
    ) -> bool {
        false
    }
    /// DanyWhere: handling a command panicked; the take it was about is
    /// dropped and the coordinator takes the next command as if idle. The
    /// app tells the user (`NoticeCode::DictationInterrupted`).
    fn panicked(&mut self) {}
    /// DanyWhere: open only the microphone for `binding_id`'s tap-through
    /// press, showing and sounding nothing; whether it began. Without its
    /// own way, a runner starts as usual.
    fn start_secret(&mut self, binding_id: &str, hotkey: &str) -> bool {
        self.start(binding_id, hotkey)
    }
    /// DanyWhere: the secret recording of `binding_id` is held: everything
    /// else a start does; whether it records on (no model can refuse it).
    fn reveal(&mut self, _binding_id: &str) -> bool {
        true
    }
    /// DanyWhere: drop the secret recording of `binding_id` without a trace.
    fn discard_secret(&mut self, binding_id: &str) {
        self.discard(binding_id);
    }
}

/// DanyWhere: what the coordinator thread waited for. One exists at a
/// time, moved straight into [`handle_step`], so its size doesn't matter.
#[allow(clippy::large_enum_variant)]
enum Step {
    Command(Command),
    /// A hold's grace window passed without a command.
    GraceExpired,
    /// DanyWhere: the hold time of a press that holds back its audio
    /// passed without a command.
    HoldTimeReached,
}

/// DanyWhere: one step of the coordinator thread.
fn handle_step(
    runner: &mut impl EffectRunner,
    state: &mut CoordinatorState,
    reported: &mut Reported,
    step: Step,
) {
    let cmd = match step {
        Step::Command(cmd) => cmd,
        Step::HoldTimeReached => {
            let_held_back_go(runner, state);
            return;
        }
        Step::GraceExpired => {
            let was_locked = state.is_recording_locked();
            if let Some(effect) = state.on_grace_expired() {
                run_effect(runner, state, reported, effect);
            }
            if !was_locked && state.is_recording_locked() {
                runner.phase(RecordingPhase::Locked);
                tell_tapped(runner, state);
            }
            let_held_back_go(runner, state);
            publish_phase(runner, state, reported);
            return;
        }
    };
    // DanyWhere: a press held longer than any press lasts lost its end.
    crate::tapped_key_log::write_out_if_older(Instant::now());
    let was_locked = state.is_recording_locked();
    let mut tapped = false;
    match cmd {
        Command::Input(mut input) => {
            // Hold durations are measured edge-to-edge via the
            // sender's stamp, so time spent blocked in a prior
            // effect (first-activation mic init) cannot turn a
            // tap into a hold (#2089).
            let now = input.received_at;
            // DanyWhere: what the pressed combination is in
            // the profile that applies now.
            if input.is_pressed && input.external.is_none() {
                input.roles = runner.roles(&input.binding_id);
            }
            if let Some(effect) = state.on_input(input, now) {
                run_effect(runner, state, reported, effect);
            }
        }
        Command::TapThrough { mut input, phase } => {
            // DanyWhere: a press that may be a key typed as such logs
            // nothing until it is a hold (`tapped_key_log`).
            match phase {
                TapThroughPhase::Pressed if state.recording_binding().is_none() => {
                    crate::tapped_key_log::begin();
                }
                TapThroughPhase::Held | TapThroughPhase::Released => {
                    crate::tapped_key_log::write_out();
                }
                TapThroughPhase::Pressed => {}
                TapThroughPhase::Tapped => tapped = true,
            }
            let now = input.received_at;
            if input.is_pressed {
                input.roles = runner.roles(&input.binding_id);
            }
            if let Some(effect) = state.on_tap_through(input, phase, now) {
                run_effect(runner, state, reported, effect);
            }
        }
        Command::Cancel => {
            let effect = state.on_cancel();
            run_effect(runner, state, reported, effect);
        }
        Command::ProcessingFinished => {
            if let Some(effect) = state.on_processing_finished() {
                run_effect(runner, state, reported, effect);
            }
        }
        Command::FlowStep(step) => state.on_flow_step(step),
        Command::Inserting => state.on_inserting(),
        Command::Inserted => state.on_inserted(),
        Command::Finish { end } => {
            if let Some(effect) = state.on_finish_as(end) {
                run_effect(runner, state, reported, effect);
            }
        }
        Command::StartLocked { binding_id } => {
            match state.on_start_locked(binding_id, Instant::now()) {
                Some(effect) => run_effect(runner, state, reported, effect),
                None => debug!("Not starting a recording: one runs already"),
            }
        }
        Command::EndKey { end_id } => match state.on_end_key(&end_id) {
            Some(effect) => run_effect(runner, state, reported, effect),
            None => debug!("End shortcut '{end_id}' without a recording"),
        },
        Command::InstructionKey {
            instruction_id,
            is_pressed,
            hold_threshold,
            received_at,
        } => {
            if let Some(effect) =
                state.on_instruction_key(&instruction_id, is_pressed, received_at, hold_threshold)
            {
                run_effect(runner, state, reported, effect);
            }
        }
    }
    if !was_locked && state.is_recording_locked() {
        runner.phase(RecordingPhase::Locked);
        tell_tapped(runner, state);
    }
    let_held_back_go(runner, state);
    publish_phase(runner, state, reported);
    if tapped {
        crate::tapped_key_log::forget();
    }
}

/// DanyWhere: a recording that held back its audio and is a dictation now
/// (its hold time and a release's grace passed with the key down, or it
/// locked) lets it go.
fn let_held_back_go(runner: &mut impl EffectRunner, state: &mut CoordinatorState) {
    if state.lets_go(Instant::now()) {
        debug!("The press is a dictation: its audio may go to a server");
        runner.server_audio_may_go();
    }
}

/// DanyWhere: a recording that just locked and counts as tapped by a key
/// is told as such ([`EffectRunner::tapped`]).
fn tell_tapped(runner: &mut impl EffectRunner, state: &CoordinatorState) {
    if let Some(binding_id) = state.tapped_binding() {
        runner.tapped(binding_id);
    }
}

/// DanyWhere: after a panic while handling a step, the take it was about is
/// dropped: a recording that runs is discarded, the windows hear it was
/// cancelled, what the recording held is let go, the app tells the user,
/// and the machine starts over idle. A panic in this clean-up only goes to
/// the log (the panic hook, `panic_log`).
fn recover_after_panic(
    runner: &mut impl EffectRunner,
    state: &mut CoordinatorState,
    reported: &mut Reported,
) {
    error!("Transcription coordinator: a step panicked; its take is dropped");
    let recording = state.recording_binding().map(str::to_string);
    // DanyWhere: a paste thread that runs still tells its end.
    let inserting = state.inserting;
    *state = CoordinatorState::new();
    state.inserting = inserting;
    let cleaned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        if let Some(binding_id) = &recording {
            runner.discard(binding_id);
        }
        runner.phase(RecordingPhase::Cancelled);
        runner.recording_cancelled();
        runner.panicked();
        publish_phase(runner, state, reported);
    }));
    if cleaned.is_err() {
        error!("Transcription coordinator: dropping the take after a panic panicked too");
        reported.forget();
    }
}

/// DanyWhere: the phase the coordinator thread published last, and the
/// board it publishes on.
#[derive(Debug, Default)]
struct Reported {
    phase: DictationPhase,
    board: PhaseBoard,
}

impl Reported {
    fn on(board: PhaseBoard) -> Self {
        Self {
            phase: DictationPhase::Idle,
            board,
        }
    }

    /// After a clean-up that panicked: idle, as the machine starts over,
    /// without telling anyone.
    fn forget(&mut self) {
        self.phase = DictationPhase::Idle;
        self.board.set(DictationPhase::Idle);
    }
}

/// DanyWhere: publishes the phase after a step: on the board, and to the
/// runner once per change ([`EffectRunner::phase_changed`]).
fn publish_phase(
    runner: &mut impl EffectRunner,
    state: &CoordinatorState,
    reported: &mut Reported,
) {
    announce(runner, reported, state.phase());
}

/// DanyWhere: publishes `phase` if it is a change: on the board, and to
/// the runner.
fn announce(runner: &mut impl EffectRunner, reported: &mut Reported, phase: DictationPhase) {
    if phase != reported.phase {
        let from = std::mem::replace(&mut reported.phase, phase);
        reported.board.set(phase);
        runner.phase_changed(from, phase);
    }
}

fn run_effect(
    runner: &mut impl EffectRunner,
    state: &mut CoordinatorState,
    reported: &mut Reported,
    effect: Effect,
) {
    match effect {
        Effect::Start {
            binding_id,
            hotkey_string,
        } => {
            // DanyWhere: the start shows from its beginning, before the
            // microphone opens (the tray did so before the phase existed).
            announce(runner, reported, DictationPhase::Starting);
            runner.hold_back_server_audio(state.held_back.is_some());
            let started = runner.start(&binding_id, &hotkey_string);
            state.on_start_result(&binding_id, started);
            // DanyWhere: a start that failed was heard all the same.
            runner.phase(if started {
                RecordingPhase::Started
            } else {
                RecordingPhase::StartFailed
            });
        }
        Effect::Stop {
            binding_id,
            hotkey_string,
            end,
        } => {
            runner.stop(&binding_id, &hotkey_string, &end);
            runner.phase(RecordingPhase::Stopped);
        }
        Effect::Discard { binding_id } => {
            runner.discard(&binding_id);
            runner.phase(RecordingPhase::Cancelled);
            runner.recording_cancelled();
            // Only a hold shortcut alone released too soon is discarded.
            runner.held_too_short(&binding_id);
        }
        Effect::BeginInstruction {
            binding_id,
            instruction_id,
            pressed_at,
        } => {
            let began = runner.begin_instruction(&binding_id, &instruction_id, pressed_at);
            state.on_instruction_result(began);
        }
        Effect::StartSecret {
            binding_id,
            hotkey_string,
        } => {
            let started = runner.start_secret(&binding_id, &hotkey_string);
            state.on_start_result(&binding_id, started);
        }
        Effect::Reveal { binding_id } => {
            announce(runner, reported, DictationPhase::Starting);
            // A press reported as a hold holds nothing back.
            runner.hold_back_server_audio(false);
            let revealed = runner.reveal(&binding_id);
            state.on_start_result(&binding_id, revealed);
            if revealed {
                runner.phase(RecordingPhase::Started);
            }
        }
        Effect::DiscardSecret { binding_id } => runner.discard_secret(&binding_id),
        Effect::Cancel(cancelling) => {
            runner.cancel(&cancelling);
            // A cancel while transcribing ends the take too.
            if cancelling.told() {
                runner.phase(RecordingPhase::Cancelled);
            }
            // DanyWhere: a recording dropped before its stop; a stopped
            // one is the dictation's.
            if cancelling.recording {
                runner.recording_cancelled();
            }
        }
    }
}

mod phase;
pub use phase::{DictationPhase, FlowStep, PhaseBoard, PhaseChange};

mod tap_through;
pub use tap_through::TapThroughPhase;

#[cfg(test)]
mod tests;
