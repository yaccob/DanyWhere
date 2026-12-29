//! Which keys DanyWhere still has during a recording once a box is gone: what
//! a press did before it does as long as its box is there, and it is
//! registered for that, on every system with either library.

use std::collections::{HashMap, HashSet, VecDeque};

use super::*;
use crate::key_combo::Hotkey;
use crate::key_sides::{identical_press, recorded_string};
use crate::workflow::complete::testing::{switched_off, switched_on};
use crate::workflow::complete::whole;
use crate::workflow::evaluator::{Evaluator, Happening, Origin, Place};
use crate::workflow::kept::{make, Kept};
use crate::workflow::keys::{kinds, same_key};
use crate::workflow::model::Workflow;
use crate::workflow::registration::by_state::KeysNow;
use crate::workflow::registration::{registered_now, At};
use crate::workflow::{Action, Exit, On};

/// `keys` as they are reported while the combinations `fingers` are down.
fn beside(keys: &str, fingers: &[String], platform: KeyPlatform) -> String {
    let read = |keys: &String| keys.parse::<Hotkey>().ok();
    let Ok(mut hotkey) = keys.parse::<Hotkey>() else {
        return keys.to_string();
    };
    for down in fingers.iter().filter_map(read) {
        hotkey.modifiers |= down.modifiers;
    }
    recorded_string(hotkey, platform)
}

/// A workflow as it runs, with the settings its keys are registered by.
struct Runs {
    settings: AppSettings,
    kept: Kept,
    evaluator: Evaluator,
    exits: HashSet<String>,
    platform: KeyPlatform,
    known: HashMap<Place, Vec<String>>,
}

impl Runs {
    fn of(page: &Page) -> Self {
        let mut settings = page.settings.clone();
        let library = settings.keyboard_implementation;
        let values = values_of(&settings, &page.scope).unwrap();
        values.apply_to(&mut settings);
        let kept = make(&values, 300, page.platform, library);
        assert!(kept.runs);
        let workflow: Workflow = whole(&kept.made.workflow);
        Self {
            settings,
            kept,
            evaluator: Evaluator::with_lists(&workflow, &values, page.platform),
            exits: workflow.exits.into_iter().map(|exit| exit.id).collect(),
            platform: page.platform,
            known: HashMap::new(),
        }
    }

    /// Whether `keys` come to DanyWhere at `place`.
    fn has(&mut self, place: &Place, keys: &str) -> bool {
        if !self.known.contains_key(place) {
            let held = place.down.iter().map(|down| down.reported.clone());
            let held: Vec<String> = held.collect();
            let now = KeysNow::at(&self.evaluator, place, &held, self.platform);
            let library = self.settings.keyboard_implementation;
            let is = registered_now(
                Vec::new(),
                &self.settings,
                false,
                At::State(&now),
                self.platform,
                library,
                &self.kept,
            );
            let is = is.into_values().map(|one| one.current_binding).collect();
            self.known.insert(place.clone(), is);
        }
        let is = &self.known[place];
        is.iter().any(|combo| identical_press(combo, keys))
    }

    /// Whether some press that starts a recording has the modifiers `keys` have
    /// beside those of `exit`.
    fn starts_with(&self, keys: &str, exit: &Exit) -> bool {
        let of = |keys: &str| keys.parse::<Hotkey>().map(|hotkey| kinds(hotkey.modifiers));
        let own = exit.keys.as_deref().and_then(|keys| of(keys).ok());
        let (Ok(all), Some(own)) = (of(keys), own) else {
            return false;
        };
        let mut starts = self.kept.made.workflow.exits.iter().filter(|exit| {
            let mut steps = exit.steps.iter();
            exit.on == On::Press
                && steps.any(|step| {
                    let action = &step.action;
                    matches!(action, Action::StartRecording | Action::StartInstruction)
                })
        });
        starts.any(|start| {
            let keys = start.keys.as_deref().unwrap_or_default();
            of(keys).is_ok_and(|start| own | start == all)
        })
    }

