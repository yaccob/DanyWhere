//! What happens in a workflow, by its rules ([`super::rules`]): an event in
//! a place gives the place after it and the actions to carry out, in their
//! order, each with the exit it stands at. It knows no microphone, no
//! window, no setting and no clock: whoever asks hands in the moment, keeps
//! the [`Place`], carries the actions out, and asks again when the next hold
//! time passes ([`Answer::next_hold`]). The state changes at once, whatever
//! the actions still have to wait for.
//!
//! Which event a key can have, what it makes of the key and what rest is
//! stand in `workflow-rules.json`; here is only how a combination as the
//! system reports it is found among the exits.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::key_reports::Waits;

use super::checks::{phase_after, phases_of, Phase, Phases};
use super::down::is_as_pressed;
use super::keys::Keys;
use super::model::{Action, Exit, On, Step, Trigger, Workflow, OTHER_KEY, REST};
use super::rules::{
    event_id, rules, CutWith, KeyIs, Leads, Lost, Recording, Then, Unanswered, Unless, Whose,
};
use super::runnable::Runnable;
use super::states::{drives, Drives};

/// Where a workflow is: a state, the keys down and what is recorded.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Place {
    /// The state's number in the workflow; 0 is rest.
    pub state: u32,
    /// What is recorded: only the steps of the exits taken change it, so two
    /// ways into one state may come with different ones.
    #[serde(default)]
    pub recording: Recording,
    /// Where a recording that is cancelled leads back to.
    pub origin: Origin,
    /// The last state in which nothing was recorded and no key was down.
    pub quiet: u32,
    /// The keys down that are the workflow's, in the order they went down.
    pub down: Vec<Down>,
    /// The modifiers, by kind, of the last press reported that were down since
    /// one an exit took: a finger may still be on them, that key up or not.
    /// Which of them count says [`Evaluator::modifiers_from_before`].
    pub modifiers: u8,
}

/// The state a recording began in with the keys that were down in it, as the
/// ones that went up since led on from there.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Origin {
    pub state: u32,
    /// The keys, as they were reported ([`Down::reported`]).
    pub down: Vec<String>,
    /// Those of them that a cancel lets go of, since one that went up would do
    /// more than lead on, as the one whose release began the recording: still
    /// down, and none of [`Self::down`] any more.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub let_go: Vec<String>,
    /// The state without what the keys did that went up since.
    #[serde(default, skip_serializing_if = "is_rest_state")]
    pub stood: u32,
    /// Those keys, in the order they went up.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gone: Vec<Down>,
    /// Whether a command began the recording, no key: then a command counts
    /// as its end ([`Runnable`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub by_command: bool,
}

fn is_rest_state(state: &u32) -> bool {
    *state == REST
}

/// A key of the workflow's that is down.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Down {
    /// The combination as the exit names it whose press put it down; for
    /// any other key ([`Self::other`]) as the system reported it.
    pub keys: String,
    /// The combination as its press was reported, with modifiers that were
    /// down before; its release and its hold time are reported by it.
    pub reported: String,
    /// The moment it went down.
    pub since_ms: u64,
    /// An exit took its hold time, which passes once for each press.
    pub held: bool,
    /// The exit for any other key took it.
    pub other: bool,
    /// Whoever reports the key also reports its hold time
    /// ([`Happening::Hold`]): no clock counts for it.
    pub held_back: bool,
    /// Its press or its hold time began the recording that runs.
    pub began: bool,
    /// That one is drawn to begin secretly, but nobody holds the key back, so
    /// it shows ([`Place::shows_at_once`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub shows: bool,
}

impl Down {
    fn is(&self) -> KeyIs {
        if self.held {
            KeyIs::Held
        } else {
            KeyIs::Down
        }
    }
}

impl Place {
    /// The recording a key just began shows, though it is drawn to begin
    /// secretly (`held_back` in the rules): another key drops it no more than
    /// any other one that shows, nor does its own.
    pub fn shows_at_once(&mut self) {
        let mut down = self.down.iter_mut();
        if let Some(down) = down.find(|down| down.began) {
            down.shows = true;
        }
    }

    /// Whether something is recorded.
    pub fn records(&self) -> bool {
        self.recording != Recording::None
    }

    /// Rest, no key down: where every run begins.
    pub fn rest() -> Self {
        Self {
            state: REST,
            recording: Recording::None,
            origin: Origin::default(),
            quiet: REST,
            down: Vec::new(),
            modifiers: 0,
        }
    }
}

/// What happened.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Hash)]
#[serde(tag = "event", content = "keys", rename_all = "snake_case")]
pub enum Happening {
    /// A combination went down, as the system reported it. Its repeats while
    /// it is down are no event: whoever reports the keys leaves them out
    /// (`key_reports`), as those of a key that was let go of
    /// ([`Answer::let_go`]).
    Press(String),
    /// The same where whoever reports it knows that it is no repeat. If the
    /// key counts as down, its release was lost: it comes first, or the key
    /// counts as still held ([`Evaluator::still_held`]).
    PressAnew(String),
    /// The same where whoever reports it holds the key back from the app in
    /// front until it is a tap or a hold, and reports the hold time itself:
    /// no clock counts for this press.
    PressHeldBack(String),
    /// A combination went up.
    Release(String),
    /// Only time passed (asked at [`Answer::next_hold`]).
    TimePassed,
    /// The hold time of a combination passed, as whoever reports the keys
    /// says ([`Self::PressHeldBack`]).
    Hold(String),
    /// A command came from outside, by its name in the workflow.
    Command(String),
    /// A person cancels.
    Cancel,
    /// The recording breaks off by itself, or never began.
    Fail,
    /// A person asks for the way back to rest.
    Reset,
    /// The computer sleeps or locks, or the keyboard is gone.
    Away,
    /// A person changed the workflow; asked of the changed one where
    /// nothing is recorded, of the one before during a recording.
    Edit,
}

