//! The coordinator's thread with the run by the rules deciding: it takes the
//! same commands, asks the same [`EffectRunner`] and publishes the same
//! phase, circles and workflow as the coordinator's own ([`handle_step`]),
//! so nobody around it needs to know which of the two runs.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{Receiver, RecvTimeoutError};

use log::{error, warn};

use super::*;
use crate::workflow::{CircleChange, Followed};

/// What the thread knows beside the run.
#[derive(Clone)]
pub(in super::super) struct Control<R> {
    pub(in super::super) runner: R,
    pub(in super::super) rules: ByRules,
    reported: Reported,
    /// How far the dictation at work is, and whether it was cancelled.
    step: FlowStep,
    cancelled: bool,
    /// The recording holds back what would go to a server: its key let go of
    /// now would drop it.
    holds_audio: bool,
    locked: bool,
    /// The instruction key that holds the recording.
    instruction_key: Option<(String, String)>,
    /// The step under way is a key's that is registered for a recording
    /// alone: only such a one holds it with the instruction, one that starts
    /// a recording too holds it already ([`EffectRunner::instruction_key_holds`]).
    in_a_recording_alone: bool,
    /// The key held back whose start an update held off, with its binding.
    refused: Option<(String, String)>,
    /// What was told of the circles, and why it last changed.
    standing: Standing,
    followed: Option<Followed>,
    /// The binding of the last recording.
    last_binding: String,
    /// The microphone was found open at rest and is being closed.
    closes: bool,
    /// The workflow whose keys apply since no key moved: the run takes it up
    /// at the next key's edge, but what is offered goes by it.
    ahead: Option<(Option<Arc<Kept>>, Option<String>)>,
    now: Instant,
    /// A recording is about to begin, but its microphone isn't open yet, which
    /// may take seconds: no other key is taken from the app in front.
    opens: bool,
    /// The number of the offer that stands, and of the last one.
    pub(in super::super) offer: Option<u32>,
    last_offer: u32,
}

