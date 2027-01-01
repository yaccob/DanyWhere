//! Which combinations the system has to register while the run by the rules
//! decides (`transcription_coordinator::by_rules`): what a press does where
//! the workflow is now, and what is down. Nothing else is taken from the app
//! in front (`taken` under `keys` in `workflow-rules.json`).
//!
//! No rule stands here. [`KeysNow::at`] asks the evaluator of each key the
//! workflow names what its press would do in this very place
//! ([`Evaluator::pressed_exit`]), so the key of a box that doesn't run there
//! stays with the app in front, and a state that only waits for releases and
//! a key pressed with a modifier that is still down come out as the run takes
//! them, and so does a key that leaves a secret recording as any other key and
//! begins one where that leads. While a start waits for the last dictation
//! nothing is recorded yet, and the place is the one it was asked for in, or
//! that of the workflow in front since: its keys stay registered, whatever has
//! asked, and none of them reaches the app in front. What a system or a
//! keyboard library can't do is asked where it is known
//! (`key_combo::registration`, [`library_takes`]):
//! - a key is held back from the app in front only where its exit begins a
//!   recording secretly, and only by handy-keys on macOS; elsewhere such a
//!   key is taken at once;
//! - at rest a key that types needs a modifier wherever it can't be handed
//!   back;
//! - on Linux a recording registers only what it could without this list.
//!
//! Beyond the exits of the state are registered:
//! - the combinations on a main key that is down, by what they do once it is
//!   up: whoever types the same key again quickly may be faster than the
//!   release, which waits for a bounce (`key_reports`), and during a
//!   recording whatever they do, since nobody may have heard that key go up,
//!   as far as they are registered then without this list;
//! - during a recording one that brings back the state it leads back to;
//! - while letting go of the keys that are down ends the recording, what is
//!   needed after that: the next dictation may begin before the release, which
//!   waits for a bounce, counts, and a key pressed before it, held on, is known
//!   to be down by then ([`KeysNow::put_next`]); but for a key a person types
//!   (`key_combo::rules::may_be_typed`), which stays with the app in front as
//!   long as it does nothing here: whoever dictates may type meanwhile. Once
//!   the release was reported and only waits for the bounce, that is over, and
//!   such a key is registered too ([`KeysNow::and_typed`]), unless it is held
//!   back there: here nothing is, and its tap would reach nobody;
//! - in the Secure Input fallback the start shortcuts of rest during a
//!   recording: one of them is its way out where no end key gets through
//!   (`key_lock`).

use std::collections::BTreeMap;

use super::*;
use crate::key_sides::{recorded_string, same_press, without_sides};
use crate::workflow::diagram::{reported_with, WorkflowDiagram, WorkflowState};
use crate::workflow::ends::ends_a_recording;
use crate::workflow::evaluator::{Down, Evaluator, Place};
use crate::workflow::keys::{normalized, of_kinds, Keys};
use crate::workflow::keys_at::StatePhase;
use crate::workflow::model::Trigger;

/// How a combination is registered with the keyboard library.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum How {
    /// As its binding's name says (`key_combo::registration`).
    #[default]
    ByName,
    /// Its press is taken from the app in front at once.
    AtOnce,
    /// Held back from the app in front until it is a tap or, after so many
    /// milliseconds, a hold.
    HeldBack(u64),
}

/// A combination the place needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyNow {
    pub combo: String,
    /// The exit its press takes; none for one that is only down, or that
    /// ends a recording that belongs to no workflow.
    pub exit: Option<String>,
    /// The hold time of a press whose recording begins secretly.
    pub secret_ms: Option<u64>,
    /// Its press ends the recording with its text.
    pub ends: bool,
    /// Its press goes on to the spoken instruction.
    pub cuts: bool,
    /// It is one of rest, where a key types as long as nothing says otherwise,
    /// also in a state that only ignores it.
    types: bool,
    /// Another combination on the main key of one that is down.
    on_a_key_down: bool,
}

/// What a place needs registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeysNow {
    keys: Vec<KeyNow>,
    /// What is recorded there.
    phase: StatePhase,
    /// Asked by the Secure Input fallback ([`Self::in_fallback`]).
    in_fallback: bool,
}

