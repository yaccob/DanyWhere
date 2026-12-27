use crate::end_keys::EndChoice;
use crate::start_keys::Roles;
use log::{debug, error, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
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
#[derive(Clone)]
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
#[derive(Clone)]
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
    /// DanyWhere: from how long a hold it is one, as the workflow has it
    /// for the key ([`follow::Follow::hold_time_of`]), also for the audio
    /// its recording holds back ([`CoordinatorState::held_back`]).
    hold_threshold: Duration,
    /// DanyWhere: the command from outside it was, no key.
    command: Option<&'static str>,
    /// DanyWhere: when its key went up again, held past its hold time, where
    /// the recording runs on after that ([`Follow::outlives_its_hold`]).
    released_at: Option<Instant>,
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
#[derive(Clone)]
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
    /// DanyWhere: the combination of the press, as stored: the key that
    /// holds the recording, whichever binding its edges come under once
    /// the profile changed ([`CoordinatorState::held_key_binding`]).
    keys: String,
    /// DanyWhere: a tap-through press, whose release the keyboard library
    /// reports ([`TapThroughPhase::Released`]).
    tap_through: bool,
    /// DanyWhere: from how long a hold a remembered press is one, where the
    /// recording it began runs outside the workflow
    /// ([`PendingPress::hold_threshold`]).
    own_threshold: Option<Duration>,
    /// DanyWhere: a secret recording whose key is held past its hold time,
    /// though no box shows it then ([`insert_offer`]).
    held_unseen: bool,
}

