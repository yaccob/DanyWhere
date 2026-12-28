//! What is registered while the run by the rules decides, held against
//! today's, in every situation a dictation has, with a key down still and
//! with none, and after another profile came to the front: neither more, which
//! the app in front would miss, nor less, which a dictation would.

use std::collections::{BTreeMap, BTreeSet};

use super::by_state::with_values;
use super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::workflow_states::{factory, Desk, WORK};
use super::*;
use crate::append_text::KeyPlatform;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::workflow::{stored, TOGGLE};

/// A profile whose keys are others than the defaults'.
const OTHER: &str = "other";
/// The longest a release waits, and more.
const SETTLED: u64 = 80;

/// Settings with the keys to play with.
struct Keys {
    name: String,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    settings: AppSettings,
    values: ProfileValues,
}

/// The factory's keys and the user's on each system with each library, each
/// with a profile that has the same and one that has the other's.
fn all_keys() -> Vec<Keys> {
    let mut all = Vec::new();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let plain = factory(platform, library);
            let factorys = ProfileValues::from_settings(&plain);
            let users = with_values(plain.clone(), platform, |values| {
                *values = crate::workflow::tests::users_keys::users_keys();
            });
            let mine = ProfileValues::from_settings(&users);
            let factory = with_values(plain, platform, |_| {});
            let both = [
                ("the factory's keys", factory, &factorys, &mine),
                ("the user's keys", users, &mine, &factorys),
            ];
            for (name, mut settings, values, others) in both {
                for (id, values) in [(WORK, values), (OTHER, others)] {
                    let change = |of: &mut ProfileValues| *of = values.clone();
                    let profile = crate::profiles::profile_for_test(&settings, id, id, change);
                    settings.profiles.push(profile);
                }
                stored::settle(&mut settings, platform, None);
                all.push(Keys {
                    name: format!(
                        "{name}, {} with {}",
                        system_name(platform),
                        library_name(library)
                    ),
                    platform,
                    library,
                    settings,
                    values: values.clone(),
                });
            }
        }
    }
    all
}

impl Keys {
    /// Today's flow and the one by the rules.
    fn both(&self) -> Both {
        let today = Desk::new(&self.settings, self.platform, self.library);
        let both = [today.clone(), today.by_rules()].map(|mut desk| {
            desk.may_be_taken_off = true;
            desk.busy = true;
            desk
        });
        Both {
            desks: both,
            way: Vec::new(),
        }
    }

    /// Each key of the lists, once.
    fn keys(&self) -> Vec<String> {
        let values = &self.values;
        let starts = values.start_keys.iter().map(|key| &key.shortcut);
        let lists = [
            &values.hold_keys,
            &values.end_keys,
            &values.instruction_keys,
        ];
        let others = lists.into_iter().flatten().map(|key| &key.shortcut);
        let keys: BTreeSet<&String> = starts.chain(others).collect();
        keys.into_iter().cloned().collect()
    }

    fn start(&self) -> String {
        self.values.start_keys[0].shortcut.clone()
    }
}

/// The two flows with the same keys.
#[derive(Clone)]
struct Both {
    desks: [Desk; 2],
    way: Vec<String>,
}

fn same_main_key(a: &str, b: &str) -> bool {
    let main = |keys: &str| keys.rsplit('+').next().unwrap_or(keys).to_string();
    main(a) == main(b)
}

impl Both {
    fn each(mut self, what: String, does: impl Fn(&mut Desk)) -> Self {
        for desk in &mut self.desks {
            does(desk);
            desk.until(desk.now + SETTLED);
        }
        self.way.push(what);
        self
    }
    fn press(self, keys: &str) -> Self {
        self.each(format!("{keys} ↓"), |desk| desk.press(keys))
    }
    fn release(self, keys: &str) -> Self {
        self.each(format!("{keys} ↑"), |desk| {
            desk.until(desk.now + 5);
            desk.release_after(0, keys);
        })
    }
    fn tap(self, keys: &str) -> Self {
        self.press(keys).release(keys)
    }
    fn holds(self) -> Self {
        self.each("held".into(), |desk| desk.until(desk.now + 400))
    }
    fn command(self) -> Self {
        self.each("toggle".into(), |desk| desk.commanded(TOGGLE))
    }
    fn profile(self, front: Option<&str>) -> Self {
        let name = front.unwrap_or("defaults");
        self.each(format!("to {name}"), |desk| desk.profile(front))
    }
    fn finish(self) -> Self {
        self.each("worked through".into(), |desk| {
            if matches!(desk.phase(), DictationPhase::Processing { .. }) {
                desk.finish();
            }
        })
    }
    /// What each flow carried out.
    fn did(&self) -> [Vec<String>; 2] {
        self.desks.clone().map(|mut desk| desk.did())
    }
}