/// Whether the Secure Input fallback can ask the system for `combo`: it takes
/// the side off each modifier itself (`secure_input::plan_fallback_binding`).
fn fallback_takes(combo: &str, library: KeyboardImplementation) -> bool {
    let either_side = without_sides(combo, KeyPlatform::Macos);
    library_takes(either_side.as_deref().unwrap_or(combo), library)
}

/// `name` with each set of modifiers of `more` added, by kind.
pub fn with_more(name: &str, more: &[u8], platform: KeyPlatform) -> Vec<String> {
    let Ok(hotkey) = name.trim().parse::<Hotkey>() else {
        return Vec::new();
    };
    let with = |more: &u8| {
        let modifiers = hotkey.modifiers | of_kinds(*more);
        recorded_string(
            Hotkey {
                modifiers,
                ..hotkey
            },
            platform,
        )
    };
    more.iter().map(with).collect()
}

impl KeysNow {
    /// What `place` needs, where `held` are the combinations down as they were
    /// reported. `platform` says how modifiers are written.
    pub fn at(
        evaluator: &Evaluator,
        place: &Place,
        held: &[String],
        platform: KeyPlatform,
    ) -> Self {
        let mut found = Self {
            keys: Vec::new(),
            phase: place.recording.into(),
            in_fallback: false,
        };
        for keys in held {
            found.put(KeyNow::only_down(keys));
        }
        // Down again, they bring back the state that lasts while they are.
        for keys in evaluator.keys_of_the_origin(place) {
            found.put(KeyNow::only_down(keys));
        }
        let names = evaluator.press_names();
        let mut add = |place: &Place, combo: &str| {
            if let Some(exit) = evaluator.pressed_exit(place, combo, |_| false) {
                found.put(KeyNow::of(evaluator, exit, combo));
            }
        };
        for name in &names {
            add(place, name);
        }
        for name in &names {
            let Some(exit) = evaluator.pressed_exit(place, name, |_| false) else {
                continue;
            };
            for combo in with_more(name, &evaluator.modifiers_more(place, exit), platform) {
                add(place, &combo);
            }
        }
        for down in &place.down {
            let after = evaluator.let_go(place, &down.keys);
            for name in names.iter().filter(|name| same_key(name, &down.keys)) {
                add(&after, name);
            }
        }
        // Nobody may have heard that key go up: then the press of whatever
        // combination on it is for the recording, which its release may end.
        if found.phase != StatePhase::Idle {
            for down in &place.down {
                let on_it = names.iter().filter(|name| same_key(name, &down.keys));
                on_it.for_each(|name| found.put_on_a_key_down(name));
            }
            let after = evaluator.once_all_are_up(place);
            if !after.records() {
                let mut next = Self::at(evaluator, &after, &[], platform);
                next.keys.retain(|key| {
                    let typed = crate::key_combo::rules::may_be_typed(&key.combo, platform);
                    !typed || found.of(&key.combo).is_some()
                });
                found.put_next(&next);
            }
        }
        found
    }

    /// During a recording that belongs to no workflow: the combinations that
    /// end it, those down, and those of `rest`, which do nothing meanwhile.
    pub fn ending(combos: impl IntoIterator<Item = String>, held: &[String], rest: &Self) -> Self {
        let mut found = Self {
            keys: Vec::new(),
            phase: StatePhase::Text,
            in_fallback: false,
        };
        let held = held.iter().cloned().map(|combo| (combo, false));
        for (combo, ends) in held.chain(combos.into_iter().map(|combo| (combo, true))) {
            found.put(KeyNow {
                combo,
                exit: None,
                secret_ms: None,
                ends,
                cuts: false,
                types: false,
                on_a_key_down: false,
            });
        }
        found.put_next(rest);
        found
    }

    /// With every key of `next`, where the releases reported lead, also those a
    /// person types; but for one held back there on the machine the workflow
    /// was made with, whose tap would be lost here.
    pub fn and_typed(
        mut self,
        next: Option<Self>,
        made_with: Option<(u64, KeyPlatform, KeyboardImplementation)>,
    ) -> Self {
        if let (Some(mut next), Some((_, platform, library))) = (next, made_with) {
            next.keys
                .retain(|key| key.how(platform, library) == How::AtOnce);
            self.put_next(&next);
        }
        self
    }