    /// The box a press of `keys` takes at `place`, none where it goes to the
    /// app in front.
    fn takes(&self, place: &Place, keys: &str) -> Option<&Exit> {
        self.evaluator.pressed_exit(place, keys, |_| false)
    }
}

/// `place` without what only the clock and a cancel go by.
fn plain(mut place: Place) -> Place {
    place.origin = Origin::default();
    place.quiet = 0;
    for down in &mut place.down {
        down.since_ms = 0;
    }
    place
}

/// Every press that does something else, or isn't registered any more, once
/// `removed` is gone, though its own box is still there: `before` and `after`
/// played side by side by every row of events with at most two keys down that
/// doesn't take `removed`. Those of the boxes `said` may be unregistered, and
/// out of the states `stuck` nothing leads on: the page tells of both.
fn lost(
    before: &mut Runs,
    after: &mut Runs,
    removed: &str,
    said: &HashSet<String>,
    stuck: &HashSet<u32>,
) -> Vec<String> {
    let names = before.evaluator.press_names().into_iter();
    let names: Vec<String> = names.map(String::from).collect();
    let start = (Place::rest(), Place::rest(), Vec::<String>::new());
    let mut known = HashSet::from([start.clone()]);
    let mut open = VecDeque::from([start]);
    let mut found = Vec::new();
    while let Some((one, other, fingers)) = open.pop_front() {
        let free = |keys: &&String| !fingers.iter().any(|down| same_key(down, keys));
        let pressed = names.iter().filter(free);
        let pressed: BTreeSet<String> = pressed
            .map(|keys| beside(keys, &fingers, before.platform))
            .collect();
        for keys in &pressed {
            let Some(exit) = before.takes(&one, keys).cloned() else {
                continue;
            };
            if exit.id == removed || !after.exits.contains(&exit.id) {
                continue;
            }
            // A press that only counts where the releases it waits for lead.
            let deferred = exit.from != one.state && !stuck.is_empty();
            if deferred || stuck.contains(&other.state) {
                continue;
            }
            let still = after.takes(&other, keys).map(|exit| exit.id.clone());
            // The instruction's key counted beside the modifiers of a start
            // that is gone, and none that is left has them.
            let of_the_start = !exit
                .keys
                .as_deref()
                .is_some_and(|own| identical_press(own, keys))
                && before.starts_with(keys, &exit)
                && !after.starts_with(keys, &exit);
            if still.is_none() && of_the_start {
                continue;
            }
            // A key no box does anything with any more is the app's in front
            // (`ignore` in the rules).
            let does_nothing = exit.to == exit.from && exit.steps.is_empty();
            if still.is_none() && does_nothing {
                continue;
            }
            if still.as_ref() != Some(&exit.id) {
                found.push(format!("{keys} at {one:?}: {still:?}, not {}", exit.id));
            } else if !said.contains(&exit.id) && before.has(&one, keys) && !after.has(&other, keys)
            {
                found.push(format!("{} on {keys} at {one:?}: not registered", exit.id));
            }
        }
        let mut events: Vec<Happening> = Vec::new();
        if fingers.len() < 2 {
            events.extend(pressed.into_iter().map(Happening::Press));
        }
        events.extend(fingers.iter().cloned().map(Happening::Release));
        events.extend(fingers.iter().cloned().map(Happening::Hold));
        if fingers.is_empty() {
            events.push(Happening::Command("toggle".to_string()));
        }
        for event in events {
            let did = before.evaluator.step(&one, &event, 0);
            let does = after.evaluator.step(&other, &event, 0);
            if did.taken.iter().any(|exit| exit == removed) || did.taken != does.taken {
                continue;
            }
            let mut fingers = fingers.clone();
            match &event {
                Happening::Press(keys) => fingers.push(keys.clone()),
                Happening::Release(keys) => fingers.retain(|down| down != keys),
                _ => {}
            }
            let next = (plain(did.place), plain(does.place), fingers);
            if known.insert(next.clone()) {
                open.push_back(next);
            }
        }
    }
    found
}