/// The situations with these keys, by name.
fn situations(keys: &Keys) -> Vec<(String, Both)> {
    let mut found: Vec<(String, Both)> = Vec::new();
    let mut add = |name: &str, both: &Both| found.push((name.to_string(), both.clone()));
    let begin = keys.both();
    let all = keys.keys();
    let start = keys.start();
    add("rest", &begin);
    for key in &all {
        let down = begin.clone().press(key);
        add("a key of rest, a key down", &down);
        let held = down.holds();
        add("a key of rest, held", &held);
        add("a key of rest, let go of", &held.release(key));
    }
    let text = begin.clone().tap(&start);
    add("text", &text);
    let by_command = begin.clone().command();
    add("text by a command", &by_command);
    let mut at_work = Vec::new();
    for from in [&text, &by_command] {
        for key in &all {
            let down = from.clone().press(key);
            add("text, then a key down", &down);
            let up = down.clone().release(key);
            add("text, then a key", &up);
            at_work.extend([(down, Some(key)), (up, None)]);
            // Through the instruction.
            for end in all.iter().filter(|end| !same_main_key(end, key)) {
                let down = from.clone().tap(key).press(end);
                let up = down.clone().release(end);
                add("two keys in a recording, the second down", &down);
                add("two keys in a recording", &up);
                at_work.extend([(down, Some(end)), (up, None)]);
            }
        }
    }
    // Held, and ended by a command while the key is down.
    for key in &all {
        let held = begin.clone().press(key).holds();
        at_work.push((held.clone().command(), Some(key)));
        at_work.push((held.release(key), None));
    }
    let works = |both: &Both| {
        let mut desks = both.desks.iter();
        desks.all(|desk| matches!(desk.phase(), DictationPhase::Processing { .. }))
    };
    // Those that stand alike are played on once.
    let mut seen = BTreeSet::new();
    for (both, down) in at_work.into_iter().filter(|(both, _)| works(both)) {
        let stands = both
            .desks
            .each_ref()
            .map(|desk| (desk.keys(), desk.circle()));
        if !seen.insert((down.cloned(), stands)) {
            continue;
        }
        let still = match down {
            Some(_) => ", the end key down",
            None => "",
        };
        add(&format!("processing{still}"), &both);
        for key in &all {
            if down.is_some_and(|down| same_main_key(down, key)) {
                continue;
            }
            let pressed = both.clone().press(key);
            add(&format!("processing{still}, the next key down"), &pressed);
            if let Some(end) = down {
                let up = pressed.clone().release(end);
                add("processing, the next key down, the end key up since", &up);
            }
            let up = pressed.release(key);
            add(&format!("processing{still}, the next key tapped"), &up);
            add(
                &format!("worked through{still}, after the next key"),
                &up.finish(),
            );
        }
    }
    found
}

#[test]
fn what_is_registered_is_what_it_is_today() {
    let mut compared: BTreeMap<String, usize> = BTreeMap::new();
    let mut parted: BTreeMap<String, usize> = BTreeMap::new();
    let mut differs: BTreeMap<String, (usize, String)> = BTreeMap::new();
    for keys in all_keys() {
        for (name, both) in situations(&keys) {
            let fronts = [Some(None), Some(Some(WORK)), Some(Some(OTHER)), None];
            for front in fronts {
                // As it is, or once this profile came to the front.
                let (name, both) = match front {
                    Some(None) => (name.clone(), both.clone()),
                    Some(front) => (
                        format!("{name}, to {}", front.unwrap()),
                        both.clone().profile(front),
                    ),
                    None => (
                        format!("{name}, to other and back"),
                        both.clone().profile(Some(OTHER)).profile(None),
                    ),
                };
                let [was, did] = both.did();
                if was != did {
                    *parted.entry(name).or_default() += 1;
                    continue;
                }
                *compared.entry(name.clone()).or_default() += 1;
                let [today, new] = both.desks.each_ref().map(|desk| desk.keys());
                if today == new {
                    continue;
                }
                let without = |a: &[String], b: &[String]| {
                    let only = a.iter().filter(|key| !b.contains(key));
                    only.cloned().collect::<Vec<_>>()
                };
                let kind = format!(
                    "{name} | {} | only today {:?} | only new {:?}",
                    keys.name,
                    without(&today, &new),
                    without(&new, &today),
                );
                let way = both.way.join(", ");
                let (count, least) = differs.entry(kind).or_insert((0, way.clone()));
                *count += 1;
                if way.len() < least.len() {
                    *least = way;
                }
            }
        }
    }
    println!("situation | compared | the two did something else");
    for (name, count) in &compared {
        let parted = parted.get(name).copied().unwrap_or_default();
        println!("{name} | {count} | {parted}");
    }
    for (kind, (count, way)) in &differs {
        println!("DIFFERS {count} x {kind} | {way}");
    }
    assert!(differs.is_empty(), "{} kinds differ", differs.len());
}

/// The key that ended a dictation is down still: a key that starts begins the
/// next one, once the last is worked through, and at once where it is.
#[test]
fn a_start_key_counts_while_the_end_key_is_down() {
    let mut wrong = Vec::new();
    let mut played = 0;
    for keys in all_keys() {
        let all = keys.keys();
        let start = keys.start();
        for from in [keys.both().tap(&start), keys.both().command()] {
            for end in &all {
                let ended = from.clone().press(end);
                let is_over =
                    |desk: &Desk| matches!(desk.phase(), DictationPhase::Processing { .. });
                if !ended.desks.iter().all(is_over) {
                    continue;
                }
                for next in all.iter().filter(|next| !same_main_key(next, end)) {
                    for front in [None, Some(WORK), Some(OTHER)] {
                        for worked_first in [false, true] {
                            let mut both = ended.clone();
                            both = match front {
                                Some(front) => both.profile(Some(front)),
                                None => both,
                            };
                            both = match worked_first {
                                true => both.finish().press(next),
                                false => both.press(next).finish(),
                            };
                            both = both.holds().release(end);
                            for desk in &mut both.desks {
                                desk.until(desk.now + 400);
                            }
                            played += 1;
                            let [today, new] = both
                                .desks
                                .each_mut()
                                .map(|desk| (desk.did(), desk.reached(), desk.records()));
                            if today != new {
                                let way = both.way.join(", ");
                                wrong.push(format!(
                                    "{}: {way}\n    today {today:?}\n    new   {new:?}",
                                    keys.name
                                ));
                            }
                        }
                    }
                }
            }
        }
    }
    println!("{played} played, {} differ", wrong.len());
    wrong.iter().for_each(|wrong| println!("{wrong}"));
    assert!(played > 100, "only {played}");
    assert!(wrong.is_empty(), "{} differ", wrong.len());
}
