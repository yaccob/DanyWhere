//! Which combinations the system has to register while the run by the rules
//! decides (`transcription_coordinator::by_rules`): what a press does where
//! the workflow is now, and what is down. Nothing else is taken from the app
//! in front (`taken` under `keys` in `workflow-rules.json`).
//!
//! No rule stands here. [`KeysNow::at`] asks the evaluator of each key the
//! workflow names what its press would do in this very place
//! ([`Evaluator::pressed_exit`]), so a state that only waits for releases and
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
//! - while a recording shows in a state with a box for any other key, every
//!   key that writes or moves the cursor, alone and with ⇧
//!   ([`may_be_any_other`]); with ⌃, ⌥ or ⌘ a key stays the app's in front;
//! - in the Secure Input fallback the start shortcuts of rest during a
//!   recording: one of them is its way out where no end key gets through
//!   (`key_lock`).

use std::collections::BTreeMap;

use super::*;
use crate::key_combo::rules::{carries_fn_on_macos, may_be_any_other};
use crate::key_combo::{Key, Modifiers};
use crate::key_sides::{recorded_string, same_press};
use crate::workflow::decide::{binding_in_state, binding_of_other, is_binding_of_other};
use crate::workflow::evaluator::{Evaluator, Place};
use crate::workflow::keys::{kinds, normalized, of_kinds};
use crate::workflow::keys_at::StatePhase;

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
    /// Its press takes the box for any other key: a number of its own, the
    /// same in every place, for its binding.
    other: Option<u32>,
}

/// What a place needs registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeysNow {
    keys: Vec<KeyNow>,
    /// What is recorded there.
    phase: StatePhase,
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
            phase: evaluator.records(place.state),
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
        }
        if let Some(exit) = evaluator.other_exit(place) {
            found.put_others(evaluator, place, exit, platform);
        }
        found
    }

    /// Every key that takes `exit`, the box for any other key at `place`, also
    /// with the modifiers it is reported with there. They differ from each
    /// other, so they are compared with the keys before them alone.
    fn put_others(
        &mut self,
        evaluator: &Evaluator,
        place: &Place,
        exit: &Exit,
        platform: KeyPlatform,
    ) {
        let more = evaluator.modifiers_more(place, exit);
        let more = more.into_iter().map(of_kinds);
        let more: Vec<Modifiers> = std::iter::once(Modifiers::empty()).chain(more).collect();
        let named = self.keys.iter().map(|key| normalized(&key.combo));
        let mut there: HashSet<String> = named.collect();
        // Only on a main key the workflow names or that is down may a press be
        // anything else: the evaluator is asked of those alone, since a
        // recording waits for this list to begin.
        let main = |keys: &str| keys.trim().parse::<Hotkey>().ok()?.key;
        let names = evaluator.press_names();
        let known = names.iter().copied();
        let known = known.chain(place.down.iter().map(|down| down.keys.as_str()));
        let known = known.chain(self.keys.iter().map(|key| key.combo.as_str()));
        let asked: HashSet<Key> = known.filter_map(main).collect();
        let several = more.len() > 1;
        for hotkey in other_keys(platform) {
            let asks = hotkey.key.is_some_and(|key| asked.contains(&key));
            for more in &more {
                let modifiers = hotkey.modifiers | *more;
                let combo = recorded_string(
                    Hotkey {
                        modifiers,
                        ..hotkey
                    },
                    platform,
                );
                if asks && !evaluator.is_other_at(place, &combo) {
                    continue;
                }
                if (asks || several) && !there.insert(normalized(&combo)) {
                    continue;
                }
                let key = hotkey.key.map_or(0, |key| key as u32);
                self.keys.push(KeyNow {
                    other: Some(key * 256 + u32::from(kinds(modifiers))),
                    ..KeyNow::of(evaluator, exit, &combo)
                });
            }
        }
    }

    /// During a recording that belongs to no workflow: the combinations that
    /// end it, those down, and those of `rest`, which do nothing meanwhile.
    pub fn ending(combos: impl IntoIterator<Item = String>, held: &[String], rest: &Self) -> Self {
        let mut found = Self {
            keys: Vec::new(),
            phase: StatePhase::Text,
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
                other: None,
            });
        }
        for key in &rest.keys {
            found.put(KeyNow {
                types: key.types,
                ..KeyNow::only_down(&key.combo)
            });
        }
        found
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

    /// Without the keys that are taken as any other key.
    pub fn without_others(mut self) -> Self {
        self.keys.retain(|key| key.other.is_none());
        self
    }

    pub fn keys(&self) -> &[KeyNow] {
        &self.keys
    }

    /// What is recorded where these are registered.
    pub fn phase(&self) -> StatePhase {
        self.phase
    }

    /// Those `library` takes on `platform`; `today` says of a combination
    /// whether it is registered during a recording without this list, which
    /// is all Linux gets then, and everywhere all there is of the other
    /// combinations on a key that is down. `others`: whether any other key is
    /// taken there ([`takes_others`]).
    fn on<'a>(
        &'a self,
        platform: KeyPlatform,
        library: KeyboardImplementation,
        today: impl Fn(&str) -> bool + 'a,
        others: bool,
    ) -> impl Iterator<Item = &'a KeyNow> + 'a {
        let limited = self.phase != StatePhase::Idle && platform == KeyPlatform::Linux;
        self.keys
            .iter()
            .filter(move |key| key.registers(platform, library))
            .filter(move |key| {
                if key.other.is_some() {
                    return others;
                }
                let freely = !limited || key.is_only_down();
                (freely && !key.on_a_key_down) || today(&key.combo)
            })
    }

    fn of(&self, combo: &str) -> Option<&KeyNow> {
        // As it is written first: with any other key there are many.
        let mut keys = self.keys.iter();
        keys.find(|key| key.combo == combo).or_else(|| {
            let mut keys = self.keys.iter();
            keys.find(|key| identical_press(&key.combo, combo))
        })
    }

    /// Whether the press of `combo` ends the recording, and whether it cuts
    /// it for a spoken instruction.
    pub fn does(&self, combo: &str) -> (bool, bool) {
        let key = self.of(combo);
        key.map_or((false, false), |key| (key.ends, key.cuts))
    }
}

