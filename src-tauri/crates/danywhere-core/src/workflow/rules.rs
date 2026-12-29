//! The rules of a workflow, as `workflow-rules.json` beside this file has
//! them: what each event needs and changes, what each action needs and
//! changes, and when a workflow is at rest. Whoever has to know what can
//! happen in a state asks here ([`rules`]); no rule stands in the code, so a
//! person changes one in the file.
//!
//! A rule names variables (a key, the recording, what the steps of an exit
//! have in hand) with the values it needs and the ones it sets; one it
//! doesn't name may have any value, and stays as it is.

use std::sync::OnceLock;

use serde::Deserialize;

use super::model::{Action, Exit, On, Step, REST};

/// Of a key: up, down, or down for longer than the hold time.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub(super) enum KeyIs {
    Up,
    Down,
    Held,
}

/// Of a state: what is being recorded.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub(super) enum Recording {
    None,
    Secret,
    Text,
    Instruction,
}

/// Of an exit: what its steps have in hand.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub(super) enum Work {
    Nothing,
    SpokenText,
    SpokenInstruction,
    Text,
    TextWithInstruction,
    Checked,
    Processed,
    Done,
    AwaitsInstruction,
    Dropped,
}

/// Of an exit: whether it put its text into History.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub(super) enum Saved {
    No,
    Yes,
}

/// Of an exit: where it put its text.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub(super) enum Delivered {
    No,
    Inserted,
    Clipboard,
}

/// The variables the rules speak of, each with its value now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Now {
    /// The key an event moves.
    pub key: KeyIs,
    pub recording: Recording,
    pub work: Work,
    pub saved: Saved,
    pub delivered: Delivered,
}

impl Now {
    /// As every exit begins where `recording` runs.
    pub fn with(recording: Recording) -> Self {
        Self {
            key: KeyIs::Up,
            recording,
            work: Work::Nothing,
            saved: Saved::No,
            delivered: Delivered::No,
        }
    }
}

/// The values a rule needs; a variable it doesn't name may have any.
#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Needs {
    key: Option<Vec<KeyIs>>,
    recording: Option<Vec<Recording>>,
    work: Option<Vec<Work>>,
    saved: Option<Vec<Saved>>,
    delivered: Option<Vec<Delivered>>,
}

impl Needs {
    fn met(&self, now: &Now) -> bool {
        fn among<T: PartialEq>(some: &Option<Vec<T>>, value: &T) -> bool {
            some.as_ref().is_none_or(|some| some.contains(value))
        }
        among(&self.key, &now.key)
            && among(&self.recording, &now.recording)
            && among(&self.work, &now.work)
            && among(&self.saved, &now.saved)
            && among(&self.delivered, &now.delivered)
    }
}

/// The values a rule sets; a variable it doesn't name stays as it is.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Changes {
    key: Option<KeyIs>,
    recording: Option<Recording>,
    work: Option<Work>,
    saved: Option<Saved>,
    delivered: Option<Delivered>,
}

impl Changes {
    fn of(&self, now: &Now) -> Now {
        Now {
            key: self.key.unwrap_or(now.key),
            recording: self.recording.unwrap_or(now.recording),
            work: self.work.unwrap_or(now.work),
            saved: self.saved.unwrap_or(now.saved),
            delivered: self.delivered.unwrap_or(now.delivered),
        }
    }
}

#[derive(Deserialize)]
struct EventRule {
    id: String,
    needs: Needs,
    changes: Changes,
    /// [`Leads::App`]: the key is the app's in front.
    to: Option<Leads>,
    /// But not in these cases.
    #[serde(default)]
    unless: Vec<Unless>,
}

/// Where a key a state ignores doesn't reach the app in front.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Unless {
    /// In a state in which nothing is recorded.
    StateWithoutRecording,
    /// Where that very combination does something in another state, or one
    /// without a recording ignores it, which takes it from the app too.
    TakenInAnotherState,
}

/// Where an event leads for which a state has no exit.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Leads {
    /// The state stays; the key is the app's in front.
    App,
    /// The state stays.
    Same,
    /// The last state in which nothing was recorded and no key was down.
    Origin,
    Rest,
    /// Another workflow's own state, and its counterpart of a recording's:
    /// whoever changes the workflow asks for them.
    Own,
    Counterpart,
}

