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
    /// The release of a key held back whose recording another key's press went on
    /// with: nobody tells when it comes, so it counts once that is over.
    up_after_it: Option<Heard>,
    /// The binding of the last recording.
    last_binding: String,
    /// The microphone was found open at rest and is being closed.
    closes: bool,
    /// The workflow whose keys apply since no key moved: the run takes it up
    /// at the next key's edge, but what is offered goes by it.
    ahead: Option<(Option<Arc<Kept>>, Option<String>)>,
    now: Instant,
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
            up_after_it: None,
            last_binding: String::new(),
            closes: false,
            ahead: None,
            now: Instant::now(),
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
                TapThroughPhase::Tapped if self.rules.key_holds() => {
                    self.up_after_it = Some(Heard::of(&command).0);
                    return;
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
                let (new, layer) = (kept.as_ref(), layer.as_deref());
                let before = self.rules.replaced_by(new, layer);
                let is_followed = before.is_some_and(|before| self.runner.is_followed(before));
                let effects = self.rules.follows(new, layer, is_followed, at);
                // Worked out before its keys are registered, not as the first
                // of them starts a recording.
                kept.iter().filter(|kept| kept.runs).for_each(|kept| {
                    kept.heard_by_state();
                });
                self.carries_out(effects, at, CircleChange::Dictation);
            }
        }
        // A start that waits is of the profile whose keys apply as it begins.
        if matches!(heard, Heard::Worked(_)) && self.rules.waits() {
            if let Some((kept, layer)) = self.ahead.clone() {
                let effects = (self.rules).follows(kept.as_ref(), layer.as_deref(), false, at);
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
            _ => {}
        }
        let shows = self.hears(heard, at, Some(&command));
        if shows {
            crate::tapped_key_log::write_out();
        } else if typed && !self.rules.records() {
            crate::tapped_key_log::forget();
        }
    }

    /// The run hears `heard`; what that carries out is carried out, and what
    /// changed is told. Whether something began to show.
    fn hears(&mut self, heard: Heard, at: Instant, command: Option<&Command>) -> bool {
        self.tell_refused(&heard);
        let to_rest = matches!(heard, Heard::ToRest);
        let recorded = self.rules.records();
        let effects = self.rules.hears(heard, at);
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
        if let Some(up) = self.up_after_it.take_if(|_| !self.rules.records()) {
            self.hears(up, at, None);
        }
        shows
    }

    /// Carries `effects` out, and what follows where one fails; whether
    /// something began to show.
    fn carries_out(&mut self, effects: Vec<Effect>, at: Instant, why: CircleChange) -> bool {
        let mut effects: VecDeque<Effect> = effects.into();
        let mut shows = false;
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
        shows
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
            Effect::PressKeys { keys } => runner.press_keys(keys),
            Effect::Reveal { binding_id } => {
                announce(runner, &mut self.reported, DictationPhase::Starting);
                runner.hold_back_server_audio(false);
                if !runner.reveal(&binding_id) {
                    return Some(Heard::Failed);
                }
                return self.started(true);
            }
            Effect::Stop {
                binding_id,
                hotkey_string,
                kept,
                end,
                exit,
            } => {
                crate::tapped_key_log::write_out();
                self.step = FlowStep::Transcribing;
                self.cancelled = false;
                if let Some((followed, exit)) = exit {
                    let drops = followed.kept.drops_typed(&exit);
                    if let Some((since, until)) = kept.unappended().filter(|_| drops) {
                        runner.drop_typed(since, until);
                    }
                    runner.ended_through(followed, exit);
                }
                runner.keep_keys(kept);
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
            Effect::DiscardSecret { binding_id } => {
                runner.discard_secret(&binding_id);
                // What follows is of the key that made it a tap.
                crate::tapped_key_log::begin();
            }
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
        if started {
            let since = self.rules.orders.typed_since().unwrap_or(self.now);
            let since = self.rules.holds_typed().then_some(since);
            self.runner.holds_typed(since);
        }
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
        // That another key was a tap may come after this one's press.
        let of_it = |one: &mut (String, String)| crate::key_sides::same_press(&one.0, keys);
        if let Some((_, binding_id)) = self.refused.take_if(of_it) {
            if *what == What::Held {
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

    /// The offer of "Insert" that stands.
    #[cfg(test)]
    pub(in super::super) fn offers(&self) -> Option<u32> {
        self.offer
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
        let keys = self.met_by_the_next_key().needs();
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
                ahead.follows(kept.as_ref(), layer.as_deref(), false, self.now);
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