/// Pipeline lifecycle.
#[derive(Debug, Clone, PartialEq, Eq)]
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
    external: Option<External>,
    /// When the key moved, as the sender knows it, not when the coordinator
    /// thread dequeues it. The coordinator executes `Effect::Start` inline, and the
    /// first activation after startup spends hundreds of milliseconds
    /// initializing the microphone; a release queued behind that block must
    /// still be measured from the real key-up, or a short tap classifies as
    /// a hold and the just-started recording stops with zero samples
    /// (#2089). The loop passes this as the `now` of `on_input`.
    received_at: Instant,
    /// DanyWhere: what the pressed combination is in the workflow of the
    /// profile that applies now (`workflow::roles`), filled in by the coordinator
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
    /// DanyWhere: a recording begins as the spoken instruction from its
    /// first moment (a workflow's exit at rest that takes A8): microphone,
    /// start sound and the overlay's "Instruction"; nothing is dictated
    /// before it.
    StartInstruction {
        binding_id: String,
        hotkey_string: String,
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
    /// DanyWhere: a tap-through press whose start an update's install held
    /// off turned out a hold: the person is told now, as the press would
    /// have shown now ([`EffectRunner::start_held`]).
    TellStartHeld { binding_id: String },
    /// DanyWhere: a cancel was handed in (Escape, the overlay, the tray,
    /// the command, the remote control): what it found.
    Cancel(Cancelling),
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
    /// DanyWhere: "Insert" of the offer `turn` ([`insert_offer`]).
    InsertRecording {
        turn: u32,
    },
    /// DanyWhere: start a locked recording if nothing records (an "end
    /// dictation" service called while idle).
    StartLocked {
        binding_id: String,
    },
    /// DanyWhere: an end shortcut's edge (`end_keys`), stamped when it was
    /// observed, as a key's edge is.
    EndKey {
        end_id: String,
        key: String,
        is_pressed: bool,
        hold_threshold: Duration,
        received_at: Instant,
    },
    /// DanyWhere: back to rest from another circle without a recording.
    ToRest,
    /// DanyWhere: another workflow applies: the profile whose keys apply
    /// changed, or its workflow, though no key moved.
    WorkflowChanged,
    /// DanyWhere: an instruction key's edge (`instruction_keys`), stamped
    /// when it was observed, as a key's edge is.
    InstructionKey {
        instruction_id: String,
        /// Its combination as stored (`hotkey_string`): the key, not the
        /// id, tells the key that cut from another one (A239, 4).
        key: String,
        is_pressed: bool,
        hold_threshold: Duration,
        received_at: Instant,
    },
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
#[derive(Clone)]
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
    /// DanyWhere: the hold shortcut whose tap-through press an update's
    /// install held off: told only once it turns out a hold.
    secret_held: Option<String>,
    /// DanyWhere: the run of the workflow beside it ([`follow`]).
    follow: follow::Follow,
    /// DanyWhere: "Insert", where no key ends the recording
    /// ([`insert_offer`]).
    offering: insert_offer::Offering,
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
            secret_held: None,
            follow: follow::Follow::default(),
            offering: insert_offer::Offering::default(),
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

    /// Whether `input` is of the press remembered while a dictation is at
    /// work: of the same key, whichever binding it comes under, since the
    /// profile may have changed to one that has the key under another id, or
    /// another key under this one; a command by its name or its binding.
    fn is_remembered(&self, input: &InputEvent) -> bool {
        let Some(pending) = &self.pending_press else {
            return false;
        };
        let same_binding = pending.binding_id == input.binding_id;
        let (key, before) = (&input.hotkey_string, &pending.hotkey_string);
        match (&input.external, pending.command) {
            (None, None) if pending.press.by_key && !key.is_empty() && !before.is_empty() => {
                crate::key_sides::same_press(key, before)
            }
            (Some(from), Some(name)) => {
                same_binding || self.follow.name_of(&input.binding_id, from) == Some(name)
            }
            _ => same_binding,
        }
    }

    fn on_input(&mut self, mut input: InputEvent, now: Instant) -> Option<Effect> {
        if let Some(binding_id) = self.held_key_binding(&input) {
            input.binding_id = binding_id;
        }
        let is_remembered = self.is_remembered(&input);
        if let Some(pending) = self.pending_press.as_ref().filter(|_| is_remembered) {
            input.binding_id = pending.binding_id.clone();
        }
        // DanyWhere: a press of the start or hold shortcut binding the
        // instruction key came as, while its release waits out the grace:
        // that release was an X11 repeat's, the key is still held.
        if input.is_pressed && input.external.is_none() {
            if let Some(press) = self.instruction.as_mut().filter(|press| {
                press.released_at.is_some() && press.via.as_deref() == Some(&input.binding_id)
            }) {
                press.released_at = None;
                self.follow_repeat();
                return None;
            }
        }
        if let Some(effect) = self.first_let_go(&input, now) {
            return Some(effect);
        }
        // DanyWhere: a key that doesn't hold the recording, whose release
        // ends it as drawn ([`between`]).
        if self.release_waits_to_end(&input, now) {
            return None;
        }
        let pending_release_binding = self
            .pending_release
            .as_ref()
            .map(|pending| pending.binding_id.as_str());
        let held_binding = match &self.stage {
            Stage::Recording(id) | Stage::Instruction(id) => Some(id.as_str()),
            Stage::Processing => self
                .pending_press
                .as_ref()
                .filter(|_| is_remembered)
                .map(|p| p.binding_id.as_str()),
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
        self.follow_input(&input, now);

        let press = input
            .press()
            .map(|press| self.instruction_press(press, &input.binding_id));
        // What it means while a dictation is at work says the circle the
        // workflow is in, where it has others than rest ([`standing`]).
        let press = match (self.follow.press_at_work(), &self.pending_press) {
            // A command holds nothing, whatever a key of that start does.
            (Some(meant), _) if input.external.is_some() => meant.map(|_| Press::tap()),
            (Some(meant), _) => meant,
            (None, Some(pending)) if self.follow.has_states() => Some(pending.press.clone()),
            // A key whose release is drawn as no hold shortcut's end.
            (None, _) if self.stage == Stage::Processing && input.is_pressed => {
                press.or_else(|| self.follow.drawn_press(&input.binding_id))
            }
            (None, _) => press,
        };

        // A busy pipeline can't accept lifecycle changes now: classify the
        // input against any already-remembered press instead of dropping it
        // silently.
        if let Stage::Processing = self.stage {
            // Only one press can be remembered. Once a key has claimed it,
            // inputs for a different one are ignored — the same rule as a
            // different binding pressed while recording — rather than silently
            // replacing the remembered press and breaking its parity.
            if let Some(pending) = &self.pending_press {
                if !is_remembered {
                    debug!(
                        "Ignoring input for '{}': '{}' is already pending",
                        input.binding_id, pending.binding_id
                    );
                    return None;
                }
            }
            if self.command_does_nothing_at_work(&input) {
                debug!("The command '{}' does nothing here", input.hotkey_string);
                return None;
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
                (BusyAction::Remember, Some(mut press)) => {
                    if let Some(mode) = self.follow.drives_instruction(&input.hotkey_string) {
                        press.mode = mode;
                    }
                    debug!(
                        "Remembering press for '{}': pipeline busy",
                        input.binding_id
                    );
                    let hold_threshold = self
                        .follow
                        .hold_time_of(&input.hotkey_string)
                        .unwrap_or(input.hold_threshold);
                    let command = input
                        .external
                        .as_ref()
                        .and_then(|from| self.follow.name_of(&input.binding_id, from));
                    self.pending_press = Some(PendingPress {
                        // A tap never ends on a release: locked from the start.
                        locked: press.mode == PressMode::Tap,
                        binding_id: input.binding_id,
                        hotkey_string: input.hotkey_string,
                        pressed_at: now,
                        press,
                        tap_through: false,
                        held: false,
                        hold_threshold,
                        command,
                        released_at: None,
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

        // DanyWhere: a press during a recording is what the workflow's run
        // decided ([`follow`]); the rules below only where it doesn't rule.
        if let Some(effect) = self.press_as_ruled(&input, now) {
            return effect;
        }
        // A start whose key no list says anything of drives its recording
        // as its box's circle goes on.
        let press = match self.stage {
            Stage::Idle => self.follow.own_press().or(press),
            _ => press,
        };
        if input.is_pressed {
            match &self.stage {
                // DanyWhere: an exit at rest that starts the spoken
                // instruction (A8), as the workflow's run decided it.
                Stage::Idle if self.follow.starts_instruction().is_some() => {
                    let binding_id = self.follow.starts_instruction().unwrap_or_default();
                    return Some(self.begin_instruction_from_rest(
                        binding_id,
                        input.hotkey_string,
                        now,
                        press,
                        input.hold_threshold,
                    ));
                }
                Stage::Idle => {
                    let Some(press) = press else {
                        debug!(
                            "Ignoring press for '{}': its combination is in no list now",
                            input.binding_id
                        );
                        return None;
                    };
                    if self.follow.ruling().is_none()
                        && input.external.as_ref().is_some_and(External::has_no_start)
                    {
                        debug!("The command '{}' starts nothing", input.hotkey_string);
                        return None;
                    }
                    // DanyWhere: whether it starts, and under which
                    // binding, is the workflow's run's ([`follow`]).
                    let Some(binding_id) = self.follow.starts(false, &input.binding_id) else {
                        debug!(
                            "Ignoring press for '{}': it starts nothing",
                            input.binding_id
                        );
                        return None;
                    };
                    // A tap never ends on a release: locked from the start.
                    let locked = press.mode == PressMode::Tap;
                    return Some(self.begin_recording(
                        binding_id,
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
                // binding that started it. Remote control ends it where the
                // circle the recording is in has the command.
                // DanyWhere: an instruction key with exactly this
                // combination (`start_keys::Roles::instruction`) goes on to
                // the instruction; the key's release can send it then.
                Stage::Recording(_)
                    if input.external.is_none() && input.roles.instruction.is_some() =>
                {
                    let instruction_id = input.roles.instruction.unwrap_or_default();
                    return self.begin_instruction(
                        &instruction_id,
                        &input.hotkey_string,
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
                        (_, Some(from)) => match self.end_from_outside(from) {
                            Some(end) => end,
                            None => {
                                debug!("'{}' ends nothing here", input.hotkey_string);
                                return None;
                            }
                        },
                        (Some(end_id), None) => EndChoice::Key(end_id),
                        // DanyWhere: while another app holds the keys and
                        // an end shortcut doesn't get through, a start
                        // shortcut ends too (`key_lock`).
                        (None, None) if input.roles.way_out => EndChoice::InsertOnly,
                        (None, None) => {
                            match self.end_of_its_box(&input.binding_id, &input.hotkey_string) {
                                Some(end) => end,
                                None => {
                                    debug!(
                                    "Ignoring press for '{}': no end shortcut has its combination",
                                    input.binding_id
                                );
                                    return None;
                                }
                            }
                        }
                    };
                    let id = id.clone();
                    // A key-up still in its grace window belongs to this recording.
                    self.let_pending_release_go();
                    return Some(self.begin_processing_with(id, input.hotkey_string, end));
                }
                Stage::Processing => {}
            }
        } else if self.stage == Stage::Idle {
            // A release may start a recording in a workflow a person
            // changed; one the lists make has no such box.
            return self.start_as_ruled(&input.hotkey_string, now, input.hold_threshold);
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
            if let Some(effect) = self.release_as_ruled(&input.binding_id, &input.hotkey_string) {
                return effect;
            }
            let instruction_key_down = self.instruction_key_down();
            return self.finish_hold(
                input.binding_id,
                input.hotkey_string,
                now,
                input.hold_threshold,
                instruction_key_down,
            );
        } else {
            return self.end_let_go(&input.hotkey_string);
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
        let next = match (grace, held) {
            (Some(grace), Some(held)) if held.0 < grace.0 => Some(held),
            (Some(grace), _) => Some(grace),
            (None, held) => held,
        };
        // Only in a workflow with circles between recordings, and only
        // there, where neither of the others waits.
        let next = next.or_else(|| {
            self.follow
                .hold_time_due(self.stage == Stage::Processing)
                .map(|at| (at, Step::TimePassed))
        });
        match (next, self.offering.look_again) {
            (Some(next), Some(look)) if next.0 <= look => Some(next),
            (_, Some(look)) => Some((look, Step::LookAtOffer)),
            (next, None) => next,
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

    /// DanyWhere: [`lets_go`](Self::lets_go) without the clock: only a
    /// recording that locked.
    fn lets_go_once_locked(&mut self) -> bool {
        let due = self.held_back.is_some() && self.is_recording_locked();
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
            Stage::Recording(id) | Stage::Instruction(id) if *id == pending.binding_id => {
                self.follow
                    .release(&pending.hotkey_string, pending.released_at);
                if let Some(effect) =
                    self.release_as_ruled(&pending.binding_id, &pending.hotkey_string)
                {
                    return effect;
                }
                self.finish_hold(
                    pending.binding_id,
                    pending.hotkey_string,
                    pending.released_at,
                    pending.hold_threshold,
                    pending.instruction_key_down,
                )
            }
            Stage::Recording(_) | Stage::Instruction(_) => {
                self.follow
                    .release(&pending.hotkey_string, pending.released_at);
                self.end_let_go(&pending.hotkey_string)
            }
            Stage::Processing => {
                self.follow
                    .edge_outside(&pending.hotkey_string, false, pending.released_at);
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
    ///
    /// DanyWhere: a completed hold whose recording runs on after it starts
    /// that recording, locked.
    fn finish_pending_hold(&mut self, release: &PendingRelease) {
        let outlives = self.follow.outlives_its_hold(&release.binding_id);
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
        // The keyboard library decided a tap-through press itself.
        let threshold = if pending.tap_through {
            release.hold_threshold
        } else {
            pending.hold_threshold
        };
        if pending.press.mode == PressMode::Auto && held < threshold {
            debug!(
                "Tap ({held:?}) for '{}' while busy: will start locked on when the pipeline drains",
                release.binding_id
            );
            pending.locked = true;
        } else if outlives && held >= release.hold_threshold {
            pending.locked = true;
            pending.held = true;
            pending.released_at = Some(release.released_at);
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
        let own_end = self.follow.own_hold_end(&binding_id);
        let Some(hold) = &mut self.hold else {
            // No hold bookkeeping means we cannot tell a tap from a hold;
            // stopping is the safe reading (it is what push-to-talk always did).
            let end = own_end.unwrap_or_else(|| Press::tap().held_end(&binding_id));
            return Some(self.begin_processing_with(binding_id, hotkey_string, end));
        };
        let held = released_at.saturating_duration_since(hold.pressed_at);
        let threshold = hold.own_threshold.unwrap_or(threshold);
        if held >= threshold {
            let end = own_end.unwrap_or_else(|| hold.press.held_end(&binding_id));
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
        // A key that went up right before may have held the circle the
        // recording came from: that is left first.
        self.let_pending_release_go();
        self.follow.rest();
        // An explicit cancel abandons any remembered start too — the user
        // asked for silence, not a deferred recording.
        self.pending_press = None;
        let recording = self.recording_binding().is_some();
        let processing = matches!(self.stage, Stage::Processing);
        let again = processing && self.cancelled;
        // DanyWhere: a text that goes in after its flow ended is cut short
        // too, as the person still sees that dictation at work: while
        // nothing newer shows, be it that a cancelled flow still ends or a
        // hold shortcut's key was only just pressed (`insert_now`).
        let newer_shows = match self.stage {
            Stage::Idle => false,
            Stage::Processing => !self.cancelled,
            Stage::Recording(_) | Stage::Instruction(_) => !self.is_secret(),
        };
        let inserting = self.inserting > 0 && !self.inserting_cancelled && !newer_shows;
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
    /// one as a press of its own key would (`start_keys::end_as_press`),
    /// though no key was pressed ([`EndChoice::by_no_key`]).
    fn on_finish_as(&mut self, end: Option<EndChoice>) -> Option<Effect> {
        let binding_id = self.recording_binding()?.to_string();
        // A key-up still in its grace window belongs to this recording.
        self.let_pending_release_go();
        self.follow.rest();
        let end = end
            .or_else(|| crate::start_keys::end_as_press(&binding_id))
            .unwrap_or_else(|| EndChoice::Start(binding_id.clone()))
            .by_no_key();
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
        self.follow.lose();
        Some(self.begin_recording(
            binding_id,
            "insert-service".to_string(),
            now,
            true,
            Press::tap(),
            Duration::ZERO,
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
        self.follow.back_where_remembered();
        let own_threshold = (!pending.tap_through).then_some(pending.hold_threshold);
        let start = self.start_pending(pending)?;
        if let Some(hold) = &mut self.hold {
            hold.own_threshold = own_threshold;
        }
        Some(start)
    }

    /// The start of `pending`, the press remembered until now.
    fn start_pending(&mut self, pending: PendingPress) -> Option<Effect> {
        // A command goes through the run in every workflow: no key says how
        // its recording ends, only the circle it leads to does.
        if self.follow.has_states()
            || self.follow.outlives_its_hold(&pending.binding_id)
            || (pending.command.is_some() && self.follow.workflow().is_some())
        {
            return self.start_remembered(pending);
        }
        // A press remembered while the dictation was at work starts
        // outside the workflow, which took no exit for it (`follow`): the
        // run is out of step until the coordinator is at rest again.
        self.follow.lose();
        debug!(
            "Pipeline drained; starting remembered press for '{}'",
            pending.binding_id
        );
        // DanyWhere: a press of a key that starts the spoken instruction
        // at rest starts it.
        if self.follow.instruction_binding(&pending.binding_id) {
            return Some(self.remembered_instruction(pending));
        }
        // DanyWhere: a tap-through press whose hold isn't reported yet
        // starts secretly; its tap may still take it back.
        if pending.tap_through && !pending.held {
            return Some(self.begin_secretly(
                pending.binding_id,
                pending.hotkey_string,
                pending.pressed_at,
                pending.press,
            ));
        }
        let start = self.begin_recording(
            pending.binding_id,
            pending.hotkey_string,
            pending.pressed_at,
            pending.locked,
            pending.press,
            pending.hold_threshold,
        );
        if let Some(hold) = &mut self.hold {
            hold.tap_through = pending.tap_through;
        }
        Some(start)
    }

    /// Reconcile the optimistic `Stage::Recording` after the executor reports
    /// whether recording actually began (microphone access can be denied).
    fn on_start_result(&mut self, binding_id: &str, started: bool) {
        if !started
            && matches!(&self.stage, Stage::Recording(id) | Stage::Instruction(id) if id == binding_id)
        {
            self.stage = Stage::Idle;
            self.instruction = None;
            self.hold = None;
            self.held_back = None;
            // Its key may have gone up right before: nothing else says so.
            self.let_pending_release_go();
            self.follow.rest();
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
            keys: hotkey_string.clone(),
            tap_through: false,
            own_threshold: None,
            held_unseen: false,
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
        self.let_pending_release_go();
        self.instruction = None;
        Effect::Discard { binding_id }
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
    ///
    /// `overlay_shows` is what [`overlay_shows`](Self::overlay_shows) said
    /// before the discard, which lets the dictation's own look go.
    fn held_too_short(&mut self, _binding_id: &str, _overlay_shows: bool) {}
    /// DanyWhere: whether the overlay shows for the recording that runs,
    /// by its profile's look: asked before a discard, since that forgets
    /// the profile's look and the settings in use would answer after it.
    fn overlay_shows(&mut self) -> bool {
        true
    }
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
    /// What the combination registered as `binding_id` is in the workflow
    /// of the profile that applies now (`workflow::roles`).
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
    /// DanyWhere: the recording was cut to its instruction by the press of
    /// instruction key `instruction_id` as its own binding: its release
    /// sends the dictation, so it holds the recording
    /// (`app_profiles::HeldKey`, A239, 4).
    fn instruction_key_holds(&mut self, _instruction_id: &str) {}
    /// DanyWhere: the instruction key told by
    /// [`EffectRunner::instruction_key_holds`] no longer holds the
    /// recording: tapped, it locked the instruction, and its release means
    /// nothing any more, as a tapped start or hold shortcut's
    /// (`app_profiles::HeldKey::instruction_let_go`). Also told where the
    /// instruction ended or went, which lets go of every key anyway.
    fn instruction_key_let_go(&mut self) {}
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
    /// DanyWhere: a start of `binding_id` was refused: an update is being
    /// installed and DanyWhere starts again or quits
    /// (`PhaseBoard::hold_starts_if_idle`). Nothing was recorded; the app
    /// says why. A hold shortcut's tap-through press is told only once it
    /// turns out a hold, never for a tap.
    fn start_held(&mut self, _binding_id: &str) {}
    /// DanyWhere: start recording for `binding_id` as a spoken instruction
    /// from its first moment (a workflow's exit at rest that takes A8);
    /// whether it began.
    fn start_instruction(&mut self, _binding_id: &str, _hotkey: &str) -> bool {
        false
    }

    /// DanyWhere: the workflow of the profile whose keys apply now, kept
    /// since the last change of the settings (`workflow::KeptWorkflows`);
    /// the run beside the coordinator follows it ([`follow`]).
    fn workflow(&mut self) -> Option<std::sync::Arc<crate::workflow::Kept>> {
        None
    }

    /// DanyWhere: the layer (`default` or a profile's id) the last
    /// [`EffectRunner::workflow`] is of, so that a workflow of the same
    /// layer changed during a recording waits for rest and the dictation
    /// keeps the one it began with; `None`: not said, and every change is
    /// followed at once.
    fn workflow_layer(&mut self) -> Option<String> {
        None
    }

    /// DanyWhere: which circle without a recording each workflow is in and
    /// the keys down ([`standing`]), told where it changed.
    fn stands(&mut self, _standing: &Standing) {}

    /// DanyWhere: the workflow the recording follows, with its layer, told
    /// where it changed; `None` at rest. Its shortcuts and end go by it.
    fn workflow_followed(&mut self, _followed: Option<crate::workflow::Followed>) {}

    /// DanyWhere: "Insert" is offered for the recording of `binding_id` as
    /// the number `offer`, since no key ends it with its text where it is
    /// ([`insert_offer`]); `None`: no more. Told where it changed; `before`
    /// a start, a reveal or an end is carried out, else after the step.
    fn insert_offered(&mut self, _offer: Option<u32>, _binding_id: &str, _before: bool) {}

    /// DanyWhere: whether the recorder records now, or closes the microphone;
    /// `None`: not said.
    fn records(&mut self) -> Option<bool> {
        None
    }

    /// DanyWhere: whether any key comes to DanyWhere on this computer; where
    /// none does, the commands from outside are how it is used
    /// (`workflow::without_end`).
    fn keys_are_heard(&self) -> bool {
        true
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
    /// DanyWhere: a hold time passed a circle without a recording waits for
    /// ([`follow::Follow::hold_time_due`]).
    TimePassed,
    /// DanyWhere: a hold time passed in the recording's circle, which may
    /// change what is offered there ([`insert_offer`]).
    LookAtOffer,
}

/// DanyWhere: one step of the coordinator thread ([`handle_step`]).
fn take_step(
    runner: &mut impl EffectRunner,
    state: &mut CoordinatorState,
    reported: &mut Reported,
    step: Step,
) {
    // DanyWhere: a press held longer than any press lasts lost its end.
    crate::tapped_key_log::write_out_if_older(Instant::now());
    // DanyWhere: a press that may be a key typed as such logs nothing from
    // here on, what the run beside says of it included, until it is a hold
    // (`tapped_key_log`).
    if let Step::Command(Command::TapThrough {
        phase: TapThroughPhase::Pressed,
        ..
    }) = &step
    {
        if state.recording_binding().is_none() {
            crate::tapped_key_log::begin();
        }
    }
    // An end shortcut's release means something only where its press went
    // on to the instruction, or where a workflow has circles between
    // recordings, also another profile's.
    if let Step::Command(Command::EndKey {
        key,
        is_pressed: false,
        ..
    }) = &step
    {
        if state.cut_to_with(key).is_none() && !state.follow.knows_states() {
            return;
        }
    }
    // Between recordings a hold time may be running in the circle of the
    // workflow that applies again; during one the next key's edge tells.
    if matches!(&step, Step::Command(Command::WorkflowChanged))
        && (state.recording_binding().is_some() || !state.follow.knows_states())
    {
        if state.recording_binding().is_some() {
            let workflow = runner.workflow();
            let layer = runner.workflow_layer();
            state.applies_ahead(workflow, layer, Instant::now());
            publish_offer(runner, state, reported, false);
        }
        return;
    }
    if matches!(&step, Step::LookAtOffer) {
        publish_offer(runner, state, reported, false);
        return;
    }
    // DanyWhere: the run beside the coordinator follows the workflow of
    // the profile whose keys apply now, asked at a key's edge and
    // where another one applies between recordings.
    let edge_at = match &step {
        Step::Command(Command::Input(input) | Command::TapThrough { input, .. }) => {
            Some(input.received_at)
        }
        Step::Command(
            Command::InstructionKey { received_at, .. } | Command::EndKey { received_at, .. },
        ) => Some(*received_at),
        Step::Command(Command::ToRest | Command::WorkflowChanged) => Some(Instant::now()),
        _ => None,
    };
    if let Some(at) = edge_at {
        let workflow = runner.workflow();
        let layer = runner.workflow_layer();
        reported.beside.offered(workflow.as_ref(), layer.as_deref());
        state.follow.offer_in(workflow, layer, Some(at));
        state.follows_now();
    }
    let cmd = match step {
        Step::Command(cmd) => cmd,
        Step::LookAtOffer => return,
        Step::HoldTimeReached => {
            let_held_back_go(runner, state, Some(Instant::now()));
            return;
        }
        Step::TimePassed => {
            if let Some(effect) = state.on_time_passed() {
                run_effect(runner, state, reported, effect);
            }
            state.settle_follow();
            publish_phase(runner, state, reported);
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
            let_held_back_go(runner, state, None);
            state.settle_follow();
            publish_phase(runner, state, reported);
            return;
        }
    };
    let was_locked = state.is_recording_locked();
    let may_come_to_rest =
        state.recording_binding().is_some() || matches!(&cmd, Command::ProcessingFinished);
    let instruction_key_held = state.instruction_key_holding().is_some();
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
            // DanyWhere: a hold's lines go out now, a tap's are forgotten
            // at the end of this step (`tapped_key_log`).
            match phase {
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
                // A tap whose recording runs on was no key typed.
                if tapped && matches!(effect, Effect::Reveal { .. }) {
                    crate::tapped_key_log::write_out();
                    tapped = false;
                }
                run_effect(runner, state, reported, effect);
            }
        }
        Command::Cancel => {
            let effect = state.on_cancel();
            run_effect(runner, state, reported, effect);
        }
        Command::ProcessingFinished => {
            if state.pending_press.is_some() {
                let workflow = runner.workflow();
                state.follow.dictates_in(workflow.clone());
                // Its keys are the ones registered for what starts now.
                state.applies_ahead(workflow, runner.workflow_layer(), Instant::now());
            }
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
        Command::InsertRecording { turn } => {
            if let Some(effect) = state.on_insert_recording(turn) {
                run_effect(runner, state, reported, effect);
            }
        }
        Command::StartLocked { binding_id } => {
            match state.on_start_locked(binding_id, Instant::now()) {
                Some(effect) => run_effect(runner, state, reported, effect),
                None => debug!("Not starting a recording: one runs already"),
            }
        }
        Command::EndKey {
            end_id,
            key,
            is_pressed,
            hold_threshold,
            received_at,
        } => {
            let effect =
                state.on_end_key_edge(&end_id, &key, is_pressed, hold_threshold, received_at);
            match effect {
                Some(effect) => run_effect(runner, state, reported, effect),
                None => debug!("End shortcut '{end_id}' ends nothing"),
            }
        }
        Command::ToRest => state.on_to_rest(),
        // The run follows it already, as every edge.
        Command::WorkflowChanged => {}
        Command::InstructionKey {
            instruction_id,
            key,
            is_pressed,
            hold_threshold,
            received_at,
        } => {
            if let Some(effect) = state.on_instruction_key(
                &instruction_id,
                &key,
                is_pressed,
                received_at,
                hold_threshold,
            ) {
                run_effect(runner, state, reported, effect);
            }
        }
    }
    if !was_locked && state.is_recording_locked() {
        runner.phase(RecordingPhase::Locked);
        tell_tapped(runner, state);
    }
    if instruction_key_held && state.instruction_key_holding().is_none() {
        runner.instruction_key_let_go();
    }
    let_held_back_go(runner, state, None);
    state.settle_follow();
    // A recording over by no key of the workflow that applies now, one a
    // press remembered in another profile began or couldn't, leaves the run
    // in the workflow it was in: it goes to the one that applies, in whose
    // circle a hold time may be running.
    let records = state.recording_binding().is_some();
    if may_come_to_rest && !records && state.follow.knows_states() {
        let workflow = runner.workflow();
        let layer = runner.workflow_layer();
        state.follow.offer_in(workflow, layer, Some(Instant::now()));
        state.settle_follow();
    }
    publish_phase(runner, state, reported);
    if tapped {
        crate::tapped_key_log::forget();
    }
}

/// DanyWhere: a recording that held back its audio and is a dictation now
/// lets it go: once it locked, after any step, and once its hold time and a
/// release's grace passed with the key down only at `now`, the step
/// [`Step::HoldTimeReached`], which the thread takes only when nothing
/// waits for it. A step that ran past the hold time (a start that opened
/// the microphone, say) leaves the clock alone: a release may be waiting
/// behind it, and it comes first.
fn let_held_back_go(
    runner: &mut impl EffectRunner,
    state: &mut CoordinatorState,
    now: Option<Instant>,
) {
    let lets_go = match now {
        Some(now) => state.lets_go(now),
        None => state.lets_go_once_locked(),
    };
    if lets_go {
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
    let offering = std::mem::take(&mut state.offering);
    *state = CoordinatorState::new();
    state.inserting = inserting;
    state.offering = offering.after();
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

fn run_effect(
    runner: &mut impl EffectRunner,
    state: &mut CoordinatorState,
    reported: &mut Reported,
    effect: Effect,
) {
    state.follow.saw(&effect);
    reported.beside.saw(&effect);
    // What is registered follows the keys down, so they are told before a
    // start or an end changes what is wanted.
    publish_standing(runner, state, reported);
    publish_offer(runner, state, reported, true);
    match effect {
        Effect::Start {
            binding_id,
            hotkey_string,
        } => {
            // DanyWhere: the start shows from its beginning, before the
            // microphone opens (the tray did so before the phase existed),
            // unless an update's restart holds starts off.
            if !claim_start(runner, reported, DictationPhase::Starting) {
                runner.start_held(&binding_id);
                state.on_start_result(&binding_id, false);
                runner.phase(RecordingPhase::StartFailed);
                return;
            }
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
            let end = state.follow.in_the_dictations_ids(end);
            runner.stop(&binding_id, &hotkey_string, &end);
            runner.phase(RecordingPhase::Stopped);
        }
        Effect::Discard { binding_id } => {
            let overlay_shows = runner.overlay_shows();
            runner.discard(&binding_id);
            runner.phase(RecordingPhase::Cancelled);
            runner.recording_cancelled();
            // Only a hold shortcut alone released too soon is discarded.
            runner.held_too_short(&binding_id, overlay_shows);
        }
        Effect::BeginInstruction {
            binding_id,
            instruction_id,
            pressed_at,
        } => {
            let began = runner.begin_instruction(&binding_id, &instruction_id, pressed_at);
            state.on_instruction_result(began);
            if let Some(id) = state.instruction_key_holding() {
                runner.instruction_key_holds(&id);
            }
        }
        Effect::StartInstruction {
            binding_id,
            hotkey_string,
        } => from_rest::run(runner, state, reported, &binding_id, &hotkey_string),
        Effect::StartSecret {
            binding_id,
            hotkey_string,
        } => {
            let secret = DictationPhase::Recording {
                locked: false,
                shown: false,
            };
            if !claim_start(runner, reported, secret) {
                // Nothing shows yet: a tap goes to the app in front as if
                // DanyWhere weren't there; only a hold is told.
                state.on_start_result(&binding_id, false);
                state.secret_held = Some(binding_id);
                return;
            }
            let started = runner.start_secret(&binding_id, &hotkey_string);
            state.on_start_result(&binding_id, started);
        }
        Effect::TellStartHeld { binding_id } => runner.start_held(&binding_id),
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

mod between;
mod by_rules;
use by_rules::beside::handle_step;
pub use by_rules::decided_by::DecidedBy;
mod cancel;
pub use cancel::{clean_up_audio, Cancelling, CleanUp, CleanUpAudio};
mod classify;
use classify::{classify_busy_input, classify_ptt_event, BusyAction, PttAction};
mod end_key;
mod external;
use external::External;
mod follow;
mod from_rest;
mod handle;
pub use handle::TranscriptionCoordinator;
mod if_let_go;
pub use if_let_go::KeysNow;
mod insert_offer;
use insert_offer::publish_offer;
mod instruction;
use instruction::InstructionPress;
mod phase;
mod publish;
pub use phase::{DictationPhase, FlowStep, PhaseBoard, PhaseChange, StartsHolder, StartsHolders};
use publish::{announce, claim_start, publish_phase, publish_standing, Reported};
mod standing;
pub use standing::Standing;

mod tap_through;
pub use tap_through::TapThroughPhase;

#[cfg(test)]
mod cancel_meets_shown_tests;
#[cfg(test)]
mod from_rest_tests;
#[cfg(test)]
mod tests;