/// Which keys a rule speaks of, where it isn't the one that moves.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Whose {
    EveryKey,
    /// The one whose exit began the recording that runs.
    KeyOfTheRecording,
    /// Those that weren't down where the recording began.
    KeysSinceTheOrigin,
}

/// What follows an event for which a state had no exit.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Then {
    /// It counts once more where it led.
    TheEventAgain,
}

/// What an event does in a state without an exit for it.
#[derive(Deserialize)]
pub(super) struct Unanswered {
    event: String,
    #[serde(default)]
    needs: Needs,
    /// It holds only for an event of this key.
    only: Option<Whose>,
    pub to: Leads,
    changes: Changes,
    /// The keys `changes` moves; the event's own where it names none.
    pub of: Option<Whose>,
    pub then: Option<Then>,
    /// What of the app goes with it (`at_work`: the last dictation).
    #[serde(default)]
    drops: Vec<String>,
}

impl Unanswered {
    /// What is recorded after it where `recording` ran.
    pub fn recorded(&self, recording: Recording) -> Recording {
        self.changes.recording.unwrap_or(recording)
    }

    /// What it makes of the keys it moves, where it moves any.
    pub fn key(&self) -> Option<KeyIs> {
        self.changes.key
    }

    pub fn drops_the_work(&self) -> bool {
        self.drops.iter().any(|dropped| dropped == "at_work")
    }
}

/// Which events count in a state that only waits for releases as if its keys
/// were up already.
#[derive(Deserialize)]
struct Deferred {
    events: Vec<String>,
    #[serde(rename = "in")]
    within: DeferredIn,
    at_most_ms: u64,
}

#[derive(Deserialize)]
struct DeferredIn {
    recording: Vec<Recording>,
}

/// The events a state only waits for: none of its keys down, it is over.
#[derive(Deserialize)]
struct Over {
    exits: Vec<String>,
}

#[derive(Deserialize)]
struct EffectRule {
    id: String,
    cases: Vec<Case>,
    /// The step stands only in an exit that has one of these too.
    #[cfg(test)]
    #[serde(default)]
    beside: Vec<String>,
    /// The step stands only right after one of these.
    #[cfg(test)]
    #[serde(default)]
    right_after: Vec<String>,
    /// The step stands only in an exit without these.
    #[cfg(test)]
    #[serde(default)]
    never_with: Vec<String>,
    /// The step is no action where one of these follows it in its exit.
    #[serde(default)]
    left_out_before: Vec<String>,
}

#[derive(Deserialize)]
struct Case {
    needs: Needs,
    changes: Changes,
    /// The name the files of workflows have for the step in this case,
    /// where it isn't the rule's.
    stored_as: Option<String>,
}

/// A rule of the keys; most say it in words alone.
#[derive(Deserialize)]
struct KeyRule {
    lost_release: Option<LostRelease>,
    cut_with: Option<CutWith>,
}

/// With which modifiers more than its exit names the key counts that goes on
/// from a recording that shows to its instruction.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum CutWith {
    /// Those of any key that holds a recording, down before or pressed anew.
    ModifiersOfAHoldingKey,
    /// Those still down from an earlier combination, as for any other key.
    ModifiersStillDown,
}

/// What a press of a key that is down means where whoever reports the keys
/// knows that it is no repeat.
#[derive(Deserialize)]
struct LostRelease {
    #[serde(rename = "where")]
    within: Needs,
    then: Lost,
    otherwise: Lost,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Lost {
    /// The key counts as still held, and the press is no event.
    StillHeld,
    /// The release comes first, then the press.
    ReleaseFirst,
}

/// What an exit may end with: one of `any`.
#[cfg(test)]
#[derive(Deserialize)]
struct ExitEnd {
    /// Only after these events; empty: after every one.
    #[serde(default)]
    on: Vec<String>,
    any: Vec<Needs>,
}

#[derive(Deserialize)]
struct Rest {
    needs: Needs,
}

/// The rules, as the file has them. What it says in words alone ("always",
/// "keys", "outside") is for people, and what it says of the last dictation
/// ("queue", "guards") for whoever carries the actions out.
#[derive(Deserialize)]
pub(super) struct Rules {
    events: Vec<EventRule>,
    unanswered: Vec<Unanswered>,
    effects: Vec<EffectRule>,
    #[cfg(test)]
    exit_ends: Vec<ExitEnd>,
    rest: Rest,
    keys: Vec<KeyRule>,
    deferred: Deferred,
    over: Over,
}

/// The rules of `workflow-rules.json`, read once.
pub(super) fn rules() -> &'static Rules {
    static RULES: OnceLock<Rules> = OnceLock::new();
    RULES.get_or_init(|| {
        serde_json::from_str(include_str!("workflow-rules.json"))
            .expect("the file is part of the program, and a test reads it")
    })
}