impl Happening {
    /// The name the rules have for an event that moves no key, which an
    /// exit for it has too ([`On::name`]).
    fn id(&self) -> Option<&'static str> {
        match self {
            Self::Cancel => Some("cancel"),
            Self::Fail => Some("fail"),
            Self::Reset => Some("reset"),
            Self::Away => Some("away"),
            Self::Edit => Some("edit"),
            _ => None,
        }
    }
}

/// One action to carry out.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Act {
    /// The exit it stands at, as in [`Answer::taken`]; none for what an event
    /// without one does.
    pub exit: Option<String>,
    /// The action with its parameters.
    pub step: Step,
}

/// When the next hold time passes.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct NextHold {
    pub keys: String,
    pub at_ms: u64,
}

/// What an event did.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Answer {
    /// Where the workflow is now.
    pub place: Place,
    /// The exits taken, each by the name of its key ([`Trigger::name`]), in their
    /// order: the hold times that passed by then first.
    pub taken: Vec<String>,
    /// What their steps do, in the order they are carried out.
    pub acts: Vec<Act>,
    /// The key pressed is not the workflow's: it belongs to the app in front.
    pub to_app: bool,
    /// Keys that count as up from now on although a finger is still on them:
    /// their repeats and their release are no event.
    pub let_go: Vec<String>,
    /// An exit the event would take, but that has a step this version
    /// doesn't know: it isn't taken, and the app says so.
    pub refused: Option<String>,
    /// The dictation still worked on, or inserted, is dropped too.
    pub drops_the_work: bool,
    /// When to ask again with [`Happening::TimePassed`].
    pub next_hold: Option<NextHold>,
}

impl Answer {
    /// Whether the event did nothing at `before`, where it happened: no exit
    /// took it, or one that says that the state ignores it.
    pub fn does_nothing_at(&self, before: &Place) -> bool {
        self.acts.is_empty() && self.place.state == before.state
    }

    fn nothing_at(place: &Place) -> Self {
        Self {
            place: place.clone(),
            taken: Vec::new(),
            acts: Vec::new(),
            to_app: false,
            let_go: Vec::new(),
            refused: None,
            drops_the_work: false,
            next_hold: None,
        }
    }

    /// `keys`, held back so far, go on to the app in front.
    fn passes_on(&mut self, keys: String) {
        self.acts.push(Act {
            exit: None,
            step: Step::with_key(Action::PassKey, &keys),
        });
    }
}

/// One key of an exit ([`Trigger`]), read.
#[derive(Debug, Clone)]
struct Way {
    exit: Exit,
    name: Option<String>,
    further: bool,
    /// None for any other key, a command and what doesn't read.
    keys: Option<Keys>,
}

impl Way {
    fn trigger(&self) -> Trigger<'_> {
        Trigger {
            exit: &self.exit,
            keys: self.name.as_deref(),
            further: self.further,
        }
    }
}

/// A workflow read once, to be asked many times; it holds what it needs of
/// it.
#[derive(Debug, Clone)]
pub struct Evaluator {
    hold_ms: u64,
    ways: HashMap<u32, Vec<Way>>,
    /// Every combination the exits name, read.
    names: HashMap<String, Option<Keys>>,
    /// The keys pressed that do something in another state.
    taken: HashSet<String>,
    /// With which modifiers more the key counts that cuts a recording.
    cut_with: CutWith,
    /// The modifiers, by kind, of each key that holds a recording.
    holding: Vec<u8>,
    /// The starts whose key holds nothing ([`only_starts`]).
    only_starts: Vec<(u32, String)>,
    /// Where its exits run; every one everywhere without it.
    runnable: Option<Arc<Runnable>>,
}

/// What `event` at `at_ms` does in `workflow` at `place`.
pub fn step(workflow: &Workflow, place: &Place, event: &Happening, at_ms: u64) -> Answer {
    Evaluator::of(workflow).step(place, event, at_ms)
}

impl Evaluator {
    pub fn of(workflow: &Workflow) -> Self {
        let mut ways: HashMap<u32, Vec<Way>> = HashMap::new();
        let mut names = HashMap::new();
        for exit in workflow.triggers() {
            let names_a_key = matches!(exit.on, On::Press | On::Release | On::Time);
            let name = exit.keys.filter(|_| names_a_key);
            let keys = name.and_then(Keys::of);
            if let Some(name) = name {
                names.insert(name.trim().to_string(), keys.clone());
            }
            ways.entry(exit.from).or_default().push(Way {
                exit: exit.exit.clone(),
                name: exit.keys.map(str::to_string),
                further: exit.further,
                keys,
            });
        }
        let phases = phases_of(workflow);
        Self {
            hold_ms: workflow.hold_ms,
            ways,
            names,
            taken: taken(workflow, &phases),
            cut_with: rules().cut_with(),
            holding: super::registration::holding_modifiers(workflow)
                .into_iter()
                .map(super::keys::kinds)
                .collect(),
            only_starts: only_starts(workflow, &phases),
            runnable: None,
        }
    }

    /// The same where an exit that doesn't run at a place, as `runnable` says,
    /// isn't there.
    pub fn where_they_run(mut self, runnable: Arc<Runnable>) -> Self {
        self.runnable = Some(runnable);
        self
    }

    /// Whether `exit`, one out of the state of `place`, runs there.
    fn runs(&self, place: &Place, exit: Trigger) -> bool {
        let runnable = self.runnable.as_ref();
        runnable.is_none_or(|runnable| runnable.runs(place, exit))
    }

    /// The same by another value of `which_exit`.
    #[cfg(test)]
    pub(super) fn cutting_with(mut self, cut_with: CutWith) -> Self {
        self.cut_with = cut_with;
        self
    }

    /// What `event` at `at_ms` does at `place`.
    pub fn step(&self, place: &Place, event: &Happening, at_ms: u64) -> Answer {
        self.step_without(place, event, at_ms, |_| false)
    }