/// The boxes that don't work on Linux any more and that the page speaks of: it
/// registers no key for a recording alone, so a box whose key does nothing at
/// rest any more is drawn grey, or is told to have left the picture.
fn said(page: &Page, told: &Told) -> HashSet<String> {
    if page.platform != KeyPlatform::Linux {
        return HashSet::new();
    }
    let shown = view(&page.settings, &page.scope, page.platform, false).unwrap();
    let (_, _, by_command) = super::left_picture::told_of(told);
    let grey = shown.unregistered.into_iter();
    grey.chain(by_command.exits).collect()
}

/// The states no way leads to rest from, which the picture warns of.
fn stuck(page: &Page) -> HashSet<u32> {
    let keys_at = page.reads().keys_at.into_iter();
    let stuck = keys_at.filter(|at| !at.leads_to_rest);
    let stuck: HashSet<u32> = stuck.map(|at| at.circle).collect();
    let warns = ("no-way-to-rest".to_string(), false);
    assert!(stuck.is_empty() || page.hints().contains(&warns));
    stuck
}

/// Of every workflow DanyWhere brings along, whichever box goes. The third
/// template has the first one's keys and boxes, and only another step at an end.
#[test]
fn whichever_box_goes_no_other_key_is_registered_less_than_the_workflow_takes() {
    switched_on(|| {
        for template in [Template::OneKeyTapPostProcesses, Template::SeparateKeys] {
            each(|page| {
                let library = page.settings.keyboard_implementation;
                let mut page = Page::with_keys_of(template, page.platform, library);
                let values = values_of(&page.settings, &page.scope).unwrap();
                let made = crate::workflow::from_lists(&values, 300, page.platform, library);
                let extra = template.extra(&made).unwrap();
                page.made(serde_json::to_value(extra).unwrap());
                let mut before = Runs::of(&page);
                for exit in page.reads().exits {
                    if exit.on == "command" {
                        continue;
                    }
                    let mut without = page.copy();
                    let done = without.remove(&exit.id).unwrap();
                    let said = said(&without, &done.told);
                    let stuck = stuck(&without);
                    let mut now = Runs::of(&without);
                    let lost = lost(&mut before, &mut now, &exit.id, &said, &stuck);
                    let what = format!("{template:?}, {:?}, {library:?}", page.platform);
                    assert!(lost.is_empty(), "{what}, without {exit:?}: {lost:#?}");
                }
            });
        }
    });
}

/// One exit of a small workflow: its id, the state it leaves, its event, its
/// key, the state it leads to and its steps.
type Drawn<'a> = (&'a str, u32, &'a str, &'a str, u32, &'a [&'a str]);

const STARTS: &[&str] = &["start_recording"];
const CUTS: &[&str] = &["stop_recording", "recognize", "start_instruction"];
const ENDS: &[&str] = &["stop_recording", "recognize", "history", "insert"];
const SENDS: &[&str] = &[
    "stop_recording",
    "recognize",
    "post_process_with_instruction",
    "history",
    "insert",
];

fn small(drawn: &[Drawn]) -> Workflow {
    let exits: Vec<Value> = drawn
        .iter()
        .map(|(id, from, on, keys, to, steps)| {
            let steps: Vec<Value> = steps.iter().map(|step| json!({ "do": step })).collect();
            json!({ "id": id, "from": from, "on": on, "keys": keys, "to": to, "steps": steps })
        })
        .collect();
    let mut workflow = Workflow::new(300).to_json();
    workflow["exits"] = json!(exits);
    Workflow::from_json(&workflow).unwrap()
}

/// `workflow` once the box `exit` was taken away.
fn without(workflow: &Workflow, exit: &str) -> Workflow {
    use crate::workflow::edit::{apply, EditContext};
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let page = Page::new(platform, library);
    let values = values_of(&page.settings, &page.scope).unwrap();
    let lists = crate::workflow::from_lists(&values, 300, platform, library);
    let context = EditContext {
        checks: crate::workflow::CheckContext::new(platform, library),
        lists: &lists,
    };
    let edit = Edit::RemoveExit {
        exit: exit.to_string(),
    };
    apply(workflow, &edit, &context).unwrap().workflow
}

