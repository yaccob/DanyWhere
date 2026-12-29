//! What is registered while the run by the rules decides, held against
//! today's, in every situation a dictation has, with a key down still and
//! with none, and after another profile came to the front: neither more, which
//! the app in front would miss, nor less, which a dictation would. What is
//! meant to differ is named with its reason ([`Meant`]), all else fails.

use std::collections::{BTreeMap, BTreeSet};

use super::by_state::with_values;
use super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::workflow_states::{doing, edited, ending, exit, exits, factory, Desk, REST_, TWO, WORK};
use super::*;
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::{AppSettings, KeyboardImplementation};
use crate::start_keys::StartKey;
use crate::workflow::{stored, Action, On, TOGGLE};

/// A profile whose keys are others than the defaults'.
const OTHER: &str = "other";
/// The longest a release waits, and more.
const SETTLED: u64 = 80;

/// Who decides, today's flow first. Each has its own settings and its own
/// steps: where the rules decide, a workflow is read complete, and the
/// coordinator doesn't know such ones.
const WHO: [DecidedBy; 2] = [DecidedBy::Coordinator, DecidedBy::Rules];

/// Settings with the keys to play with.
struct Keys {
    name: String,
    /// At rest, with the settings as each of [`WHO`] reads them.
    desks: [Desk; 2],
    values: ProfileValues,
    /// Those a box of one's own names, which no list has.
    drawn: Vec<String>,
}

/// The start key drawn beside the user's keys.
const DRAWN: &str = "ctrl+g";

/// The factory's keys, the user's and a few on each system with each library,
/// each with a profile that has the same and one that has others.
fn all_keys() -> Vec<Keys> {
    let mut all = Vec::new();
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let on = format!("{} with {}", system_name(platform), library_name(library));
            let [today, new] = WHO.map(|who| {
                who.while_it_decides(|| {
                    let desk = |(name, settings, values): (&str, AppSettings, ProfileValues)| {
                        let desk = Desk::new(&settings, platform, library);
                        let mut desk = match who {
                            DecidedBy::Rules => desk.by_rules(),
                            _ => desk,
                        };
                        desk.may_be_taken_off = true;
                        desk.busy = true;
                        (format!("{name}, {on}"), desk, values)
                    };
                    let settings = settings_with_profiles(platform, library).into_iter();
                    settings.map(desk).collect::<Vec<_>>()
                })
            });
            for ((name, today, values), (_, new, _)) in today.into_iter().zip(new) {
                let drawn = name.starts_with(OF_ONES_OWN);
                let drawn = drawn.then(|| DRAWN.to_string());
                all.push(Keys {
                    name,
                    desks: [today, new],
                    values,
                    drawn: drawn.into_iter().collect(),
                });
            }
        }
    }
    all
}

/// The user's keys and a start key a person drew.
const OF_ONES_OWN: &str = "a start of one's own";