    /// [`Self::step`] where the exits at a press, a command or a hold time that
    /// `left_out` names count as not drawn: those that don't while a start
    /// waits for the last dictation, or an update is being installed. A hold
    /// time left out has not passed: it counts once its exit does.
    pub fn step_without(
        &self,
        place: &Place,
        event: &Happening,
        at_ms: u64,
        left_out: impl Fn(Trigger) -> bool,
    ) -> Answer {
        let mut answer = Answer::nothing_at(place);
        // The hold times that passed by now, the earliest first.
        while let Some((way, at, due_ms)) = self.due(&answer.place, &left_out) {
            if due_ms > at_ms {
                break;
            }
            self.hold(&mut answer, way.trigger(), at);
            if answer.refused.is_some() {
                break;
            }
        }
        if answer.refused.is_none() {
            match event {
                Happening::Press(keys) => {
                    self.press(&mut answer, keys, at_ms, &left_out);
                }
                Happening::PressHeldBack(keys) => {
                    self.press(&mut answer, keys, at_ms, &left_out);
                    let mut down = answer.place.down.iter_mut();
                    if let Some(down) = down.find(|down| self.is_down(down, keys)) {
                        down.held_back = true;
                    }
                }
                Happening::PressAnew(keys) => {
                    if !self.still_held(&answer.place, keys) {
                        self.release(&mut answer, keys);
                        self.press(&mut answer, keys, at_ms, &left_out);
                    }
                }
                Happening::Release(keys) => self.release(&mut answer, keys),
                Happening::TimePassed => {}
                Happening::Hold(keys) => {
                    let place = &answer.place;
                    let at = place.down.iter().position(|down| self.is_down(down, keys));
                    let way = at.and_then(|at| self.held(place, &place.down[at], &left_out));
                    if let (Some(at), Some(way)) = (at, way) {
                        self.hold(&mut answer, way.trigger(), at);
                    }
                }
                Happening::Command(name) => {
                    let find = |place: &Place| self.commanded(place, name, &left_out);
                    if let Some(exit) = self.find_or_defer(&mut answer, &On::Command, find) {
                        self.note_origin(&mut answer.place);
                        self.take(&mut answer, exit);
                    }
                }
                Happening::Cancel
                | Happening::Fail
                | Happening::Reset
                | Happening::Away
                | Happening::Edit => self.without_key(&mut answer, event.id().unwrap_or_default()),
            }
        }
        self.note_origin(&mut answer.place);
        answer.next_hold = self.hold_after(&answer.place, &left_out);
        answer
    }

    /// A recording that begins from here leads back here.
    fn note_origin(&self, place: &mut Place) {
        if place.records() {
            return;
        }
        let down = place.down.iter().map(|down| down.reported.clone());
        place.origin = Origin {
            state: place.state,
            down: down.collect(),
            stood: place.state,
            ..Origin::default()
        };
        if place.down.is_empty() {
            place.quiet = place.state;
        }
    }

    /// `down` went up during a recording: where that one leads back to, its
    /// release leads on from there.
    fn leads_the_origin_on(&self, place: &mut Place, down: &Down) {
        let origin = &mut place.origin;
        let is_it = |keys: &String| *keys == down.reported;
        if let Some(at) = origin.down.iter().position(is_it) {
            origin.down.remove(at);
        } else if let Some(at) = origin.let_go.iter().position(is_it) {
            origin.let_go.remove(at);
        } else {
            return;
        }
        // Only which key it is matters from here on.
        origin.gone.push(Down {
            since_ms: 0,
            held: false,
            held_back: false,
            began: false,
            shows: false,
            ..down.clone()
        });
        let led = self.led_on(origin.stood, &origin.gone);
        if led.is_none() {
            origin.let_go.append(&mut origin.down);
        }
        origin.state = led.unwrap_or(place.quiet);
    }

    /// Where the releases of `gone`, whose actions nobody carries out, lead
    /// from `state`, where nothing is recorded. None where one of them does
    /// more than lead on ([`only_led`]): that is the last state without a
    /// recording and with no key down ([`Place::quiet`]).
    fn led_on(&self, state: u32, gone: &[Down]) -> Option<u32> {
        let mut place = Place {
            state,
            down: gone.to_vec(),
            ..Place::rest()
        };
        for down in gone {
            let mut answer = Answer::nothing_at(&place);
            self.release(&mut answer, &down.reported);
            place = only_led(answer)?;
        }
        Some(place.state)
    }

    /// Where `place`, where nothing is recorded, is once `keys` went up at
    /// `at_ms` and nobody carries out what stands at that: where the release
    /// leads, and if it does more than lead on, where a recording that it
    /// begins leads once cancelled, the last state without one and with no key
    /// down.
    pub fn leads_on(&self, place: &Place, keys: &str, at_ms: u64) -> Place {
        let answer = self.step(place, &Happening::Release(keys.to_string()), at_ms);
        if let Some(place) = only_led(answer) {
            return place;
        }
        if !place.down.iter().any(|down| self.is_down(down, keys)) {
            // A hold time passed of a key that is still down.
            return place.clone();
        }
        let mut quiet = Place {
            state: place.quiet,
            down: Vec::new(),
            ..place.clone()
        };
        self.note_origin(&mut quiet);
        quiet
    }

    /// Where a recording at `place` came from with `keys` down there again,
    /// and that key, where its release led on from there: a state that lasts
    /// while a key is down is back with it (`origin_again`), but none whose
    /// key would do more as it goes up again.
    fn origin_again(&self, place: &Place, keys: &str) -> Option<(Origin, Down)> {
        if matches!(place.recording, Recording::None | Recording::Secret) {
            return None;
        }
        let mut origin = place.origin.clone();
        let is_it = |down: &Down| crate::key_sides::identical_press(&down.reported, keys);
        let at = origin.gone.iter().rposition(is_it)?;
        let before = self.led_on(origin.stood, &origin.gone)?;
        let down = origin.gone.remove(at);
        origin.state = self.led_on(origin.stood, &origin.gone)?;
        origin.down.push(down.reported.clone());
        (origin.state != before).then_some((origin, down))
    }