impl KeyNow {
    fn of(evaluator: &Evaluator, exit: &Exit, combo: &str) -> Self {
        let does = |action: Action| exit.steps.iter().any(|step| step.action == action);
        let cuts = does(Action::StartInstruction);
        Self {
            combo: combo.trim().to_string(),
            exit: Some(exit.id.clone()),
            secret_ms: does(Action::StartSecret).then(|| evaluator.hold_ms_after(exit)),
            ends: does(Action::StopRecording) && !cuts,
            cuts,
            types: exit.from == REST
                || (evaluator.ignores(exit) && evaluator.is_pressed_at_rest(combo)),
            on_a_key_down: false,
            other: None,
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
            other: None,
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
        library_takes(&self.combo, library)
            && (self.how(platform, library) != How::AtOnce
                || key_registration(&id, &self.combo, platform, library).registers())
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

/// The keys that count as any other key ([`may_be_any_other`]), alone and with
/// ⇧; on macOS those it reports with fn that way too, beside the bare ones, by
/// which its own shortcuts, that know no fn, take them.
fn other_keys(platform: KeyPlatform) -> impl Iterator<Item = Hotkey> {
    let never = crate::workflow::any_other_key::never(platform);
    let keys = Key::ALL.iter();
    let keys = keys.filter(move |key| may_be_any_other(**key) && !never.contains(key));
    keys.flat_map(move |key| {
        let with_fn = platform == KeyPlatform::Macos && carries_fn_on_macos(*key);
        let own = std::iter::once(Modifiers::empty()).chain(with_fn.then_some(Modifiers::FN));
        let sets = own.flat_map(|own| [own, own | Modifiers::SHIFT]);
        sets.map(|modifiers| Hotkey {
            modifiers,
            key: Some(*key),
        })
    })
}

/// Whether any other key can be taken during a recording of the workflow
/// `made`: only through the library that can give it back whatever is stuck
/// (`any_other_key::why_unheard`), and on Linux only where the workflow has
/// circles without a recording beside rest, as every end is there
/// ([`recording_bindings_of`]).
fn takes_others(
    made: &crate::workflow::Made,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> bool {
    crate::workflow::any_other_key::why_unheard(platform, library).is_none()
        && (platform != KeyPlatform::Linux || crate::workflow::states::has_states(&made.workflow))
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

/// `how`, with each of `registered` that is down, one of `held`, and stays
/// ([`keep_held`]) as it is registered ([`how`] of then, `was`).
pub fn keep_how(
    registered: &BTreeMap<String, ShortcutBinding>,
    was: &BTreeMap<String, How>,
    held: &[String],
    how: &mut BTreeMap<String, How>,
) {
    for (id, how) in how.iter_mut() {
        let down = registered.get(id).is_some_and(|one| {
            let mut held = held.iter();
            held.any(|keys| same_press(keys, &one.current_binding))
        });
        if down {
            *how = was.get(id).copied().unwrap_or_default();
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
    let others = takes_others(&kept.made, platform, library);
    for key in now.on(platform, library, today, others) {
        let keys = key.combo.trim().to_lowercase();
        if taken.iter().any(|other| same_press(other, &keys)) {
            log::debug!("{} is another shortcut's; left to it", key.combo);
            continue;
        }
        let named = known
            .iter()
            .find(|one| identical_press(&one.current_binding, &key.combo))
            .filter(|one| !wanted.contains_key(&one.id));
        let own = || {
            let name = normalized(&key.combo);
            let id = match key.other {
                Some(number) => binding_of_other(number),
                None => binding_in_state(&format!("key:{name}")),
            };
            binding(id, &key.combo)
        };
        let binding = named.cloned().unwrap_or_else(own);
        // The other keys differ from each other as it is.
        if key.other.is_none() {
            taken.push(keys);
        }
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
/// through (`way_out` under `guards` in `workflow-rules.json`). Without the
/// keys taken as any other key: whoever holds the keyboard for itself, such as
/// a password field, gets every key a person types.
pub fn with_way_out(
    mut wanted: BTreeMap<String, ShortcutBinding>,
    values: &ProfileValues,
    kept: &Kept,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> BTreeMap<String, ShortcutBinding> {
    wanted.retain(|id, _| !is_binding_of_other(id));
    for start in starts_of(values, kept) {
        let how = key_registration(&start.id, &start.current_binding, platform, library);
        let there =
            |one: &ShortcutBinding| same_press(&one.current_binding, &start.current_binding);
        if how.registers()
            && library_takes(&start.current_binding, library)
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
    let evaluator = Evaluator::of(&crate::workflow::complete::complete(&made.workflow));
    let mut known = registered_at_rest(values, made, platform, library);
    known.extend(recording_bindings_of(values, made, platform, library));
    let today = |combo: &str| {
        let mut known = known.iter();
        known.any(|one| identical_press(&one.current_binding, combo))
    };
    let mut heard = HashSet::new();
    for state in made.workflow.circle_numbers() {
        let place = Place {
            state,
            ..Place::rest()
        };
        let now = KeysNow::at(&evaluator, &place, &[], platform);
        heard.extend(
            now.on(
                platform,
                library,
                today,
                takes_others(made, platform, library),
            )
            .filter_map(|key| key.exit.clone()),
        );
    }
    heard
}
