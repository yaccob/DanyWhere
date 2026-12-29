//! The run by the rules beside the coordinator, which decides: both hear
//! the same, and what each has carried out is held against the other's. It
//! changes nothing of a dictation: it carries nothing out, no wait of the
//! coordinator's thread depends on it, and a panic of its own ends only it.
//!
//! The coordinator's thread says before each step what it takes
//! ([`Beside::hears`]), during it the workflow whose keys apply
//! ([`Beside::offered`]) and each effect ([`Beside::saw`]), and afterwards
//! the phase it is in ([`Beside::compare`]). The two may come to the same
//! thing a little apart (a release waits out its grace), so an effect of one
//! waits [`PATIENCE`] for the other's. What then has none is a deviation: a
//! line in the log, with the names of effects and bindings, never a key
//! pressed as such, let alone a text. From there on nothing is compared
//! until the coordinator is idle; there the run begins anew.

use log::warn;

use super::*;

/// One step of the coordinator thread, with the run by the rules beside it.
pub(in super::super) fn handle_step(
    runner: &mut impl EffectRunner,
    state: &mut CoordinatorState,
    reported: &mut Reported,
    step: Step,
) {
    reported.beside.hears(&step);
    take_step(runner, state, reported, step);
    reported.beside.compare(state.phase());
}

/// How long an effect of one side waits for the other's: longer than a
/// release's grace.
const PATIENCE: Duration = Duration::from_millis(120);

/// One effect, in the words both sides share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in super::super) enum Told {
    Start(String),
    StartInstruction(String),
    /// A key held back went down: it may be one typed, so no word of it.
    Secret,
    Reveal,
    Discard,
    Instruction(String),
    Stop(EndChoice),
    Cancel(Cancelling),
}

impl Told {
    fn of(effect: &Effect) -> Option<Self> {
        Some(match effect {
            Effect::Start { binding_id, .. } => Self::Start(binding_id.clone()),
            Effect::StartInstruction { binding_id, .. } => {
                Self::StartInstruction(binding_id.clone())
            }
            Effect::StartSecret { .. } => Self::Secret,
            Effect::Reveal { .. } => Self::Reveal,
            Effect::Discard { .. } | Effect::DiscardSecret { .. } => Self::Discard,
            Effect::BeginInstruction { instruction_id, .. } => {
                Self::Instruction(instruction_id.clone())
            }
            Effect::Stop { end, .. } => Self::Stop(end.clone()),
            Effect::Cancel(cancelling) => Self::Cancel(*cancelling),
            Effect::TellStartHeld { .. } => return None,
        })
    }

    fn starts(&self) -> bool {
        matches!(
            self,
            Self::Start(_) | Self::StartInstruction(_) | Self::Secret
        )
    }
}

/// What one side carried out and the other hasn't yet.
type Ahead = Vec<(Told, Instant)>;

/// The run beside the coordinator and what was found.
#[derive(Debug, Clone, Default)]
pub(in super::super) struct Beside {
    /// It reckons along.
    pub(in super::super) on: bool,
    rules: ByRules,
    /// What the step under way is about, and when.
    heard: Option<(Heard, Instant)>,
    /// The workflow its edge finds, with its layer, and when.
    applies: Option<(Arc<Kept>, Option<String>, Instant)>,
    /// The dictation the coordinator ended was worked through before the
    /// rules came to that end: said to them after it.
    worked_early: bool,
    /// The keys that came as a shortcut of a recording alone, which is
    /// unregistered with it: nobody reports their release then.
    only_in_a_recording: Vec<String>,
    old: Ahead,
    new: Ahead,
    /// They differed; nothing is compared until the coordinator is idle.
    apart: bool,
    /// The last secret start's key is not known to be a hold.
    maybe_typed: bool,
    /// Since when the phase of the one isn't the other's.
    phases_apart: Option<Instant>,
    /// How often they differed.
    pub(in super::super) differed: u32,
    /// Of these, at a key that may have been typed: said with the next one.
    unsaid: u32,
    /// The last one is to be written out.
    to_say: bool,
    /// The last deviation, for a test to show.
    pub(in super::super) last: Option<String>,
    /// How many effects both came to.
    pub(in super::super) alike: u32,
    /// The moment it is, where a test has a clock of its own.
    #[cfg(test)]
    pub(in super::super) clock: Option<Instant>,
}