    /// The keys that went up during the recording at `place` and that, down
    /// again, change where it leads back to: whoever registers the keys has to
    /// hear them, though they do nothing else.
    pub fn keys_of_the_origin<'p>(&'p self, place: &'p Place) -> impl Iterator<Item = &'p str> {
        let gone = place.origin.gone.iter().map(|down| down.reported.as_str());
        gone.filter(|keys| self.origin_again(place, keys).is_some())
    }

    /// When the next hold time an exit waits for passes at `place`.
    pub fn next_hold(&self, place: &Place) -> Option<NextHold> {
        self.hold_after(place, &|_| false)
    }

    fn hold_after(&self, place: &Place, left_out: &dyn Fn(Trigger) -> bool) -> Option<NextHold> {
        let (_, at, at_ms) = self.due(place, left_out)?;
        let keys = place.down[at].keys.clone();
        Some(NextHold { keys, at_ms })
    }

    /// Whether `place` is rest: its state, nothing recorded, no key down.
    pub fn is_rest(&self, place: &Place) -> bool {
        place.state == REST && place.down.iter().all(|down| rules().at_rest(down.is()))
    }

    /// Whether `keys`, whose release was lost, count as still held at their
    /// next press: that press is no event then.
    pub fn still_held(&self, place: &Place, keys: &str) -> bool {
        let is_down = place.down.iter().any(|down| self.is_down(down, keys));
        is_down && rules().lost_release(place.recording) == Lost::StillHeld
    }

