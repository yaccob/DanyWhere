//! The handle of the coordinator's thread: the app sends it key edges,
//! commands and the flow's steps, and reads the dictation's phase from it.

use std::sync::mpsc::{self, Sender};
use std::thread;

use super::by_rules::beside::Beside;
use super::*;

/// DanyWhere: what the coordinator thread waited for. One exists at a
/// time, moved straight into [`handle_step`], so its size doesn't matter.
#[allow(clippy::large_enum_variant)]
pub(super) enum Step {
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

/// What of `command` is left for a step: nothing of a question whether this
/// thread goes on, which is answered here, nor of a press that came too late
/// ([`EffectRunner::came_too_late`]).
pub(super) fn still_to_do(runner: &mut impl EffectRunner, command: Command) -> Option<Command> {
    let pressed = match &command {
        Command::Input(input) if input.is_pressed && input.external.is_none() => {
            Some((&input.hotkey_string, input.received_at))
        }
        Command::EndKey {
            key,
            is_pressed: true,
            received_at,
            ..
        }
        | Command::InstructionKey {
            key,
            is_pressed: true,
            received_at,
            ..
        } => Some((key, *received_at)),
        Command::CancelKey { keys, at } => Some((keys, *at)),
        _ => None,
    };
    if pressed.is_some_and(|(keys, at)| runner.came_too_late(keys, at)) {
        warn!("A key pressed before the keys were given back does nothing any more");
        return None;
    }
    match command {
        Command::Answer(answer) => {
            answer();
            None
        }
        Command::CancelKey { .. } => Some(Command::Cancel),
        command => Some(command),
    }
}

/// Serialises all transcription lifecycle events through a single thread
/// to eliminate race conditions between keyboard shortcuts, signals, and
/// the async transcribe-paste pipeline. The thread is a thin shell: it
/// transports commands to the pure [`CoordinatorState`] and executes the
/// returned [`Effect`]s.
pub struct TranscriptionCoordinator {
    pub(super) tx: Sender<Command>,
    /// DanyWhere: the dictation's phase as the thread last published it.
    board: PhaseBoard,
    who: DecidedBy,
}

impl TranscriptionCoordinator {
    /// DanyWhere: the coordinator thread with `runner` as its executor: the
    /// app's is `coordinator_effects::AppEffects` (with `new`), a test's
    /// records what it was asked to do. Who was chosen at the start decides
    /// ([`DecidedBy::chosen`]).
    pub fn with_runner(runner: impl EffectRunner) -> Self {
        Self::decided_by(DecidedBy::chosen(), runner)
    }

    /// DanyWhere: [`Self::with_runner`], with `who` deciding.
    pub fn decided_by(who: DecidedBy, mut runner: impl EffectRunner) -> Self {
        let (tx, rx) = mpsc::channel();
        let board = PhaseBoard::default();
        let thread_board = board.clone();

        thread::spawn(move || {
            if who == DecidedBy::Rules {
                return super::by_rules::control::run(runner, rx, thread_board);
            }
            let mut state = CoordinatorState::new();
            // DanyWhere: the phase as last published.
            let mut reported = Reported::on(thread_board);
            reported.beside = Beside::new(who == DecidedBy::CoordinatorBesideRules);

            loop {
                let step = if let Some((deadline, due)) = state.next_deadline() {
                    match rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                        Ok(cmd) => match still_to_do(&mut runner, cmd) {
                            Some(cmd) => Step::Command(cmd),
                            None => continue,
                        },
                        Err(mpsc::RecvTimeoutError::Timeout) => due,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                } else {
                    match rx.recv() {
                        Ok(cmd) => match still_to_do(&mut runner, cmd) {
                            Some(cmd) => Step::Command(cmd),
                            None => continue,
                        },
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

        Self { tx, board, who }
    }

    /// DanyWhere: whether the run by the workflow's rules decides, and so
    /// what is registered (`workflow::registration::by_state`).
    pub fn goes_by_rules(&self) -> bool {
        self.who == DecidedBy::Rules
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

    /// Send a toggle of DanyWhere's own (the button of a field that
    /// dictates into itself) as `binding_id`. Always a toggle press, always
    /// exempt from debounce — see [`InputEvent::external`]; a recording it
    /// ends with `end`, whatever circle it is in
    /// (`workflow::commands::remote`).
    pub fn send_external_input(&self, binding_id: &str, source: &str, end: EndChoice) {
        self.send_from_outside(binding_id, source, External::Own(end));
    }

    /// Send a command from outside (SIGUSR2, CLI flag), as
    /// [`Self::send_external_input`], but it does only what the circle the
    /// dictation is in has for it (`workflow::commands::command`).
    pub fn send_command(&self, command: crate::workflow::commands::Command, source: &str) {
        // One that starts nothing at rest has no binding: its name stands
        // in, and no recording runs under it.
        let binding_id = command.binding_id.clone();
        let binding_id = binding_id.unwrap_or_else(|| command.name.to_string());
        self.send_from_outside(&binding_id, source, External::Command(command));
    }

    fn send_from_outside(&self, binding_id: &str, source: &str, from: External) {
        self.send(InputEvent {
            binding_id: binding_id.to_string(),
            hotkey_string: source.to_string(),
            is_pressed: true,
            hold_threshold: Duration::ZERO,
            external: Some(from),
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

    /// DanyWhere: [`Self::cancel`] by the cancel shortcut `keys`, pressed at
    /// `at`.
    pub fn cancel_pressed(&self, keys: &str, at: Instant) {
        let keys = keys.to_string();
        if self.tx.send(Command::CancelKey { keys, at }).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: has the coordinator's thread run `answer` after everything
    /// it was told before (`key_lease::Way::ask`); never waits.
    pub fn ask(&self, answer: crate::key_lease::Answer) {
        if self.tx.send(Command::Answer(answer)).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: the keys given back to the app in front are about to be
    /// taken again: one that is down now is no press.
    pub fn keys_back(&self) {
        if self.tx.send(Command::KeysBack).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    pub fn notify_processing_finished(&self) {
        if self.tx.send(Command::ProcessingFinished).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: [`Self::notify_processing_finished`] of the recording
    /// session `session`: one that ended before a crash ends no later one.
    pub fn finished(&self, session: u64) {
        if self
            .tx
            .send(Command::ProcessingFinishedOf(session))
            .is_err()
        {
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

    /// DanyWhere: brings the workflow whose keys apply back to rest from
    /// another circle without a recording; nothing while one runs.
    pub fn bring_to_rest(&self) {
        if self.tx.send(Command::ToRest).is_err() {
            warn!("Transcription coordinator channel closed");
        }
    }

    /// DanyWhere: another workflow applies than before, though no key
    /// moved: where a key is down in the circle of that one, its hold time
    /// runs on.
    pub fn workflow_changed(&self) {
        if self.tx.send(Command::WorkflowChanged).is_err() {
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
        key: &str,
        is_pressed: bool,
        hold_threshold: Duration,
        at: Instant,
    ) {
        let command = Command::InstructionKey {
            instruction_id: instruction_id.to_string(),
            key: key.to_string(),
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