/// Each of the lists of keys, by its name, as whoever decides reads them.
fn settings_with_profiles(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<(&'static str, AppSettings, ProfileValues)> {
    let plain = factory(platform, library);
    let users = with_values(plain.clone(), platform, |values| {
        *values = crate::workflow::tests::users_keys::users_keys();
    });
    let factory = with_values(plain, platform, |_| {});
    let key = |shortcut: &str| EndKey {
        id: format!("key_{shortcut}"),
        shortcut: shortcut.to_string(),
        ..EndKey::default()
    };
    // One that is held back, one that starts and ends, one that ends.
    let few = with_values(factory.clone(), platform, |values| {
        values.start_keys = vec![StartKey {
            id: "starts".to_string(),
            shortcut: "ctrl+space".to_string(),
        }];
        values.hold_keys = vec![key("ctrl+x")];
        values.end_keys = vec![key("ctrl+space"), key("f8")];
        values.instruction_keys.clear();
    });
    let of = ProfileValues::from_settings;
    let (factorys, mine, fews) = (of(&factory), of(&users), of(&few));
    let all = [
        ("the factory's keys", factory, &factorys, &mine),
        ("the user's keys", users.clone(), &mine, &factorys),
        ("few keys", few, &fews, &factorys),
        (OF_ONES_OWN, users, &mine, &factorys),
    ];
    all.map(|(name, mut settings, values, others)| {
        for (id, values) in [(WORK, values), (OTHER, others)] {
            let change = |of: &mut ProfileValues| *of = values.clone();
            let profile = crate::profiles::profile_for_test(&settings, id, id, change);
            settings.profiles.push(profile);
        }
        stored::settle(&mut settings, platform, None);
        if name == OF_ONES_OWN {
            let mut all = exits(&settings, platform).into_iter();
            let end = all.find(|exit| {
                let mut steps = exit.steps.iter();
                let cuts = |step: &crate::workflow::Step| step.action == Action::StartInstruction;
                exit.on == On::Press
                    && steps.any(|step| step.action == Action::StopRecording)
                    && !exit.steps.iter().any(cuts)
            });
            let start = exit(REST_, On::Press, DRAWN, TWO);
            let edits = vec![
                doing(start, &[Action::StartRecording]),
                ending(TWO, DRAWN, REST_, &end.expect("a press ends one")),
            ];
            settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        }
        (name, settings, values.clone())
    })
    .into()
}

impl Keys {
    /// Today's flow and the one by the rules.
    fn both(&self) -> Both {
        Both {
            desks: self.desks.clone(),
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
        let keys: BTreeSet<&String> = starts.chain(others).chain(&self.drawn).collect();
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
        for (who, desk) in WHO.into_iter().zip(&mut self.desks) {
            who.while_it_decides(|| {
                does(desk);
                desk.until(desk.now + SETTLED);
            });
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
    /// Whether the main key of `keys` is down.
    fn is_down(&self, keys: &str) -> bool {
        let mut down: Vec<&str> = Vec::new();
        for what in &self.way {
            if let Some(key) = what.strip_suffix(" ↓") {
                down.push(key);
            } else if let Some(key) = what.strip_suffix(" ↑") {
                down.retain(|down| *down != key);
            }
        }
        down.iter().any(|down| same_main_key(down, keys))
    }
    /// What each flow carried out.
    fn did(&self) -> [Vec<String>; 2] {
        self.desks.clone().map(|mut desk| desk.did())
    }
}

/// The situations with these keys, each handed to `looks` with its name: kept
/// all at once they take gigabytes.
fn situations(keys: &Keys, mut looks: impl FnMut(&str, &Both)) {
    let mut add = |name: &str, both: &Both| looks(name, both);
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
        let waits = both.command();
        add(&format!("processing{still}, a start by a command"), &waits);
        if let Some(end) = down {
            add(
                "processing, a start by a command, the end key up since",
                &waits.release(end),
            );
        }
    }
}

/// Why a combination may be registered by one of the two alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Meant {
    /// Only today's: it does nothing now, during a recording or while a start
    /// waits, and reaches the app in front.
    DoesNothingNow,
    /// Only the new one's: it, or another combination on its main key, is down,
    /// and stays taken until it goes up; or the app in front would get its
    /// repeats, and nobody would hear it go up.
    IsDown,
    /// Only the new one's: an end key with the modifiers of a combination that
    /// is down ends the recording as it does without them (`which_exit`).
    EndsWithItsModifiers,
}

/// Why `combo` may be registered `today` alone, or by the rules alone.
fn meant(new: &Desk, combo: &str, today: bool) -> Option<Meant> {
    let rules = &new.control.as_ref().expect("the rules decide").rules;
    if !today {
        if rules.has_down(combo) {
            return Some(Meant::IsDown);
        }
        let ends = rules.ends_with_modifiers_down(combo);
        return ends.then_some(Meant::EndsWithItsModifiers);
    }
    // At rest every key registered today does something.
    let at_rest = !new.records() && !rules.waits();
    (!at_rest && rules.means_nothing(combo)).then_some(Meant::DoesNothingNow)
}

/// What the situations with some keys came to.
#[derive(Default)]
struct Held {
    compared: BTreeMap<String, usize>,
    parted: BTreeMap<String, usize>,
    /// Not meant: how often, and the shortest way there.
    differs: BTreeMap<String, (usize, String)>,
    meant: BTreeMap<Meant, usize>,
}

impl Held {
    fn takes(&mut self, other: Self) {
        let add = |all: &mut BTreeMap<String, usize>, more: BTreeMap<String, usize>| {
            for (name, count) in more {
                *all.entry(name).or_default() += count;
            }
        };
        add(&mut self.compared, other.compared);
        add(&mut self.parted, other.parted);
        for (why, count) in other.meant {
            *self.meant.entry(why).or_default() += count;
        }
        // Each kind names whose keys it is of.
        self.differs.extend(other.differs);
    }

    fn of(keys: &Keys) -> Self {
        let mut held = Self::default();
        situations(keys, |name, both| {
            let fronts = [Some(None), Some(Some(WORK)), Some(Some(OTHER)), None];
            for front in fronts {
                // As it is, or once this profile came to the front.
                let (name, both) = match front {
                    Some(None) => (name.to_string(), both.clone()),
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
                    *held.parted.entry(name).or_default() += 1;
                    continue;
                }
                *held.compared.entry(name.clone()).or_default() += 1;
                let [today, new] = both.desks.each_ref().map(|desk| desk.keys());
                if today == new {
                    continue;
                }
                let mut without = |a: &[String], b: &[String], today: bool| {
                    let mut left = Vec::new();
                    for combo in a.iter().filter(|key| !b.contains(key)) {
                        match meant(&both.desks[1], combo, today) {
                            Some(why) => *held.meant.entry(why).or_default() += 1,
                            None => left.push(combo.clone()),
                        }
                    }
                    left
                };
                let (gone, more) = (without(&today, &new, true), without(&new, &today, false));
                if gone.is_empty() && more.is_empty() {
                    continue;
                }
                let kind = format!(
                    "{name} | {} | only today {gone:?} | only new {more:?}",
                    keys.name
                );
                let way = both.way.join(", ");
                let (count, least) = held.differs.entry(kind).or_insert((0, way.clone()));
                *count += 1;
                if way.len() < least.len() {
                    *least = way;
                }
            }
        });
        held
    }
}

#[test]
fn what_is_registered_is_what_it_is_today() {
    let mut all = Held::default();
    let mut keys = all_keys();
    // It takes long: with `DANYWHERE_ON` only where the name holds it, as in
    // "few keys, macos with tauri".
    let only = std::env::var("DANYWHERE_ON").unwrap_or_default();
    keys.retain(|keys| keys.name.contains(&only));
    // As many at once as leave others room on a computer.
    while !keys.is_empty() {
        let few: Vec<Keys> = keys.drain(..keys.len().min(3)).collect();
        std::thread::scope(|scope| {
            let each: Vec<_> = few
                .into_iter()
                .map(|keys| scope.spawn(move || Held::of(&keys)))
                .collect();
            for held in each {
                all.takes(held.join().unwrap());
            }
        });
    }
    println!("situation | compared | the two did something else");
    for (name, count) in &all.compared {
        let parted = all.parted.get(name).copied().unwrap_or_default();
        println!("{name} | {count} | {parted}");
    }
    for (why, count) in &all.meant {
        println!("MEANT {count} x {why:?}");
    }
    for (kind, (count, way)) in &all.differs {
        println!("DIFFERS {count} x {kind} | {way}");
    }
    assert!(all.differs.is_empty(), "{} kinds differ", all.differs.len());
    // Each reason is there for something.
    if only.is_empty() {
        assert_eq!(all.meant.len(), 3, "{:?}", all.meant);
    }
}

/// What a flow came to: what it carried out, what the app in front got, and
/// whether it records.
type Came = (Vec<String>, Vec<String>, bool);

impl Both {
    /// Plays on until nothing waits any more; what each came to.
    fn ends(self) -> (String, [Came; 2]) {
        let mut both = self.holds().finish().holds();
        let came = both.desks.each_mut();
        let came = came.map(|desk| (desk.did(), desk.reached(), desk.records()));
        (both.way.join(", "), came)
    }
}

/// Plays `ways` with all keys, and what came of it differently.
fn come_alike(ways: impl Fn(&Keys) -> Vec<Both>) {
    let (mut played, mut begun) = (0, 0);
    let mut wrong = Vec::new();
    for keys in all_keys() {
        for both in ways(&keys) {
            let (way, [today, new]) = both.ends();
            played += 1;
            begun += usize::from(today.2);
            if today != new {
                wrong.push(format!(
                    "{}: {way}\n    today {today:?}\n    new   {new:?}",
                    keys.name
                ));
            }
        }
    }
    println!(
        "{played} played, a dictation runs at the end of {begun} today, {} differ",
        wrong.len()
    );
    wrong.iter().for_each(|wrong| println!("{wrong}"));
    assert!(played > 100, "only {played}");
    assert!(wrong.is_empty(), "{} differ", wrong.len());
}

/// Each way a dictation ends with a key that is down still, with that key.
fn ended(keys: &Keys) -> Vec<(Both, String)> {
    let mut found = Vec::new();
    let is_over = |desk: &Desk| matches!(desk.phase(), DictationPhase::Processing { .. });
    let all = keys.keys();
    for from in [keys.both().tap(&keys.start()), keys.both().command()] {
        for end in &all {
            found.push((from.clone().press(end), end.clone()));
        }
    }
    for held in &all {
        found.push((keys.both().press(held).holds().command(), held.clone()));
    }
    found.retain(|(both, _)| both.desks.iter().all(is_over));
    found
}

/// The key that ended a dictation is down still: a key that starts begins the
/// next one, once the last is worked through, and at once where it is.
#[test]
fn a_start_key_counts_while_the_end_key_is_down() {
    come_alike(|keys| {
        let mut ways = Vec::new();
        for (ended, end) in ended(keys) {
            for front in [None, Some(WORK), Some(OTHER)] {
                let there = match front {
                    Some(front) => ended.clone().profile(Some(front)),
                    None => ended.clone(),
                };
                let next = keys.keys().into_iter();
                for next in next.filter(|next| !same_main_key(next, &end)) {
                    let first = there.clone().press(&next);
                    ways.push(first.clone().finish().release(&end));
                    ways.push(first.release(&end).finish());
                    ways.push(there.clone().finish().press(&next).release(&end));
                }
            }
        }
        ways
    });
}

/// A start waits for the last dictation, and another key is pressed, tapped or
/// held on: it does what it does today, and is the app's in front or not.
#[test]
fn another_key_while_a_start_waits_does_what_it_does_today() {
    come_alike(|keys| {
        let mut ways = Vec::new();
        for (ended, end) in ended(keys) {
            let by_a_key = ended.clone().release(&end).tap(&keys.start());
            let by_a_command = ended.clone().command();
            for next in keys.keys() {
                for waits in [&by_a_key, &by_a_command] {
                    let is_down = |keys: &str| waits.is_down(keys);
                    if is_down(&next) {
                        continue;
                    }
                    ways.push(waits.clone().tap(&next));
                    ways.push(waits.clone().press(&next));
                }
            }
        }
        ways
    });
}