    /// The exits that can happen at `place`, whatever the system registers:
    /// those of its state whose key is where their event needs it.
    pub fn possible<'e>(&'e self, place: &Place) -> Vec<Trigger<'e>> {
        let ways = self.ways_from(place.state).iter();
        ways.filter(|way| {
            let mut down = place.down.iter();
            let is = match way.exit.on {
                On::Press if way.trigger().is_other() => KeyIs::Up,
                // A press names its key itself, whether it is down or not.
                On::Press => {
                    let own = |down: &&Down| self.waits(way, &On::Press, down);
                    down.find(own).map_or(KeyIs::Up, Down::is)
                }
                _ => down
                    .find(|down| self.waits(way, &way.exit.on, down))
                    .map_or(KeyIs::Up, Down::is),
            };
            rules().after(&way.exit.on, is).is_some() && self.runs(place, way.trigger())
        })
        .map(Way::trigger)
        .collect()
    }

    /// The keys of `name`.
    fn read(&self, name: &str) -> Option<Cow<'_, Keys>> {
        match self.names.get(name) {
            Some(keys) => keys.as_ref().map(Cow::Borrowed),
            None => Keys::of(name).map(Cow::Owned),
        }
    }

    /// Whether the two are one key: down by the one, up by the other.
    fn same(&self, a: &str, b: &str) -> bool {
        a == b && self.read(a).is_some()
            || matches!((self.read(a), self.read(b)), (Some(a), Some(b)) if a.same_key(&b))
    }

    /// Whether `keys`, as the system reports them, are the key `down`.
    fn is_down(&self, down: &Down, keys: &str) -> bool {
        self.same(&down.reported, keys) || self.same(&down.keys, keys)
    }

    /// Whether `way` waits for `on` of the key `down`.
    fn waits(&self, way: &Way, on: &On, down: &Down) -> bool {
        if way.exit.on != *on {
            return false;
        }
        if way.trigger().is_other() {
            return down.other;
        }
        let named = self.read(&down.keys);
        matches!((&way.keys, named), (Some(own), Some(named)) if own.same_key(&named))
    }

    fn ways_from(&self, state: u32) -> &[Way] {
        self.ways.get(&state).map(Vec::as_slice).unwrap_or_default()
    }

    /// The exit for the hold time of the key `down` at `place`.
    fn held<'e>(
        &'e self,
        place: &Place,
        down: &Down,
        left_out: &dyn Fn(Trigger) -> bool,
    ) -> Option<&'e Way> {
        rules().after(&On::Time, down.is())?;
        self.of_down(place, &On::Time, down, left_out)
    }

    /// The exit for `on` of the key `down` at `place`: of several on its main key
    /// the one of the combination it was pressed as ([`is_as_pressed`]).
    fn of_down<'e>(
        &'e self,
        place: &Place,
        on: &On,
        down: &Down,
        left_out: &dyn Fn(Trigger) -> bool,
    ) -> Option<&'e Way> {
        let ways = self.ways_from(place.state).iter();
        let ways = ways.filter(|way| self.waits(way, on, down) && !left_out(way.trigger()));
        let ways = ways.filter(|way| self.runs(place, way.trigger()));
        ways.min_by_key(|way| !is_as_pressed(way.trigger(), &down.keys))
    }

    /// The exit for the hold time at `place` that passes first, the key it
    /// waits for and when. It counts from the press, whatever states came
    /// between.
    fn due<'e>(
        &'e self,
        place: &Place,
        left_out: &dyn Fn(Trigger) -> bool,
    ) -> Option<(&'e Way, usize, u64)> {
        let down = place.down.iter().enumerate();
        let by_the_clock = down.filter(|(_, down)| !down.held_back);
        by_the_clock
            .filter_map(|(at, down)| {
                let way = self.held(place, down, left_out)?;
                let due_ms = down.since_ms + way.exit.ms.unwrap_or(self.hold_ms);
                Some((way, at, due_ms))
            })
            .min_by_key(|(_, _, due_ms)| *due_ms)
    }

    /// The hold time of the key `at` passes, for which `exit` waits.
    fn hold(&self, answer: &mut Answer, exit: Trigger, at: usize) {
        let down = &mut answer.place.down[at];
        down.held = rules().after(&On::Time, down.is()) == Some(KeyIs::Held);
        let keys = down.reported.clone();
        self.note_origin(&mut answer.place);
        self.take_by(answer, exit, &keys);
    }

    /// The combinations a press names, each once.
    pub fn press_names(&self) -> Vec<&str> {
        let ways = self.ways.values().flatten();
        let presses = ways.filter(|way| way.exit.on == On::Press && way.keys.is_some());
        let mut names: Vec<&str> = presses
            .filter_map(|way| way.name.as_deref().map(str::trim))
            .collect();
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Whether `exit` says that its state ignores the key.
    pub fn ignores(&self, exit: &Exit) -> bool {
        rules().ignores(exit)
    }

    /// Whether rest has an exit for a press of that very combination.
    pub fn is_pressed_at_rest(&self, keys: &str) -> bool {
        self.ways_from(REST).iter().any(|way| {
            let named = way.name.as_deref();
            way.exit.on == On::Press
                && named.is_some_and(|named| crate::key_sides::identical_press(named, keys))
        })
    }

    /// The exit a press of `keys` would take at `place`, one for that very
    /// key and none for any other: what [`Self::step_without`] makes of it,
    /// for whoever registers the keys. Where it leaves the state as any other
    /// key, the one it takes where that leads ([`Self::behind`]). None where it goes to the app in
    /// front, also by an exit that says so, and for a key that is down.
    pub fn pressed_exit(
        &self,
        place: &Place,
        keys: &str,
        left_out: impl Fn(Trigger) -> bool,
    ) -> Option<Trigger<'_>> {
        if place.down.iter().any(|down| self.is_down(down, keys)) {
            return None;
        }
        let mut answer = Answer::nothing_at(place);
        let exit = self.press_takes(&mut answer, keys, &left_out);
        exit.filter(|exit| !exit.is_other() && !self.hands_on(&answer.place, *exit))
    }

    /// Whether the key of `exit`, taken at `place`, is the app's in front all
    /// the same (`ignore` in the rules).
    fn hands_on(&self, place: &Place, exit: Trigger) -> bool {
        rules().hands_on(&exit, |case| match case {
            Unless::StateWithoutRecording => !place.records(),
            Unless::TakenInAnotherState => exit.keys.is_some_and(|keys| self.taken.contains(keys)),
        })
    }

    /// Where the release of `keys`, one of those down, leads from `place`.
    pub fn let_go(&self, place: &Place, keys: &str) -> Place {
        let mut answer = Answer::nothing_at(place);
        self.release(&mut answer, keys);
        answer.place
    }

    /// Where the releases of all keys down at `place` lead, the last one
    /// pressed first.
    pub fn once_all_are_up(&self, place: &Place) -> Place {
        let last_first = place.down.iter().rev();
        last_first.fold(place.clone(), |after, down| {
            self.let_go(&after, &down.reported)
        })
    }

    /// What is recorded at `place`: a recording drawn to begin secretly that
    /// shows ([`Down::shows`]) is one of the text like any other.
    fn recorded_at(&self, place: &Place) -> Recording {
        match place.recording {
            Recording::Secret if place.down.iter().any(|down| down.shows) => Recording::Text,
            recording => recording,
        }
    }

    /// Whether `down` began the recording that runs at `place`, and holds it:
    /// let go of, at once or once held, it ends it.
    pub fn holds(&self, place: &Place, down: &Down) -> bool {
        let mut only_starts = self.only_starts.iter();
        let is_it = |(from, keys): &(u32, String)| {
            *from == place.origin.stood && crate::key_sides::identical_press(keys, &down.keys)
        };
        down.began && !only_starts.any(is_it)
    }

    /// What the release of each key down at `place` waits for (`bounce`): long
    /// where it ends, drops or cuts the recording, or, of the key that holds
    /// it, would once the others are up, and not at all of the key that began
    /// the instruction.
    pub fn release_waits(&self, place: &Place) -> Vec<(String, Waits)> {
        let changes = |place: &Place, keys: &str| {
            let mut answer = Answer::nothing_at(place);
            self.release(&mut answer, keys);
            let ends = |act: &Act| {
                use Action::{DiscardRecording, StartInstruction, StopRecording};
                let action = &act.step.action;
                matches!(action, StopRecording | DiscardRecording | StartInstruction)
            };
            place.records() && answer.acts.iter().any(ends)
        };
        let alone = |keys: &str| {
            let others = place.down.iter().rev().filter(|down| down.keys != keys);
            others.fold(place.clone(), |place, down| {
                self.let_go(&place, &down.reported)
            })
        };
        let of = |down: &Down| {
            let instructs = !down.began
                && place.recording == Recording::Instruction
                && self.begins_instruction(&down.keys);
            match changes(place, &down.reported) {
                _ if instructs => Waits::No,
                true => Waits::Long,
                false if self.holds(place, down) && changes(&alone(&down.keys), &down.reported) => {
                    Waits::Long
                }
                false => Waits::Short,
            }
        };
        let down = place.down.iter();
        down.map(|down| (down.reported.clone(), of(down))).collect()
    }

    /// Whether some press of `keys` begins the spoken instruction.
    fn begins_instruction(&self, keys: &str) -> bool {
        let mut ways = self.ways.values().flatten();
        ways.any(|way| {
            let named = way.name.as_deref();
            let mut steps = way.exit.steps.iter();
            way.exit.on == On::Press
                && named.is_some_and(|named| self.same(named, keys))
                && steps.any(|step| step.action == Action::StartInstruction)
        })
    }

    /// The hold time of the key whose press takes `exit`, where that leads.
    pub fn hold_ms_after(&self, exit: Trigger) -> u64 {
        let keys = exit.keys.unwrap_or_default();
        let ways = self.ways_from(exit.to).iter();
        let times = ways.filter(|way| {
            let named = way.name.as_deref();
            way.exit.on == On::Time && named.is_some_and(|named| self.same(named, keys))
        });
        let time = times.min_by_key(|way| !is_as_pressed(way.trigger(), keys));
        time.and_then(|way| way.exit.ms).unwrap_or(self.hold_ms)
    }

    /// The sets of modifiers, by kind, with any of which more than it names the
    /// press `exit` counts at `place` (`which_exit`).
    pub fn modifiers_more(&self, place: &Place, exit: Trigger) -> Vec<u8> {
        let named = exit.keys.and_then(|keys| self.read(keys));
        let own = named.map_or(0, |keys| keys.modifiers());
        if place.recording == Recording::Text {
            if let Some(more) = self.holding_more(exit) {
                return more;
            }
        }
        let mut steps = exit.steps.iter();
        let cuts = steps.any(|step| step.action == Action::StartInstruction);
        let free = self.modifiers_from_before(place, cuts) & !own;
        (1..=free).filter(|some| some & !free == 0).collect()
    }

    /// The same in any recording of the text, for the press `exit` that goes on
    /// to the instruction, where a key's that holds a recording count
    /// (`cut_with`); none for any other exit.
    pub fn holding_more(&self, exit: Trigger) -> Option<Vec<u8>> {
        let mut steps = exit.steps.iter();
        let cuts = steps.any(|step| step.action == Action::StartInstruction);
        if !cuts || self.cut_with != CutWith::ModifiersOfAHoldingKey {
            return None;
        }
        let named = exit.keys.and_then(|keys| self.read(keys));
        let own = named.map_or(0, |keys| keys.modifiers());
        let more = self.holding.iter().map(|held| held & !own);
        Some(more.filter(|more| *more != 0).collect())
    }

    /// The modifiers, by kind, that count at `place` as down from an earlier
    /// combination (`which_exit`): while a recording shows, those of the
    /// combinations still down, and for the key that `cuts` it to its
    /// instruction also those a finger may have left there; else only one that
    /// is itself a key that is down.
    fn modifiers_from_before(&self, place: &Place, cuts: bool) -> u8 {
        let shows = !matches!(place.recording, Recording::None | Recording::Secret);
        if shows && cuts {
            return place.modifiers;
        }
        let down = place.down.iter().filter(|down| shows || !down.began);
        let counts = down.filter_map(|down| {
            let keys = self.read(&down.reported);
            keys.filter(|keys| shows || !keys.has_main())
        });
        place.modifiers & counts.fold(0, |all, keys| all | keys.modifiers())
    }

    /// The exit a press of `keys`, which are up, takes at the place of
    /// `answer`, or at the one the releases it waits for lead to.
    fn press_takes(
        &self,
        answer: &mut Answer,
        keys: &str,
        left_out: &dyn Fn(Trigger) -> bool,
    ) -> Option<Trigger<'_>> {
        // The report names every modifier that is down.
        let reported = self.read(keys).map_or(0, |keys| keys.modifiers());
        let find = |place: &Place| self.pressed(place, keys, left_out);
        answer.place.modifiers &= reported;
        loop {
            if let Some(exit) = self.find_or_defer(answer, &On::Press, find) {
                let behind = exit.is_other().then(|| self.behind(answer, exit, find));
                return behind.flatten().or(Some(exit));
            }
            let recording = self.recorded_at(&answer.place);
            let row = rules().unanswered(event_id(&On::Press), recording, false)?;
            self.goes_by(answer, row, recording);
            // Where it leads nothing is recorded, so it ends there.
            if row.then != Some(Then::TheEventAgain) || recording == Recording::None {
                return None;
            }
        }
    }

    /// The exit a press takes that leaves the state by `exit`, the one for any
    /// other key, and has one of its own where that leads: it leaves the state,
    /// is handed on to nobody, nor pressed by the exit it leaves by, and does
    /// there what it does there.
    fn behind<'e>(
        &self,
        answer: &mut Answer,
        exit: Trigger,
        find: impl Fn(&Place) -> Option<Trigger<'e>>,
    ) -> Option<Trigger<'e>> {
        let mut left = answer.clone();
        self.take(&mut left, exit);
        let own = find(&left.place).filter(|own| !own.is_other())?;
        if left.refused.is_some() || left.place.state == answer.place.state {
            return None;
        }
        let hands_it_on = |act: &Act| {
            let passes = act.step.action == Action::PassKey;
            passes && act.step.key.as_deref() == Some(OTHER_KEY) || act.step.presses_its_key()
        };
        left.acts.retain(|act| !hands_it_on(act));
        *answer = left;
        Some(own)
    }

    fn press(
        &self,
        answer: &mut Answer,
        keys: &str,
        at_ms: u64,
        left_out: &dyn Fn(Trigger) -> bool,
    ) {
        if answer
            .place
            .down
            .iter()
            .any(|down| self.is_down(down, keys))
        {
            return;
        }
        let modifiers = self.read(keys).map_or(0, |keys| keys.modifiers());
        let again = self.origin_again(&answer.place, keys);
        let exit = self.press_takes(answer, keys, left_out);
        if let Some((origin, down)) = again {
            answer.place.origin = origin;
            if exit.is_none_or(|exit| rules().ignores(&exit)) {
                // Down for its release there; its hold time is no event.
                answer.place.down.push(Down {
                    since_ms: at_ms,
                    held: true,
                    ..down
                });
                return;
            }
        }
        let Some(exit) = exit else {
            answer.to_app = true;
            return;
        };
        let named = exit.keys.unwrap_or_default();
        let again = |down: &Down| !down.other && self.same(&down.keys, named);
        if answer.place.down.iter().any(again) {
            // Reported with other modifiers than when it went down.
            return;
        }
        self.note_origin(&mut answer.place);
        answer.place.modifiers = modifiers;
        let reported = keys.trim().to_string();
        let other = exit.is_other();
        let named = exit.keys.filter(|_| !other);
        let keys = named.unwrap_or(keys).trim().to_string();
        let now = rules().pressed(&exit);
        answer.to_app = self.hands_on(&answer.place, exit);
        if now != KeyIs::Up {
            answer.place.down.push(Down {
                keys: keys.clone(),
                reported,
                since_ms: at_ms,
                held: now == KeyIs::Held,
                other,
                held_back: false,
                began: false,
                shows: false,
            });
        }
        self.take_by(answer, exit, &keys);
    }

    /// The exit `find` finds at the place of `answer`; else, where nothing is
    /// recorded, the one where the releases of the keys down lead: they are
    /// let go of for it, the last one pressed first, each by the exit of its
    /// release.
    fn find_or_defer<'e>(
        &self,
        answer: &mut Answer,
        on: &On,
        find: impl Fn(&Place) -> Option<Trigger<'e>>,
    ) -> Option<Trigger<'e>> {
        if let Some(exit) = find(&answer.place) {
            return Some(exit);
        }
        let mut ahead = answer.clone();
        loop {
            let place = &ahead.place;
            if !rules().defers(on, place.recording) {
                return None;
            }
            let last = place.down.last()?.reported.clone();
            let before = ahead.acts.len();
            self.release(&mut ahead, &last);
            if ahead.acts.len() != before {
                // More than leading on, which only the release itself does.
                return None;
            }
            ahead.let_go.push(last);
            if ahead.refused.is_some() {
                return None;
            }
            if let Some(exit) = find(&ahead.place) {
                *answer = ahead;
                return Some(exit);
            }
        }
    }

    /// The exit for the command `name` at `place`.
    fn commanded<'e>(
        &'e self,
        place: &Place,
        name: &str,
        left_out: &dyn Fn(Trigger) -> bool,
    ) -> Option<Trigger<'e>> {
        let mut exits = self.ways_from(place.state).iter().map(Way::trigger);
        exits.find(|exit| {
            exit.on == On::Command
                && exit.keys.map(str::trim) == Some(name.trim())
                && !left_out(*exit)
                && self.runs(place, *exit)
        })
    }

    /// The exit a press of `keys` takes at `place`: the one of its very
    /// combination, else the one it is without modifiers still down from an
    /// earlier combination, the closest first, else the one for any other
    /// key, which a modifier alone is not.
    fn pressed<'e>(
        &'e self,
        place: &Place,
        keys: &str,
        left_out: &dyn Fn(Trigger) -> bool,
    ) -> Option<Trigger<'e>> {
        // The exits for other keys there say that the first one is typed,
        // which a key whose recording shows already isn't.
        if place.recording != self.recorded_at(place) {
            return None;
        }
        let presses = || {
            let ways = self.ways_from(place.state).iter();
            ways.filter(|way| way.exit.on == On::Press && !left_out(way.trigger()))
        };
        let runs = |way: &&Way| self.runs(place, way.trigger());
        let named = |way: &&Way| {
            let named = way.name.as_deref().filter(|_| !way.trigger().is_other());
            named.is_some_and(|named| crate::key_sides::same_press(named, keys))
        };
        let as_named = |way: &&Way| way.name.as_deref() == Some(keys);
        let as_named = presses().filter(as_named).find(runs);
        if let Some(way) = as_named.or_else(|| presses().filter(named).find(runs)) {
            return Some(way.trigger());
        }
        let pressed = self.read(keys)?;
        let without = presses().filter_map(|way| {
            let own = way.keys.as_ref()?;
            let mut more = self.modifiers_more(place, way.trigger()).into_iter();
            (more.any(|more| own.is_with_all(&pressed, more)) && runs(&way))
                .then(|| (own.modifiers().count_ones(), way))
        });
        // The first of the closest ones, in the order of the exits.
        let closest = without.reduce(|a, b| if b.0 > a.0 { b } else { a });
        let others = || presses().filter(|way| way.trigger().is_other() && pressed.has_main());
        let other = || others().find(runs);
        closest.map(|(_, way)| way).or_else(other).map(Way::trigger)
    }

    fn release(&self, answer: &mut Answer, keys: &str) {
        let place = &mut answer.place;
        let Some(at) = place.down.iter().position(|down| self.is_down(down, keys)) else {
            // It isn't the workflow's, or no more.
            return;
        };
        let recording = self.recorded_at(place);
        let way = self.of_down(place, &On::Release, &place.down[at], &|_| false);
        let down = place.down.remove(at);
        self.leads_the_origin_on(place, &down);
        if let Some(way) = way {
            if self.take(answer, way.trigger()) {
                // The state it left has the key down, which it isn't any more;
                // the others still down are noted as they go up.
                let place = &mut answer.place;
                let still_down = place.down.iter().map(|down| down.reported.clone());
                place.origin = Origin {
                    state: place.quiet,
                    let_go: still_down.collect(),
                    stood: place.quiet,
                    ..Origin::default()
                };
            }
            return;
        }
        let row = rules().unanswered(event_id(&On::Release), recording, down.began);
        if let Some(row) = row {
            if self.goes_by(answer, row, recording) && down.began && recording == Recording::Secret
            {
                answer.passes_on(down.keys);
            }
        }
    }

    /// The event `id`, which no key moves: by its exit, else as the rules
    /// say of a state without one.
    fn without_key(&self, answer: &mut Answer, id: &str) {
        let recording = answer.place.recording;
        let Some(every_key) = rules().happens(id, recording) else {
            return;
        };
        let mut exits = self.ways_from(answer.place.state).iter();
        if let Some(way) = exits.find(|way| way.exit.on.name() == id) {
            let_go_but(answer, every_key, &[]);
            self.take(answer, way.trigger());
            return;
        }
        if let Some(row) = rules().unanswered(id, recording, false) {
            self.goes_by(answer, row, recording);
        }
    }

    /// What `row` says of an event without an exit where `recording` ran;
    /// whether it dropped that.
    fn goes_by(&self, answer: &mut Answer, row: &Unanswered, recording: Recording) -> bool {
        answer.drops_the_work = row.drops_the_work();
        let drops = row.recorded(recording) != recording;
        if drops {
            answer.place.recording = row.recorded(recording);
            answer.acts.push(Act {
                exit: None,
                step: Step::of(Action::DiscardRecording),
            });
        }
        match row.of {
            Some(Whose::KeysSinceTheOrigin) => {
                let found = answer.place.origin.down.clone();
                let_go_but(answer, row.key(), &found);
            }
            Some(Whose::EveryKey) => let_go_but(answer, row.key(), &[]),
            // A key held back while the recording was secret is the app's in
            // front, its release too.
            Some(Whose::KeyOfTheRecording) if row.key() == Some(KeyIs::Up) => {
                if let Some(at) = answer.place.down.iter().position(|down| down.began) {
                    let keys = answer.place.down.remove(at).keys;
                    answer.passes_on(keys);
                }
            }
            _ => {}
        }
        match row.to {
            Leads::Origin => answer.place.state = answer.place.origin.state,
            Leads::Rest => answer.place.state = REST,
            Leads::App | Leads::Same | Leads::Own | Leads::Counterpart => {}
        }
        drops
    }

    /// Takes `exit` at an event of `keys`: a recording it begins is theirs.
    fn take_by(&self, answer: &mut Answer, exit: Trigger, keys: &str) {
        if self.take(answer, exit) {
            let mut down = answer.place.down.iter_mut();
            if let Some(down) = down.find(|down| self.is_down(down, keys)) {
                down.began = true;
            }
        }
    }

    /// The key `named` by a step is the workflow's no more, if it is still down.
    fn hand_on(&self, place: &mut Place, named: Option<&str>) {
        let Some(named) = named.map(str::trim) else {
            return;
        };
        let is_it = |down: &Down| match named {
            OTHER_KEY => down.other,
            named => self.same(&down.keys, named),
        };
        if let Some(at) = place.down.iter().position(is_it) {
            place.down.remove(at);
        }
    }

    /// Takes `exit`, unless it has a step this version doesn't know; whether
    /// that began a recording.
    fn take(&self, answer: &mut Answer, exit: Trigger) -> bool {
        let unknown = |step: &Step| matches!(step.action, Action::Unknown(_));
        if exit.steps.iter().any(unknown) {
            answer.refused = Some(exit.name().into_owned());
            return false;
        }
        let before = answer.place.recording;
        let after = Recording::from(phase_after(&exit, before.into()));
        answer.taken.push(exit.name().into_owned());
        answer.place.state = exit.to;
        answer.place.recording = after;
        for (at, step) in exit.steps.iter().enumerate() {
            if !rules().left_out(step, &exit.steps[at..]) {
                answer.acts.push(Act {
                    exit: Some(exit.name().into_owned()),
                    step: step.clone(),
                });
            }
            if rules().moves_its_key(&step.action) == Some(KeyIs::Up) {
                self.hand_on(&mut answer.place, exit.key_of(step));
            }
        }
        if before != Recording::None && after == Recording::None {
            // Back in the state it began in, or another, a key that went up
            // meanwhile is as if it went up there.
            let place = &mut answer.place;
            let mut gone = place.origin.gone.clone();
            gone.retain(|gone| {
                !place
                    .down
                    .iter()
                    .any(|down| self.same(&down.keys, &gone.keys))
            });
            match self.led_on(place.state, &gone) {
                Some(state) => place.state = state,
                None => {
                    place.state = place.quiet;
                    let_go_but(answer, Some(KeyIs::Up), &[]);
                }
            }
        }
        // Or the one that ran is dropped, and another begins.
        let drops = |step: &Step| step.action == Action::DiscardRecording;
        let anew = exit.steps.iter().any(drops);
        let begins = (before == Recording::None || anew) && after != Recording::None;
        if begins {
            answer.place.origin.by_command = exit.on == On::Command;
        }
        if begins {
            answer
                .place
                .down
                .iter_mut()
                .for_each(|down| down.began = false);
        }
        begins
    }
}