impl Beside {
    pub(in super::super) fn new(on: bool) -> Self {
        Self {
            on,
            ..Self::default()
        }
    }

    /// The moment it is.
    pub(in super::super) fn now(&self) -> Instant {
        #[cfg(test)]
        if let Some(clock) = self.clock {
            return clock;
        }
        Instant::now()
    }

    /// Before the coordinator takes `step`: what that says.
    pub(in super::super) fn hears(&mut self, step: &Step) {
        if !self.on {
            return;
        }
        let (heard, at) = match step {
            Step::Command(command) => Heard::of(command),
            _ => (Heard::Nothing, None),
        };
        if let Step::Command(
            Command::EndKey {
                key, is_pressed, ..
            }
            | Command::InstructionKey {
                key, is_pressed, ..
            },
        ) = step
        {
            self.only_in_a_recording.retain(|known| known != key);
            if *is_pressed {
                self.only_in_a_recording.push(key.clone());
            }
        }
        self.heard = Some((heard, at.unwrap_or_else(|| self.now())));
    }

    /// The workflow the keys mean, as this step's edge finds it: taken up
    /// after the step ([`Self::compare`]), so that no start waits for it.
    pub(in super::super) fn offered(&mut self, kept: Option<&Arc<Kept>>, layer: Option<&str>) {
        if self.on {
            let at = self.heard.as_ref().map(|(_, at)| *at);
            let at = at.unwrap_or_else(|| self.now());
            self.applies = kept.map(|kept| (kept.clone(), layer.map(str::to_string), at));
        }
    }

    /// Whether a start waits: which app is in front as it begins matters.
    pub(in super::super) fn waits(&self) -> bool {
        self.on && self.rules.waits()
    }

    /// This press may be the way out of the recording (`key_lock`).
    pub(in super::super) fn may_leave(&mut self, may: bool) {
        if self.on {
            self.rules.may_leave(may);
        }
    }

    /// The coordinator carries `effect` out.
    pub(in super::super) fn saw(&mut self, effect: &Effect) {
        if self.on && !self.apart {
            let at = self.heard.as_ref().map(|(_, at)| *at);
            let at = at.unwrap_or_else(|| self.now());
            self.old.extend(Told::of(effect).map(|told| (told, at)));
        }
    }

    /// After the step, in `phase`: the run takes what the coordinator took,
    /// and the two are held against each other.
    pub(in super::super) fn compare(&mut self, phase: DictationPhase) {
        if !self.on {
            return;
        }
        let Some((heard, at)) = self.heard.take() else {
            return;
        };
        self.guarded(|beside| {
            if let Some((kept, layer, at)) = beside.applies.take() {
                let effects = beside.rules.follows(Some(&kept), layer.as_deref(), at);
                beside.carries_out(effects, at);
            }
            beside.take(heard, at, phase);
        });
    }