/// The box the last of `presses` takes in `workflow`, pressed one after the
/// other without letting go; as every system needs it registered.
fn taken(workflow: &Workflow, presses: &[&str]) -> Option<String> {
    let evaluator = Evaluator::of(workflow);
    let (last, first) = presses.split_last().unwrap();
    let mut place = Place::rest();
    for keys in first {
        let press = Happening::Press(keys.to_string());
        place = evaluator.step(&place, &press, 0).place;
    }
    let taken = evaluator.pressed_exit(&place, last, |_| false);
    for platform in SYSTEMS {
        let now = KeysNow::at(&evaluator, &place, &[], platform);
        let mut keys = now.keys().iter();
        let there = keys.any(|key| identical_press(&key.combo, last));
        assert_eq!(there, taken.is_some(), "{platform:?}: {last} registered");
    }
    // Where the coordinator decides, a recording's keys are registered by its
    // circle, on Linux those of rest alone.
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        for library in LIBRARIES {
            let now = crate::workflow::registration::registered_in(
                workflow,
                place.state,
                platform,
                library,
            );
            let there = now.iter().any(|one| identical_press(&one.combo, last));
            assert_eq!(there, taken.is_some(), "{platform:?}, {library:?}: {last}");
        }
    }
    taken.map(|exit| exit.id.clone())
}

/// Runs `check` with the switch off and on.
fn either_way(check: impl Fn()) {
    switched_off(&check);
    switched_on(&check);
}

/// ⌃F1 starts, and its release only leads on. Without that release ⌃F1 is
/// still down as ⇥ is pressed beside it: ⌃⇥ goes on to the instruction, and
/// not to the app in front.
#[test]
fn without_the_release_of_the_start_key_the_instruction_s_key_counts_beside_it() {
    either_way(|| {
        let workflow = small(&[
            ("starts", 0, "press", "ctrl+f1", 1, STARTS),
            ("up", 1, "release", "ctrl+f1", 2, &[]),
            ("cuts", 1, "press", "tab", 3, CUTS),
            ("ends", 1, "press", "f2", 0, ENDS),
            ("cuts-later", 2, "press", "tab", 3, CUTS),
            ("ends-later", 2, "press", "f2", 0, ENDS),
            ("sends", 3, "press", "f2", 0, SENDS),
        ]);
        let row = ["ctrl+f1", "ctrl+tab"];
        assert_eq!(taken(&workflow, &row).as_deref(), Some("cuts"));
        let workflow = without(&workflow, "up");
        assert!(!workflow.exits.iter().any(|exit| exit.id == "up"));
        assert_eq!(taken(&workflow, &row).as_deref(), Some("cuts"));
    });
}

/// ⌃F1 starts at rest and in a state F8 leads to. Without its box at rest it
/// still holds the recording begun in that state: ⌃⇥ beside it goes on to the
/// instruction, and ⌃F1 itself, which the recording ignores, stays taken from
/// the app in front.
#[test]
fn without_the_start_at_rest_the_keys_of_a_recording_begun_elsewhere_stay() {
    either_way(|| {
        let mut drawn = vec![
            ("starts", 0, "press", "ctrl+f1", 1, STARTS),
            ("dictate", 0, "press", "f8", 4, &[][..]),
            ("starts-there", 4, "press", "ctrl+f1", 1, STARTS),
            ("back", 4, "press", "f8", 0, &[]),
            ("up", 1, "release", "ctrl+f1", 2, &[]),
            ("cuts", 1, "press", "tab", 3, CUTS),
            ("nothing", 2, "press", "ctrl+f1", 2, &[]),
            ("ends", 2, "press", "f2", 0, ENDS),
            ("sends", 3, "press", "f2", 0, SENDS),
            ("command", 0, "command", "toggle", 2, STARTS),
        ];
        let workflow = small(&drawn);
        let row = ["f8", "ctrl+f1", "ctrl+tab"];
        assert_eq!(taken(&workflow, &row).as_deref(), Some("cuts"));
        let ignored = |workflow: &Workflow| {
            let evaluator = Evaluator::of(workflow);
            let toggle = Happening::Command("toggle".to_string());
            let place = evaluator.step(&Place::rest(), &toggle, 0).place;
            let press = Happening::Press("ctrl+f1".to_string());
            !evaluator.step(&place, &press, 0).to_app
        };
        assert!(ignored(&workflow));
        let after = without(&workflow, "starts");
        assert_eq!(taken(&after, &row).as_deref(), Some("cuts"));
        assert!(ignored(&after));
        // Where no other box does anything with it, it is the app's in front.
        drawn.retain(|(id, ..)| !["dictate", "starts-there", "back"].contains(id));
        assert!(ignored(&small(&drawn)));
        assert!(!ignored(&without(&small(&drawn), "starts")));
    });
}