/// The place `answer`, to a release, leads to, where it only leads on: none
/// where it does more.
fn only_led(answer: Answer) -> Option<Place> {
    answer.acts.is_empty().then_some(answer.place)
}

/// Every key down but those in `but` is `now`, where an event says so: one
/// that is up although a finger is still on it was let go of.
fn let_go_but(answer: &mut Answer, now: Option<KeyIs>, but: &[String]) {
    if now == Some(KeyIs::Up) {
        let down = std::mem::take(&mut answer.place.down).into_iter();
        let (stay, go): (Vec<Down>, Vec<Down>) =
            down.partition(|down| but.contains(&down.reported));
        answer.place.down = stay;
        answer
            .let_go
            .extend(go.into_iter().map(|down| down.reported));
    }
}

/// The combinations `workflow` presses that do something in another state, or
/// are taken from the app in front in one without a recording.
fn taken(workflow: &Workflow, phases: &Phases) -> HashSet<String> {
    let presses = || workflow.triggers().filter(|exit| exit.on == On::Press);
    let is_idle = |state: u32| phases.idle(state) || phases.of(state).is_empty();
    let is_taken = |keys: &str| {
        let mut takes = presses().filter(|exit| !rules().ignores(exit) || is_idle(exit.from));
        takes.any(|other| {
            let named = other.keys;
            named.is_some_and(|named| crate::key_sides::identical_press(named, keys))
        })
    };
    let found = presses().filter_map(|exit| exit.keys.filter(|keys| is_taken(keys)));
    found.map(str::to_string).collect()
}

/// The starts of `workflow` whose key does nothing to its recording as it goes
/// up, however long it was down: the state each leaves, and its key.
fn only_starts(workflow: &Workflow, phases: &Phases) -> Vec<(u32, String)> {
    let starts = workflow.triggers().filter(|exit| {
        let by_its_key = matches!(exit.on, On::Press | On::Time);
        by_its_key && phases.idle(exit.from) && phase_after(exit, Phase::Idle) != Phase::Idle
    });
    let tapped = starts.filter(|exit| drives(workflow, *exit) == Drives::Tapped);
    tapped
        .filter_map(|exit| Some((exit.from, exit.keys?.trim().to_string())))
        .collect()
}

#[cfg(test)]
mod tests;