    /// The keys of `next`, where the recording leads: here their press does
    /// what it does in this place, or nothing. One held back there is so here
    /// too, which holds back nothing while the recording shows: registered
    /// anew while it is down, its release would go unheard.
    fn put_next(&mut self, next: &Self) {
        let secret = self.phase == StatePhase::Secret;
        for key in &next.keys {
            let mut keys = self.keys.iter_mut();
            match keys.find(|one| identical_press(&one.combo, &key.combo)) {
                Some(there) if !secret => there.secret_ms = there.secret_ms.or(key.secret_ms),
                Some(_) => {}
                None => self.keys.push(KeyNow {
                    exit: None,
                    ends: false,
                    cuts: false,
                    ..key.clone()
                }),
            }
        }
    }

    /// `combo`, on the main key of one that is down: no key a person types.
    fn put_on_a_key_down(&mut self, combo: &str) {
        let mut keys = self.keys.iter_mut();
        match keys.find(|one| identical_press(&one.combo, combo)) {
            Some(there) if there.types => {
                there.types = false;
                there.on_a_key_down = true;
            }
            Some(_) => {}
            None => self.keys.push(KeyNow {
                on_a_key_down: true,
                ..KeyNow::only_down(combo)
            }),
        }
    }

    /// The first one of a combination stays.
    fn put(&mut self, key: KeyNow) {
        let there = |one: &KeyNow| identical_press(&one.combo, &key.combo);
        if !self.keys.iter().any(there) {
            self.keys.push(key);
        }
    }

    pub fn keys(&self) -> &[KeyNow] {
        &self.keys
    }

    /// What is recorded where these are registered.
    pub fn phase(&self) -> StatePhase {
        self.phase
    }

    /// The same as the Secure Input fallback asks the system for them.
    pub fn in_fallback(self) -> Self {
        Self {
            in_fallback: true,
            ..self
        }
    }

    /// Those `library` takes on `platform`; `today` says of a combination
    /// whether it is registered during a recording without this list, which
    /// is all Linux gets then, and everywhere all there is of the other
    /// combinations on a key that is down.
    fn on<'a>(
        &'a self,
        platform: KeyPlatform,
        library: KeyboardImplementation,
        today: impl Fn(&str) -> bool + 'a,
    ) -> impl Iterator<Item = &'a KeyNow> + 'a {
        let limited = self.phase != StatePhase::Idle && platform == KeyPlatform::Linux;
        self.keys
            .iter()
            .filter(move |key| match self.in_fallback {
                true => fallback_takes(&key.combo, library),
                false => library_takes(&key.combo, library),
            })
            .filter(move |key| key.registers(platform, library))
            .filter(move |key| {
                let freely = !limited || key.is_only_down();
                (freely && !key.on_a_key_down) || today(&key.combo)
            })
    }

    fn of(&self, combo: &str) -> Option<&KeyNow> {
        self.keys
            .iter()
            .find(|key| identical_press(&key.combo, combo))
    }

    /// Whether the press of `combo` ends the recording, and whether it cuts
    /// it for a spoken instruction.
    pub fn does(&self, combo: &str) -> (bool, bool) {
        let key = self.of(combo);
        key.map_or((false, false), |key| (key.ends, key.cuts))
    }
}

impl KeyNow {
    fn of(evaluator: &Evaluator, exit: Trigger, combo: &str) -> Self {
        let does = |action: Action| exit.steps.iter().any(|step| step.action == action);
        let cuts = does(Action::StartInstruction);
        Self {
            combo: combo.trim().to_string(),
            exit: Some(exit.name().into_owned()),
            secret_ms: does(Action::StartSecret).then(|| evaluator.hold_ms_after(exit)),
            ends: ends_a_recording(&exit),
            cuts,
            types: exit.from == REST
                || (evaluator.ignores(&exit) && evaluator.is_pressed_at_rest(combo)),
            on_a_key_down: false,
        }
    }

    /// One whose press does nothing by itself.
    fn only_down(combo: &str) -> Self {
        Self {
            combo: combo.to_string(),
            exit: None,
            secret_ms: None,
            ends: false,
            cuts: false,
            types: false,
            on_a_key_down: false,
        }
    }

