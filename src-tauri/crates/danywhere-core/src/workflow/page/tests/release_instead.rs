//! A box that waited for a key to go down waits for it to go up: every other
//! box still stands for its entry of the lists, and a change made to that entry
//! afterwards reaches it as it does where nobody touched the first box. Played
//! at every box of a new installation's workflow and of each template, as on
//! every system.

use std::collections::BTreeMap;

use super::taking_away::{Page, DEFAULTS, LIBRARIES, SYSTEMS};
use super::*;
use crate::settings::{on_system, KeyboardImplementation};
use crate::workflow::model::OTHER_KEY;
use crate::workflow::templates::Template;

/// A combination and a prompt no box has.
const KEY: &str = "ctrl+alt+f9";
const PROMPT: &str = "prompt_mail";

/// A change of an entry of the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Change {
    /// It gets another key.
    Key,
    /// Every entry on its key gets another one: Linux has no end on a key that
    /// starts nothing, so there an end's key changes with its start's.
    SharedKey,
    /// It post-processes with a prompt of its own.
    Prompt,
}

const CHANGES: [Change; 3] = [Change::Key, Change::SharedKey, Change::Prompt];

impl Change {
    /// `page` with the change made to `entry`, as it is stored; or the code it
    /// is refused with.
    fn made_to(
        self,
        page: &Page,
        entry: &ExitEntry,
        platform: KeyPlatform,
    ) -> Result<Page, String> {
        let before = &page.settings;
        let values = serde_json::to_value(values_of(before, &DEFAULTS)).unwrap();
        let entries = |list: &str| values[list].as_array().unwrap().clone();
        let mut its = entries(&entry.list).into_iter();
        let mut its = its.find(|one| one["id"] == *entry.id).unwrap();
        let mut next = page.copy();
        let settings = &mut next.settings;
        if self == Change::SharedKey {
            let lists = stored::LISTS.map(|list| {
                let mut entries = entries(list);
                let on_it = |one: &&mut Value| one["shortcut"] == its["shortcut"];
                for one in entries.iter_mut().filter(on_it) {
                    one["shortcut"] = json!(KEY);
                }
                (list, Value::Array(entries))
            });
            crate::profile_layers::set_default_values(settings, &lists)?;
        } else {
            if self == Change::Key {
                its["shortcut"] = json!(KEY);
            } else {
                its["post_processes"] = json!(true);
                its["prompt_id"] = json!(PROMPT);
            }
            crate::profile_layers::set_entry(settings, &DEFAULTS, &entry.list, &entry.id, its)?;
        }
        if let Some(code) = stored::refusal(before, settings, platform) {
            return Err(code);
        }
        stored::keep_changed(before, settings, platform);
        stored::settle(settings, platform, None);
        Ok(next)
    }
}

/// Boxes by their id.
pub(super) type Boxes = BTreeMap<String, EditableExit>;

pub(super) fn boxes(page: &Page) -> Boxes {
    let exits = page.reads().exits.into_iter();
    exits.map(|exit| (exit.id.clone(), exit)).collect()
}

/// `boxes` but `changed`.
fn others(boxes: &Boxes, changed: &str) -> Boxes {
    let mut others = boxes.clone();
    others.remove(changed);
    others
}