    /// Runs `what`, whose panic ends the run beside the coordinator and
    /// nothing else; none of its lines goes to the log.
    fn guarded(&mut self, what: impl FnOnce(&mut Self)) {
        let mut taken = std::mem::take(self);
        let done = crate::tapped_key_log::without_lines(|| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                what(&mut taken);
                taken
            }))
        });
        match done {
            Ok(taken) => *self = taken,
            Err(_) => warn!("The run by the rules panicked; it reckons along no more"),
        }
        self.say();
    }

    fn take(&mut self, heard: Heard, at: Instant, phase: DictationPhase) {
        self.tells(heard, at);
        // Whether the microphone opened is no decision of the coordinator's.
        let records = matches!(phase, DictationPhase::Recording { .. });
        let started = self.old.last().is_some_and(|(told, _)| told.starts());
        if started && !records {
            self.tells(Heard::Failed, at);
        }
        if !records {
            for keys in std::mem::take(&mut self.only_in_a_recording) {
                let what = What::Up;
                self.tells(Heard::Key { keys, what }, at);
            }
        }
        self.settle(at, phase);
    }

    fn tells(&mut self, heard: Heard, at: Instant) {
        let ended = |(told, _): &(Told, Instant)| matches!(told, Told::Stop(_));
        if matches!(heard, Heard::Worked(_)) && self.old.iter().any(ended) {
            self.worked_early = true;
            return;
        }
        let mut effects = self.rules.hears(heard, at);
        let stops = |effect: &Effect| matches!(effect, Effect::Stop { .. });
        if self.worked_early && effects.iter().any(stops) {
            self.worked_early = false;
            effects.extend(self.rules.hears(Heard::Worked(None), at));
        }
        self.carries_out(effects, at);
    }

    fn carries_out(&mut self, effects: Vec<Effect>, at: Instant) {
        if !self.apart {
            let told = effects.iter().filter_map(Told::of);
            self.new.extend(told.map(|told| (told, at)));
        }
    }

    /// Takes off what both came to; what one came to alone is a deviation.
    fn settle(&mut self, at: Instant, phase: DictationPhase) {
        without_reveal_before_stop(&mut self.old);
        without_reveal_before_stop(&mut self.new);
        while let ([(old, _), ..], [(new, _), ..]) = (&self.old[..], &self.new[..]) {
            if old != new {
                break;
            }
            self.maybe_typed = *old == Told::Secret || (self.maybe_typed && *old == Told::Discard);
            self.old.remove(0);
            self.new.remove(0);
            self.alike += 1;
        }
        let both = !self.old.is_empty() && !self.new.is_empty();
        let mut ahead = self.old.first().into_iter().chain(self.new.first());
        let late = ahead.any(|(_, since)| at.saturating_duration_since(*since) > PATIENCE);
        if both || late {
            self.differs();
        }
        if !both && !late {
            self.hold_phases(at, phase);
        }
        if self.apart && phase == DictationPhase::Idle {
            self.begin_anew();
        }
    }

    /// Holds what shows against what would by the rules, once both came to
    /// the same effects and a change of the one had time to come to the other.
    fn hold_phases(&mut self, at: Instant, phase: DictationPhase) {
        let same = shown(phase) == shown(self.rules.phase());
        if self.apart || same {
            self.phases_apart = None;
            return;
        }
        let since = *self.phases_apart.get_or_insert(at);
        if at.saturating_duration_since(since) > PATIENCE {
            self.phases_apart = None;
            self.differs();
            let rules = self.rules.phase();
            self.last = Some(format!(
                "the coordinator shows {phase:?}, the rules {rules:?} ({})",
                self.rules.whereabouts()
            ));
        }
    }

    fn differs(&mut self) {
        let told = |ahead: &Ahead| ahead.iter().map(|(told, _)| told.clone()).collect();
        let (old, new): (Vec<Told>, Vec<Told>) = (told(&self.old), told(&self.new));
        let typed = |told: &Vec<Told>| told.contains(&Told::Secret);
        self.differed += 1;
        let typed = self.maybe_typed || typed(&old) || typed(&new);
        self.to_say = !typed;
        self.unsaid += u32::from(typed);
        self.last = Some(format!(
            "the coordinator {old:?}, the rules {new:?} ({})",
            self.rules.whereabouts()
        ));
        self.old.clear();
        self.new.clear();
        self.apart = true;
    }

    /// Writes a new deviation to the log: at a key that may have been typed
    /// only how many there were, with the next one that wasn't.
    fn say(&mut self) {
        if !std::mem::take(&mut self.to_say) {
            return;
        }
        let last = self.last.as_deref().unwrap_or_default();
        let unsaid = std::mem::take(&mut self.unsaid);
        info!("By the rules it would have gone otherwise: {last}; {unsaid} unsaid before");
    }

    /// The run at rest again, in the workflow whose keys apply.
    fn begin_anew(&mut self) {
        self.rules = self.rules.anew();
        self.apart = false;
        self.worked_early = false;
        self.maybe_typed = false;
    }
}

/// What a person sees of `phase`; how far the processing is only the
/// coordinator is told, and a text that is put in shows as nothing here.
fn shown(phase: DictationPhase) -> DictationPhase {
    match phase {
        DictationPhase::Processing { .. } => DictationPhase::Processing {
            step: FlowStep::Transcribing,
            cancelled: false,
        },
        DictationPhase::Inserting => DictationPhase::Idle,
        phase => phase,
    }
}

/// A recording that is ended while nothing shows is shown first by the
/// rules; the coordinator's end does both (`coordinator_effects`).
fn without_reveal_before_stop(ahead: &mut Ahead) {
    let stop = |told: &Told| matches!(told, Told::Stop(_));
    while let Some(at) = ahead
        .windows(2)
        .position(|two| two[0].0 == Told::Reveal && stop(&two[1].0))
    {
        ahead.remove(at);
    }
}