/// Takes the commands until nobody sends any more.
pub(in super::super) fn run(
    runner: impl EffectRunner,
    commands: Receiver<Command>,
    board: PhaseBoard,
) {
    let mut control = Control::new(runner, board);
    loop {
        let command = match control.rules.next_due() {
            Some(due) => {
                match commands.recv_timeout(due.saturating_duration_since(Instant::now())) {
                    Ok(command) => Some(command),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            None => match commands.recv() {
                Ok(command) => Some(command),
                Err(_) => break,
            },
        };
        let command = match command {
            Some(command) => match still_to_do(&mut control.runner, command) {
                Some(command) => Some(command),
                None => continue,
            },
            None => None,
        };
        let now = Instant::now();
        if catch_unwind(AssertUnwindSafe(|| control.take(command, now))).is_err() {
            control.recover();
        }
    }
    debug!("Transcription coordinator exited");
}

impl<R: EffectRunner> Control<R> {
    pub(in super::super) fn new(runner: R, board: PhaseBoard) -> Self {
        Self {
            runner,
            rules: ByRules::default(),
            reported: Reported::on(board),
            step: FlowStep::Transcribing,
            cancelled: false,
            holds_audio: false,
            locked: false,
            instruction_key: None,
            in_a_recording_alone: false,
            refused: None,
            standing: Standing::default(),
            followed: None,
            last_binding: String::new(),
            closes: false,
            ahead: None,
            now: Instant::now(),
            opens: false,
            offer: None,
            last_offer: 0,
        }
    }

    /// The same on a board of its own.
    #[cfg(test)]
    pub(in super::super) fn moves_to(&mut self, board: PhaseBoard) {
        self.reported.moves_to(board);
    }

    /// One step: `command`, or only that time passed until `now`.
    pub(in super::super) fn take(&mut self, command: Option<Command>, now: Instant) {
        crate::tapped_key_log::write_out_if_older(now);
        self.now = now;
        self.in_a_recording_alone = matches!(
            command,
            Some(Command::EndKey { .. } | Command::InstructionKey { .. })
        );
        let Some(command) = command else {
            self.hears(Heard::Nothing, now, None);
            return;
        };
        let mut typed = false;
        if let Command::TapThrough { phase, .. } = &command {
            match phase {
                // A key held back may be one typed: no line of it until it is
                // a hold (`tapped_key_log`).
                TapThroughPhase::Pressed if !self.rules.records() => crate::tapped_key_log::begin(),
                TapThroughPhase::Pressed => {}
                TapThroughPhase::Held | TapThroughPhase::Released => {
                    crate::tapped_key_log::write_out()
                }
                TapThroughPhase::Tapped => typed = true,
            }
        }
        let (heard, at) = Heard::of(&command);
        let at = at.unwrap_or(now);
        let asks = at_an_edge(&command);
        if asks {
            let kept = self.runner.workflow();
            let layer = self.runner.workflow_layer();
            let waits_for_a_key = matches!(command, Command::WorkflowChanged);
            if waits_for_a_key && self.rules.records() {
                self.ahead = Some((kept, layer));
            } else {
                self.ahead = None;
                let effects = self.rules.follows(kept.as_ref(), layer.as_deref(), at);
                // Worked out before its keys are registered, not as the first
                // of them starts a recording.
                kept.iter().filter(|kept| kept.runs).for_each(|kept| {
                    kept.heard_by_state();
                });
                self.carries_out(effects, at, CircleChange::Dictation);
            }
        }
        match &command {
            Command::Input(input) if input.is_pressed && input.external.is_none() => {
                let roles = self.runner.roles(&input.binding_id);
                self.rules.may_leave(roles.way_out);
            }
            Command::InsertRecording { turn } if self.offer != Some(*turn) => {
                debug!("Insert came after its offer ended; the recording stays as it is");
                return;
            }
            Command::FlowStep(step) if self.rules.at_work() => self.step = *step,
            Command::KeysBack => self.rules.listens_anew(now),
            _ => {}
        }
        let shows = self.hears(heard, at, Some(&command));
        if typed && !shows {
            crate::tapped_key_log::forget();
        } else if typed {
            crate::tapped_key_log::write_out();
        }
    }

    /// The run hears `heard`; what that carries out is carried out, and what
    /// changed is told. Whether something began to show.
    fn hears(&mut self, heard: Heard, at: Instant, command: Option<&Command>) -> bool {
        self.tell_refused(&heard);
        let to_rest = matches!(heard, Heard::ToRest);
        let recorded = self.rules.records();
        self.reads_the_keys();
        let effects = self.rules.hears(heard, at);
        // Before their registration is asked for: what is down now was down
        // before anybody listens to it.
        self.reads_the_keys();
        let why = match to_rest {
            true => CircleChange::ToRest,
            // What a key going up leads on while it still records is the
            // key's doing, not the dictation's.
            false if recorded && !self.rules.records() => CircleChange::Dictation,
            false => CircleChange::Switched,
        };
        let shows = self.carries_out(effects, at, why);
        if matches!(command, Some(Command::ToRest)) {
            debug!("Back to rest: {}", self.rules.whereabouts());
        }
        self.settle(why);
        if let Some(effect) = self.microphone_apart() {
            self.carry_out(effect);
            self.settle(CircleChange::Dictation);
        }
        shows
    }

    /// Asks the system which keys are down, where the run wants to know.
    fn reads_the_keys(&mut self) {
        if let Some(keys) = self.rules.keys_to_read(self.now) {
            let down = self.runner.keys_down(&keys);
            self.rules.read_as_down(down, self.now);
        }
    }

    /// Carries `effects` out, and what follows where one fails; whether
    /// something began to show.
    fn carries_out(&mut self, effects: Vec<Effect>, at: Instant, why: CircleChange) -> bool {
        let mut effects: VecDeque<Effect> = effects.into();
        let mut shows = false;
        self.opens = effects.iter().any(begins);
        while let Some(effect) = effects.pop_front() {
            // What is registered follows the keys down, so they are told
            // before a start or an end changes what is wanted.
            self.publish_standing(why);
            self.publish_offer(true);
            shows |= matches!(effect, Effect::Reveal { .. } | Effect::Start { .. });
            if let Some(failed) = self.carry_out(effect) {
                effects.extend(self.rules.hears(failed, at));
            }
        }
        if std::mem::take(&mut self.opens) {
            self.opened();
        }
        shows
    }

    /// The microphone is open, or didn't open: whoever is told next what is
    /// registered takes any other key too. One that went down meanwhile went to
    /// the app in front and is no press here.
    fn opened(&mut self) {
        self.rules.listens_anew(self.now);
        self.reads_the_keys();
    }

    /// The net against the microphone itself, whatever the parts believe:
    /// where it is closed although the recording shows, and where it is open
    /// although nothing is recorded or worked on, the recording ends, and
    /// what it holds goes in as it was spoken. One found open again right
    /// after that is closed without its text, or it would never be.
    fn microphone_apart(&mut self) -> Option<Effect> {
        let phase = self.rules.phase();
        let open = self.runner.records()?;
        let apart = match phase {
            DictationPhase::Recording { shown: true, .. } => !open,
            DictationPhase::Idle => open,
            _ => false,
        };
        if !apart {
            self.closes &= phase != DictationPhase::Idle;
            return None;
        }
        error!(
            "The microphone is {}, but {}",
            if open { "open" } else { "closed" },
            self.rules.whereabouts()
        );
        let binding_id = self.last_binding.clone();
        if std::mem::replace(&mut self.closes, open) {
            self.closes = false;
            return Some(Effect::Discard { binding_id });
        }
        let mut effects = Vec::new();
        self.rules.ends_by_itself(binding_id, &mut effects);
        effects.pop()
    }

    /// Carries `effect` out; what the run hears of it where it failed.
    fn carry_out(&mut self, effect: Effect) -> Option<Heard> {
        let runner = &mut self.runner;
        match effect {
            Effect::Start {
                binding_id,
                hotkey_string,
            } => {
                if !claim_start(runner, &mut self.reported, DictationPhase::Starting) {
                    return self.refuse(&binding_id);
                }
                self.holds_audio = self.rules.would_drop();
                runner.hold_back_server_audio(self.holds_audio);
                let started = runner.start(&binding_id, &hotkey_string);
                return self.started(started);
            }
            Effect::StartInstruction {
                binding_id,
                hotkey_string,
            } => {
                if !claim_start(runner, &mut self.reported, DictationPhase::Starting) {
                    return self.refuse(&binding_id);
                }
                self.holds_audio = self.rules.would_drop();
                runner.hold_back_server_audio(self.holds_audio);
                let started = runner.start_instruction(&binding_id, &hotkey_string);
                return self.started(started);
            }
            Effect::StartSecret {
                binding_id,
                hotkey_string,
            } => {
                let secret = DictationPhase::Recording {
                    locked: false,
                    shown: false,
                };
                if !claim_start(runner, &mut self.reported, secret) {
                    // Only a hold is told; a tap goes to the app in front.
                    self.refused = Some((hotkey_string, binding_id));
                    return Some(Heard::Failed);
                }
                if !runner.start_secret(&binding_id, &hotkey_string) {
                    return Some(Heard::Failed);
                }
            }
            Effect::Reveal { binding_id } => {
                announce(runner, &mut self.reported, DictationPhase::Starting);
                runner.hold_back_server_audio(false);
                if !runner.reveal(&binding_id) {
                    return Some(Heard::Failed);
                }
                runner.phase(RecordingPhase::Started);
            }
            Effect::Stop {
                binding_id,
                hotkey_string,
                end,
            } => {
                self.step = FlowStep::Transcribing;
                self.cancelled = false;
                runner.stop(&binding_id, &hotkey_string, &end);
                self.rules.is_of(runner.stopped_session());
                runner.phase(RecordingPhase::Stopped);
            }
            Effect::Discard { binding_id } => {
                let overlay_shows = runner.overlay_shows();
                runner.discard(&binding_id);
                runner.phase(RecordingPhase::Cancelled);
                runner.recording_cancelled();
                runner.held_too_short(&binding_id, overlay_shows);
            }
            Effect::DiscardSecret { binding_id } => runner.discard_secret(&binding_id),
            Effect::BeginInstruction {
                binding_id,
                instruction_id,
                pressed_at,
            } => {
                if !runner.begin_instruction(&binding_id, &instruction_id, pressed_at) {
                    return Some(Heard::NotCut);
                }
                let holds = self.in_a_recording_alone && self.rules.is_held();
                if let Some(keys) = self.rules.last_down().filter(|_| holds) {
                    runner.instruction_key_holds(&instruction_id);
                    self.instruction_key = Some((instruction_id, keys));
                }
            }
            Effect::TellStartHeld { binding_id } => runner.start_held(&binding_id),
            Effect::Cancel(cancelling) => {
                runner.cancel(&cancelling);
                self.cancelled |= cancelling.processing;
                if cancelling.told() {
                    runner.phase(RecordingPhase::Cancelled);
                }
                if cancelling.recording {
                    runner.recording_cancelled();
                }
            }
        }
        None
    }

    /// A start an update's install holds off: said, and heard as a press.
    fn refuse(&mut self, binding_id: &str) -> Option<Heard> {
        self.runner.start_held(binding_id);
        self.started(false)
    }

    fn started(&mut self, started: bool) -> Option<Heard> {
        self.runner.phase(match started {
            true => RecordingPhase::Started,
            false => RecordingPhase::StartFailed,
        });
        (!started).then_some(Heard::Failed)
    }

    /// The key held back whose start was held off turned out a hold: the
    /// person is told now; whatever else comes of it forgets it.
    fn tell_refused(&mut self, heard: &Heard) {
        let Heard::Key { keys, what } = heard else {
            return;
        };
        if let Some((refused, binding_id)) = self.refused.take() {
            if *what == What::Held && crate::key_sides::same_press(&refused, keys) {
                self.runner.start_held(&binding_id);
            }
        }
    }

    /// What follows from where the run is now, told once per change.
    fn settle(&mut self, why: CircleChange) {
        let binding_id = self.rules.binding_id();
        if !binding_id.is_empty() {
            self.last_binding = binding_id;
        }
        let phase = self.phase();
        let locked = phase.locked();
        if locked && !self.locked {
            self.runner.phase(RecordingPhase::Locked);
            if let Some(binding_id) = self.rules.tapped_binding() {
                self.runner.tapped(&binding_id);
            }
        }
        self.locked = locked;
        // Over with the recording, though its key is down still.
        let records = matches!(phase, DictationPhase::Recording { .. });
        let holds = |keys: &String| records && self.rules.is_down(keys) && self.rules.is_held();
        let let_go = |(_, keys): &mut (String, String)| !holds(keys);
        if self.instruction_key.take_if(let_go).is_some() {
            self.runner.instruction_key_let_go();
        }
        if self.holds_audio && !self.rules.would_drop() {
            self.holds_audio = false;
            if self.rules.records() {
                self.runner.server_audio_may_go();
            }
        }
        self.reported.keep_rules(&self.rules);
        self.publish_standing(why);
        announce(&mut self.runner, &mut self.reported, phase);
        let followed = self.rules.followed();
        if followed != self.followed {
            self.followed = followed.clone();
            self.runner.workflow_followed(followed);
        }
        self.publish_offer(false);
    }

    pub(in super::super) fn phase(&self) -> DictationPhase {
        match self.rules.phase() {
            DictationPhase::Processing { .. } => DictationPhase::Processing {
                step: self.step,
                cancelled: self.cancelled,
            },
            DictationPhase::Idle if self.rules.orders.puts_in() => DictationPhase::Inserting,
            phase => phase,
        }
    }

    fn publish_standing(&mut self, why: CircleChange) {
        let (circles, held) = self.rules.stands();
        // What is registered is for the next key.
        let mut keys = self.met_by_the_next_key().needs();
        if let Some(keys) = keys.as_mut().filter(|_| self.opens) {
            keys.now = keys.now.clone().without_others();
        }
        let before = self.standing.why;
        let mut standing = Standing::now(circles, held, before).with_keys(keys);
        if standing != self.standing {
            if !standing.same_circles(&self.standing) {
                standing.why = Some(why);
            }
            self.standing = standing;
            self.runner.stands(&self.standing);
        }
    }

    /// The run as the next key meets it: another workflow whose keys apply is
    /// taken up only with that key while something is recorded.
    fn met_by_the_next_key(&self) -> Cow<'_, ByRules> {
        match &self.ahead {
            Some((kept, layer)) if self.rules.records() => {
                let mut ahead = self.rules.clone();
                ahead.follows(kept.as_ref(), layer.as_deref(), self.now);
                Cow::Owned(ahead)
            }
            _ => Cow::Borrowed(&self.rules),
        }
    }

    /// "Insert" is offered while no key ends the recording with its text.
    fn publish_offer(&mut self, before: bool) {
        let ends = |control: &mut Self| {
            let keys_heard = control.runner.keys_are_heard();
            control.met_by_the_next_key().ends_by_a_key(keys_heard)
        };
        let offers = self.rules.is_on_purpose() && !ends(self);
        if offers == self.offer.is_some() {
            return;
        }
        self.offer = offers.then(|| {
            self.last_offer = self.last_offer.wrapping_add(1);
            self.last_offer
        });
        let binding_id = self.rules.binding_id();
        self.runner.insert_offered(self.offer, &binding_id, before);
    }

    /// After a panic the take it was about is dropped and the run begins
    /// anew ([`recover_after_panic`]).
    pub(in super::super) fn recover(&mut self) {
        error!("Transcription coordinator: a step panicked; its take is dropped");
        let binding_id = self.rules.binding_id();
        let recorded = self.rules.phase() != DictationPhase::Idle && !binding_id.is_empty();
        self.rules = self.rules.anew();
        self.locked = false;
        self.holds_audio = false;
        self.opens = false;
        self.instruction_key = None;
        self.refused = None;
        self.cancelled = false;
        let cleaned = catch_unwind(AssertUnwindSafe(|| {
            if recorded {
                self.runner.discard(&binding_id);
            }
            self.runner.phase(RecordingPhase::Cancelled);
            self.runner.recording_cancelled();
            self.runner.panicked();
            self.settle(CircleChange::Dictation);
        }));
        if cleaned.is_err() {
            warn!("Transcription coordinator: dropping the take after a panic panicked too");
            self.reported.forget();
        }
    }
}

/// Whether carrying `effect` out begins a recording that shows, for which a
/// microphone opens or a model is looked for.
fn begins(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::Start { .. } | Effect::StartInstruction { .. } | Effect::Reveal { .. }
    )
}

/// Whether the workflow whose keys apply is asked for with `command`.
fn at_an_edge(command: &Command) -> bool {
    matches!(
        command,
        Command::Input(_)
            | Command::TapThrough { .. }
            | Command::EndKey { .. }
            | Command::InstructionKey { .. }
            | Command::ToRest
            | Command::WorkflowChanged
    )
}

#[cfg(test)]
#[path = "control_tests.rs"]
mod tests;