/// The name the file has for the event `on`, whose files of workflows call
/// the hold time "time"; none for one this version doesn't know.
pub(super) fn event_id(on: &On) -> &str {
    match on {
        On::Time => "hold",
        on => on.name(),
    }
}

/// Whether a run at `state` comes to one that doesn't only wait for keys that
/// are up, by the exits it adds to `by`; `waits` gives the exits of one that
/// does, and `seen` are those it came through.
fn leads_out<'e>(
    state: u32,
    waits: &dyn Fn(u32) -> Option<Vec<&'e Exit>>,
    seen: &mut Vec<u32>,
    by: &mut Vec<&'e Exit>,
) -> bool {
    let Some(exits) = waits(state) else {
        return true;
    };
    if seen.contains(&state) {
        return false;
    }
    seen.push(state);
    exits.into_iter().any(|exit| {
        by.push(exit);
        let out = leads_out(exit.to, waits, seen, by);
        if !out {
            by.pop();
        }
        out
    })
}

impl Rules {
    /// The key an exit's event moves, after it; `None` where the event can't
    /// happen to a key that is `key`.
    pub fn after(&self, on: &On, key: KeyIs) -> Option<KeyIs> {
        let id = event_id(on);
        let now = Now {
            key,
            ..Now::with(Recording::None)
        };
        let rule = self.events.iter().find(|rule| rule.id == id)?;
        rule.needs.met(&now).then(|| rule.changes.of(&now).key)
    }

    /// The key a press takes by `exit`, after it.
    pub fn pressed(&self, exit: &Exit) -> KeyIs {
        let rule = self.press_by(exit);
        rule.and_then(|rule| rule.changes.key).unwrap_or(KeyIs::Up)
    }

    /// With which modifiers more the key counts that cuts a recording.
    pub fn cut_with(&self) -> CutWith {
        let found = self.keys.iter().find_map(|rule| rule.cut_with);
        found.unwrap_or(CutWith::ModifiersStillDown)
    }

    /// Whether `exit` says that its state ignores the key.
    pub fn ignores(&self, exit: &Exit) -> bool {
        exit.to == exit.from && exit.steps.is_empty()
    }

    /// Whether a press by `exit` belongs to the app in front all the same,
    /// where `is` says which cases there are.
    pub fn hands_on(&self, exit: &Exit, is: impl Fn(Unless) -> bool) -> bool {
        let rule = self.press_by(exit);
        rule.is_some_and(|rule| {
            rule.to == Some(Leads::App) && !rule.unless.iter().any(|case| is(*case))
        })
    }

    /// The rule for a press by `exit`: one without steps that leads back to
    /// its own state says that the state ignores the key.
    fn press_by(&self, exit: &Exit) -> Option<&EventRule> {
        let id = if self.ignores(exit) {
            "ignore"
        } else {
            "press"
        };
        self.events.iter().find(|rule| rule.id == id)
    }

    /// Whether the event `id`, which no key moves, can happen where
    /// `recording` runs, and what it makes of every key before its exit.
    pub fn happens(&self, id: &str, recording: Recording) -> Option<Option<KeyIs>> {
        let rule = self.events.iter().find(|rule| rule.id == id)?;
        let can = rule.needs.met(&Now::with(recording));
        can.then_some(rule.changes.key)
    }

    /// What the event `id` does where `recording` runs in a state without
    /// an exit for it; `began_it`: its key is the one that began the
    /// recording.
    pub fn unanswered(
        &self,
        id: &str,
        recording: Recording,
        began_it: bool,
    ) -> Option<&Unanswered> {
        let now = Now::with(recording);
        let of_it = |row: &&Unanswered| match row.only {
            Some(Whose::KeyOfTheRecording) => began_it,
            _ => true,
        };
        let mut rows = self.unanswered.iter();
        rows.find(|row| row.event == id && row.needs.met(&now) && of_it(row))
    }