/// ⌃F1 held goes on to a state ⇧F3 leads to as well, by ⌃F1 pressed beside it.
/// ⌃⇧F1 ends the recording there, so ⌃F1 comes only once ⇧ is up while F3 is
/// still down: a way a person can go, also without the hold time. So the boxes
/// behind it can happen still, and there is nothing to tell.
#[test]
fn a_way_that_needs_a_modifier_let_go_of_first_leads_on_without_the_hold_time() {
    either_way(|| {
        let workflow = small(&[
            ("starts", 0, "press", "ctrl+f1", 1, STARTS),
            ("held", 1, "time", "ctrl+f1", 2, &[]),
            ("up", 1, "release", "ctrl+f1", 0, &["discard_recording"]),
            ("starts-too", 0, "press", "shift+f3", 3, STARTS),
            ("beside", 3, "press", "ctrl+f1", 2, &[]),
            ("ends", 3, "press", "ctrl+shift+f1", 0, ENDS),
            ("held-ends", 2, "release", "ctrl+f1", 0, ENDS),
            ("cuts", 2, "press", "tab", 4, CUTS),
            ("sends", 4, "press", "f2", 0, SENDS),
        ]);
        let after = without(&workflow, "held");
        let gone = |exit: &&Exit| !after.exits.iter().any(|left| left.id == exit.id);
        let gone: Vec<&str> = workflow
            .exits
            .iter()
            .filter(gone)
            .map(|exit| exit.id.as_str())
            .collect();
        assert_eq!(gone, ["held"]);
        let row = |keys| taken(&after, &["shift+f3", keys]);
        assert_eq!(row("ctrl+shift+f1").as_deref(), Some("ends"));
        assert_eq!(row("ctrl+f1").as_deref(), Some("beside"));
        assert_eq!(
            taken(&after, &["shift+f3", "ctrl+f1", "tab"]).as_deref(),
            Some("cuts")
        );
    });
}

/// A start shortcut that only starts holds nothing: ⇥ beside it goes on to the
/// instruction with no modifier more, and ⌃⇥ is the app's in front, as ever.
#[test]
fn a_start_shortcut_that_only_starts_adds_no_modifiers_to_the_instruction_s_key() {
    either_way(|| {
        let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
        let page = Page::with_keys_of(Template::OneKeyAsSpoken, platform, library);
        let mut values = values_of(&page.settings, &page.scope).unwrap();
        values.workflow = None;
        values.hold_keys.clear();
        values.start_keys[0].shortcut = "ctrl+f1".to_string();
        for library in LIBRARIES {
            let made = crate::workflow::from_lists(&values, 300, platform, library);
            let workflow = made.workflow;
            let cuts = taken(&workflow, &["ctrl+f1", "tab"]).unwrap();
            let mut exits = workflow.exits.iter();
            let cuts = exits.find(|exit| exit.id == cuts).unwrap();
            let mut steps = cuts.steps.iter();
            assert!(steps.any(|step| step.action == Action::StartInstruction));
            assert_eq!(taken(&workflow, &["ctrl+f1", "ctrl+tab"]), None);
        }
    });
}