    fn is_only_down(&self) -> bool {
        self.exit.is_none() && !self.ends
    }

    fn registers(&self, platform: KeyPlatform, library: KeyboardImplementation) -> bool {
        // A binding of rest, whose keys type, or one of another state.
        let id = match self.types {
            true => crate::start_keys::start_binding_id("workflow"),
            false => crate::workflow::decide::binding_in_state("workflow"),
        };
        self.how(platform, library) != How::AtOnce
            || key_registration(&id, &self.combo, platform, library).registers()
    }

    fn how(&self, platform: KeyPlatform, library: KeyboardImplementation) -> How {
        use crate::key_combo::registration::KeyRegistration::TapThrough;
        let id = crate::start_keys::hold_binding_id("workflow");
        let can = || key_registration(&id, &self.combo, platform, library) == TapThrough;
        match self.secret_ms.filter(|_| can()) {
            Some(ms) => How::HeldBack(ms),
            None => How::AtOnce,
        }
    }
}

/// How each of `wanted` is registered, by its id, while `now` says it; one
/// that isn't there goes by its name, as all do without it.
pub fn how(
    wanted: &BTreeMap<String, ShortcutBinding>,
    now: Option<&KeysNow>,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> BTreeMap<String, How> {
    let Some(now) = now else {
        return BTreeMap::new();
    };
    let dictations = wanted.values().filter(|one| is_a_dictations(&one.id));
    dictations
        .map(|one| {
            let key = now.of(&one.current_binding);
            let how = key.map_or(How::AtOnce, |key| key.how(platform, library));
            (one.id.clone(), how)
        })
        .collect()
}

/// Leaves in `wanted` and `how` each key whose binding one that is down, of
/// `held`, keeps ([`keep_held`]): under a binding named after itself. Two
/// profiles may have one entry of the lists on different keys, and the one in
/// front has its key at once, while the other's waits for its release.
pub fn beside_held(
    registered: &BTreeMap<String, ShortcutBinding>,
    held: &[String],
    wanted: &mut BTreeMap<String, ShortcutBinding>,
    how: &mut BTreeMap<String, How>,
) {
    for (id, down) in registered.iter().filter(|(id, _)| is_a_dictations(id)) {
        let keys = &down.current_binding;
        let is_down = held.iter().any(|held| same_press(held, keys));
        let another = |one: &ShortcutBinding| !same_press(&one.current_binding, keys);
        if !is_down || !wanted.get(id).is_some_and(another) {
            continue;
        }
        if let Some(other) = wanted.remove(id) {
            let own = own_binding(&other.current_binding);
            if let Some(as_other) = how.remove(id) {
                how.insert(own.id.clone(), as_other);
            }
            wanted.insert(own.id.clone(), own);
        }
    }
}

/// The binding of `combo` named after itself.
fn own_binding(combo: &str) -> ShortcutBinding {
    let id = format!("key:{}", normalized(combo));
    binding(crate::workflow::decide::binding_in_state(&id), combo)
}

/// `how`, with each of `registered` that is down, one of `held`, and stays
/// ([`keep_held`]) as it is registered ([`how`] of then, `was`), also under a
/// name another profile's keys don't have: registered anew it would lose what
/// its press was, and its release.
pub fn keep_how(
    registered: &BTreeMap<String, ShortcutBinding>,
    was: &BTreeMap<String, How>,
    held: &[String],
    how: &mut BTreeMap<String, How>,
) {
    let down = registered.iter().filter(|(_, one)| {
        let mut held = held.iter();
        held.any(|keys| same_press(keys, &one.current_binding))
    });
    for (id, _) in down {
        let was = was.get(id).copied().unwrap_or_default();
        // One that isn't there goes by its name.
        if was != How::ByName || how.contains_key(id) {
            how.insert(id.clone(), was);
        }
    }
}

/// Whether `binding` is registered alike by the two: one that goes by its
/// name is held back or taken at once by it.
pub fn alike(
    binding: &ShortcutBinding,
    a: How,
    b: How,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> bool {
    use crate::key_combo::registration::KeyRegistration::TapThrough;
    let by_name = |other: How| {
        let keys = &binding.current_binding;
        // The hold time it has by its name nobody knows here.
        other == How::AtOnce && key_registration(&binding.id, keys, platform, library) != TapThrough
    };
    match (a, b) {
        (How::ByName, How::ByName) => true,
        (How::ByName, other) | (other, How::ByName) => by_name(other),
        (a, b) => a == b,
    }
}

/// [`registered_now`] by the list `now`: the whole app's shortcuts among
/// `starting` as ever, which go before every key of a workflow, and beside
/// them what the list has. A combination keeps the binding it has in the
/// lists of `settings` in every state, or one named after itself, so that
/// another state takes nothing off that it needs too.
pub(super) fn registered(
    mut starting: Vec<ShortcutBinding>,
    settings: &AppSettings,
    recording: bool,
    now: &KeysNow,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    kept: &Kept,
) -> BTreeMap<String, ShortcutBinding> {
    let values = ProfileValues::from_settings(settings);
    starting.retain(|binding| !is_a_dictations(&binding.id));
    let cancel = settings.bindings.get(CANCEL).filter(|_| recording);
    let mut taken: Vec<String> = starting.iter().chain(cancel).map(keys_of).collect();
    let mut wanted: BTreeMap<String, ShortcutBinding> = starting
        .into_iter()
        .map(|binding| (binding.id.clone(), binding))
        .collect();
    let known = known(&values, kept, platform, library);
    let today = |combo: &str| {
        let mut known = known.iter();
        known.any(|one| identical_press(&one.current_binding, combo))
    };
    for key in now.on(platform, library, today) {
        let keys = key.combo.trim().to_lowercase();
        if taken.iter().any(|other| same_press(other, &keys)) {
            log::debug!("{} is another shortcut's; left to it", key.combo);
            continue;
        }
        let named = known
            .iter()
            .find(|one| identical_press(&one.current_binding, &key.combo))
            .filter(|one| !wanted.contains_key(&one.id));
        let own = || own_binding(&key.combo);
        let binding = named.cloned().unwrap_or_else(own);
        taken.push(keys);
        wanted.insert(binding.id.clone(), binding);
    }
    wanted
}

/// The bindings the lists have for the combinations of the workflow `kept`,
/// at rest and during a recording.
fn known(
    values: &ProfileValues,
    kept: &Kept,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<ShortcutBinding> {
    if !kept.runs {
        let mut known =
            crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys);
        known.extend(list_bindings(values, platform));
        return known;
    }
    let mut known = registered_at_rest(values, &kept.made, platform, library);
    known.extend(recording_bindings_of(values, &kept.made, platform, library));
    known
}

/// `wanted`, the fallback's during a recording of the workflow `kept`, with
/// the start shortcuts of rest: one is the way out where no end key gets
/// through (`way_out` under `guards` in `workflow-rules.json`).
pub fn with_way_out(
    mut wanted: BTreeMap<String, ShortcutBinding>,
    values: &ProfileValues,
    kept: &Kept,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> BTreeMap<String, ShortcutBinding> {
    for start in starts_of(values, kept) {
        let how = key_registration(&start.id, &start.current_binding, platform, library);
        let there =
            |one: &ShortcutBinding| same_press(&one.current_binding, &start.current_binding);
        if how.registers()
            && fallback_takes(&start.current_binding, library)
            && !wanted.values().any(there)
        {
            wanted.insert(start.id.clone(), start);
        }
    }
    wanted
}

/// The press exits of the workflow `made`, by their ids, that a press can
/// take on `platform` with `library` while the rules decide: those the list
/// has in their state with no key down ([`super::heard`] for this run).
pub fn heard(
    values: &ProfileValues,
    made: &crate::workflow::Made,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> HashSet<String> {
    let evaluator = Evaluator::of(&crate::workflow::complete::as_it_runs(&made.workflow));
    let mut known = registered_at_rest(values, made, platform, library);
    known.extend(recording_bindings_of(values, made, platform, library));
    let today = |combo: &str| {
        let mut known = known.iter();
        known.any(|one| identical_press(&one.current_binding, combo))
    };
    let mut heard = HashSet::new();
    let phases = crate::workflow::checks::phases_of(&made.workflow);
    for state in made.workflow.circle_numbers() {
        let ways = phases.of(state).iter().map(|phase| (*phase).into());
        let nobody_comes = phases.of(state).is_empty().then(Default::default);
        for recording in ways.chain(nobody_comes) {
            let place = Place {
                state,
                recording,
                ..Place::rest()
            };
            let now = KeysNow::at(&evaluator, &place, &[], platform);
            let keys = now.on(platform, library, today);
            heard.extend(keys.filter_map(|key| key.exit.clone()));
        }
    }
    heard
}

/// Where a key goes whose press does nothing and stays in its state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum IgnoredKeyGoes {
    /// To the app in front.
    ToApp,
    /// Nowhere, since it does something in another state.
    Caught,
    /// Nowhere, though it does nothing in any other: a state without a recording
    /// takes it.
    CaughtHere,
}

/// A press that does nothing and stays in its state, and what for.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct IgnoredKey {
    pub exit: String,
    pub keys: String,
    pub goes: IgnoredKeyGoes,
    pub keeps_off: Option<KeptOff>,
}

/// The end a press would be if it weren't drawn, by the keys that one is on, and
/// the key that has to be down for that.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
pub struct KeptOff {
    pub keys: String,
    pub while_down: String,
}

/// Each press of `workflow` that does nothing and stays in its state: it is
/// registered where `heard` ([`heard`]) has it, and else the app in front's.
pub fn ignored(
    workflow: &Workflow,
    diagram: &WorkflowDiagram,
    heard: &HashSet<String>,
) -> Vec<IgnoredKey> {
    let evaluator = Evaluator::of(&crate::workflow::complete::as_it_runs(workflow));
    let presses = || workflow.triggers().filter(|key| key.on == On::Press);
    let acts = |keys: &str| {
        let mut others = presses().filter(|other| !evaluator.ignores(other));
        others.any(|other| other.keys.is_some_and(|other| identical_press(other, keys)))
    };
    let of = |key: Trigger| IgnoredKey {
        exit: key.id.clone(),
        keys: key.keys.unwrap_or_default().to_string(),
        goes: match heard.contains(&*key.name()) {
            false => IgnoredKeyGoes::ToApp,
            true if acts(key.keys.unwrap_or_default()) => IgnoredKeyGoes::Caught,
            true => IgnoredKeyGoes::CaughtHere,
        },
        keeps_off: keeps_off(&evaluator, diagram, key),
    };
    let ignored = presses().filter(|key| evaluator.ignores(key));
    ignored.map(of).collect()
}

/// The end the press `key`, which does nothing, would be without its exit: with
/// the modifiers of a key that is down there, pressed with them, it would count
/// as another combination on its main key ([`Evaluator::modifiers_more`]).
fn keeps_off(evaluator: &Evaluator, diagram: &WorkflowDiagram, key: Trigger) -> Option<KeptOff> {
    let keys = key.keys?;
    let modifiers = of_kinds(Keys::of(keys)?.modifiers());
    let pressed = |state: &WorkflowState, down: &[String], with: Modifiers, keys: &str| {
        let down = down.iter().map(|keys| Down {
            keys: keys.clone(),
            reported: reported_with(keys, with),
            ..Down::default()
        });
        let place = Place {
            state: state.circle,
            recording: state.phase.into(),
            down: down.collect(),
            modifiers: u8::MAX,
            ..Place::rest()
        };
        evaluator.pressed_exit(&place, keys, |one| one.id == key.id)
    };
    // Whether pressed with those modifiers it counts as the key `down` somewhere.
    let can_be = |down: &str| {
        let reported = reported_with(down, modifiers);
        diagram.states.iter().any(|state| {
            let exit = pressed(state, &state.held, Modifiers::empty(), &reported);
            exit.is_some_and(|exit| exit.keys == Some(down) && !evaluator.ignores(&exit))
        })
    };
    let here = diagram.states.iter().filter(|one| one.circle == key.from);
    let mut down = here.flat_map(|state| state.held.iter().map(move |down| (state, down)));
    down.find_map(|(state, down)| {
        let end = pressed(state, std::slice::from_ref(down), modifiers, keys)?;
        (ends_a_recording(&end) && can_be(down)).then(|| KeptOff {
            keys: end.keys.unwrap_or_default().to_string(),
            while_down: down.clone(),
        })
    })
}