/// A new installation's workflow on `platform` and each template's, by name.
pub(super) fn workflows(
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Vec<(String, Page)> {
    let named = |name: &str| format!("{name} on {platform:?} {library:?}");
    let factory = Page::new(platform, library);
    let mut found = vec![(named("factory"), factory.copy())];
    for template in Template::ALL {
        let mut page = factory.copy();
        apply_template(&mut page.settings, &DEFAULTS, template, platform).unwrap();
        stored::settle(&mut page.settings, platform, None);
        found.push((named(&format!("{template:?}")), page));
    }
    found
}

/// Those of `boxes` that wait for a press which can be a release as well: "any
/// other key" can't.
pub(super) fn presses(boxes: &Boxes) -> impl Iterator<Item = &EditableExit> {
    boxes
        .values()
        .filter(|exit| exit.on == "press" && exit.keys.as_deref() != Some(OTHER_KEY))
}

/// `page` with `press` made a release of its key.
fn let_go(page: &Page, press: &EditableExit) -> Page {
    let mut now = page.copy();
    now.made(json!({ "op": "set_event", "exit": press.id, "on": "release", "keys": press.keys }));
    now
}

/// Runs `check` as on each system, beside each other.
pub(super) fn on_each_system(check: impl Fn(KeyPlatform) + Sync) {
    std::thread::scope(|scope| {
        for platform in SYSTEMS {
            let check = &check;
            scope.spawn(move || on_system(platform, || check(platform)));
        }
    });
}

#[test]
fn a_press_made_a_release_leaves_every_other_box_as_it_is_with_its_entry() {
    on_each_system(|platform| {
        for library in LIBRARIES {
            for (what, page) in workflows(platform, library) {
                let before = boxes(&page);
                assert!(presses(&before).next().is_some(), "{what}");
                for press in presses(&before) {
                    let is = others(&boxes(&let_go(&page, press)), &press.id);
                    let was = others(&before, &press.id);
                    assert_eq!(is, was, "{what}, {} of {:?}", press.id, press.keys);
                }
            }
        }
    });
}

/// At one box of each entry in each phase of a recording. The same
/// change of the lists beside the same workflow, a person's by its hold time
/// alone, says what it has to reach.
#[test]
fn a_change_of_an_entry_reaches_its_other_boxes_after_one_was_made_a_release() {
    on_each_system(|platform| {
        // How many boxes each change reached.
        let mut reached: BTreeMap<Change, usize> = BTreeMap::new();
        for (what, page) in workflows(platform, KeyboardImplementation::HandyKeys) {
            let mut beside = page.copy();
            beside.made(json!({ "op": "set_hold_ms", "ms": 700 }));
            let all = boxes(&page);
            let mut played: Vec<(&ExitEntry, &str)> = Vec::new();
            for press in presses(&all) {
                let Some(entry) = &press.entry else { continue };
                if played.contains(&(entry, &press.phase)) {
                    continue;
                }
                played.push((entry, &press.phase));
                let now = let_go(&page, press);
                let before = others(&all, &press.id);
                let its = |exit: &&EditableExit| exit.entry.as_ref() == Some(entry);
                let pressed = before.values().filter(its).any(|exit| exit.on == "press");
                for change in CHANGES {
                    let what = format!("{what}, {} by {entry:?}, {change:?}", press.id);
                    let plain = change.made_to(&beside, entry, platform);
                    let after = change.made_to(&now, entry, platform);
                    let (plain, after) = match (plain, after) {
                        (Ok(plain), Ok(after)) => (plain, after),
                        (Err(plain), Err(after)) => {
                            assert_eq!(after, plain, "{what}");
                            continue;
                        }
                        // Nobody presses the end's key any more, so its new
                        // one stands nowhere in the drawing.
                        (Ok(_), Err(after)) if change == Change::Key && !pressed => {
                            assert_eq!(after, "workflow-stays:default", "{what}");
                            continue;
                        }
                        (plain, after) => {
                            panic!("{what}: {:?}, beside it {:?}", after.err(), plain.err())
                        }
                    };
                    let (plain, after) = (boxes(&plain), boxes(&after));
                    for (id, was) in &before {
                        let (plain, after) = (&plain[id], &after[id]);
                        assert_eq!(after.keys, plain.keys, "{what}: {id}");
                        assert_eq!(after.steps, plain.steps, "{what}: {id}");
                        assert_eq!(after.entry, was.entry, "{what}: {id}");
                        if (&after.keys, &after.steps) != (&was.keys, &was.steps) {
                            *reached.entry(change).or_default() += 1;
                        }
                    }
                }
            }
        }
        for change in [Change::SharedKey, Change::Prompt] {
            assert!(reached.contains_key(&change), "{platform:?}: {change:?}");
        }
    });
}