    /// Whether the event `on`, for which a state that records `recording`
    /// has no exit, counts where the releases of the keys down lead. The
    /// other exits of the state don't matter: one more or fewer changes
    /// nothing for a key that isn't its own. A time to wait for the releases
    /// (`at_most_ms`) isn't built.
    pub fn defers(&self, on: &On, recording: Recording) -> bool {
        let deferred = &self.deferred;
        deferred.at_most_ms == 0
            && deferred.events.iter().any(|event| event == event_id(on))
            && deferred.within.recording.contains(&recording)
    }

    /// The exits a run takes by itself that comes to `state`, in their order:
    /// those of the waits that are over there. `exits_of` gives the exits of a
    /// state as the file has them, `is_down` says whether the key one waits for
    /// is down. The one answer for the run and for the checks.
    pub fn over<'e>(
        &self,
        state: u32,
        exits_of: impl Fn(u32) -> Vec<&'e Exit>,
        is_down: impl Fn(&Exit) -> bool,
    ) -> Vec<&'e Exit> {
        let waits = |state: u32| {
            let exits = exits_of(state);
            let up = !exits.iter().any(|exit| is_down(exit));
            (state != REST && up && self.only_waits(&exits)).then_some(exits)
        };
        let mut by = Vec::new();
        leads_out(state, &waits, &mut Vec::new(), &mut by);
        by
    }

    /// Whether a state with these exits only waits until their keys are up:
    /// one that is up already keeps nobody waiting there.
    pub fn only_waits(&self, exits: &[&Exit]) -> bool {
        let waits = |exit: &&Exit| {
            let mut only = self.over.exits.iter();
            exit.steps.is_empty() && only.any(|only| only == event_id(&exit.on))
        };
        !exits.is_empty() && exits.iter().all(waits)
    }

    /// Whether a workflow at rest can have a key that is `key`, while
    /// nothing is recorded.
    pub fn at_rest(&self, key: KeyIs) -> bool {
        self.rest.needs.met(&Now {
            key,
            ..Now::with(Recording::None)
        })
    }

    /// What `action` does where the steps before it left `now`; `None`
    /// where it lacks what it needs, or isn't known.
    pub fn step(&self, action: &Action, now: &Now) -> Option<Now> {
        let mut cases = self.cases(action);
        let case = cases.find(|case| case.needs.met(now))?;
        Some(case.changes.of(now))
    }

    /// What is recorded after `steps` where `recording` ran before; a step
    /// that lacks what it needs changes nothing.
    pub fn recorded_after(&self, steps: &[Step], recording: Recording) -> Recording {
        let after = steps.iter().fold(Now::with(recording), |now, step| {
            self.step(&step.action, &now).unwrap_or(now)
        });
        after.recording
    }

    /// Whether `step` is no action, as the steps after it, `rest`, say.
    pub fn left_out(&self, step: &Step, rest: &[Step]) -> bool {
        let mut rules = self.effects.iter();
        let rule = rules.find(|rule| rule.id == step.action.name());
        rule.is_some_and(|rule| {
            let mut before = rule.left_out_before.iter();
            before.any(|before| rest.iter().any(|step| step.action.name() == before))
        })
    }

    /// What a key whose release was lost counts as at its next press, where
    /// `recording` runs.
    pub fn lost_release(&self, recording: Recording) -> Lost {
        let mut rules = self
            .keys
            .iter()
            .filter_map(|rule| rule.lost_release.as_ref());
        rules.next().map_or(Lost::ReleaseFirst, |rule| {
            if rule.within.met(&Now::with(recording)) {
                rule.then
            } else {
                rule.otherwise
            }
        })
    }

    /// What `action` makes of the key it names, where it moves one.
    pub fn moves_its_key(&self, action: &Action) -> Option<KeyIs> {
        self.cases(action).find_map(|case| case.changes.key)
    }

    /// The cases of the effect `action` is, by its name in the files of
    /// workflows, which can be another in one case than in the others.
    fn cases<'r>(&'r self, action: &'r Action) -> impl Iterator<Item = &'r Case> {
        let named = |rule: &EffectRule, case: &Case| {
            case.stored_as.as_ref().unwrap_or(&rule.id) == action.name()
        };
        self.effects.iter().flat_map(move |rule| {
            let cases = rule.cases.iter();
            cases.filter(move |case| named(rule, case))
        })
    }
}

#[cfg(test)]
mod tests;
