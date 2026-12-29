//! What the page is told of a box taken away: every state and box that leaves
//! the picture with it, also where the workflow keeps them for a command from
//! outside.

use super::*;
use crate::workflow::complete::testing::{switched_off, switched_on};

/// [`each`] with the switch off and on.
fn each_way(check: impl Fn(Page) + Copy) {
    switched_off(|| each(check));
    switched_on(|| each(check));
}

impl Page {
    /// The states the picture shows, without rest.
    fn drawn_states(&self) -> BTreeSet<u32> {
        let view = view(&self.settings, &self.scope, self.platform, false).unwrap();
        let states = view.diagram.states.into_iter().map(|state| state.circle);
        states.filter(|circle| *circle != 0).collect()
    }
}

/// The release of the first start key that leads on to a recording a command
/// starts too.
fn tap(page: &Page) -> EditableExit {
    let exits = page.reads().exits;
    let commands = exits.iter().filter(|exit| exit.on == "command");
    let by_command: BTreeSet<u32> = commands.map(|exit| exit.to).collect();
    let mut releases = exits.iter().filter(|exit| exit.on == "release");
    let found = releases.find(|exit| {
        exit.from != 0 && exit.to != 0 && exit.from != exit.to && by_command.contains(&exit.to)
    });
    found.expect("a release into the recording").clone()
}

pub(super) fn told_of(told: &Told) -> (BTreeSet<u32>, BTreeSet<String>, ByCommand) {
    match told {
        Told::RemovedWith {
            circles,
            exits,
            by_command,
        } => (
            circles.iter().copied().collect(),
            exits.iter().cloned().collect(),
            by_command.clone(),
        ),
        _ => Default::default(),
    }
}

/// Seen in the app (2026-12-28): without the release that goes on, the state
/// it led to and the box that ends the recording there are out of the picture,
/// and the page said only that the change is saved. A command still starts
/// there, so the workflow has them, with the name a person gave.
#[test]
fn a_state_only_a_command_still_reaches_is_told_by_its_name_and_boxes() {
    each_way(|mut page| {
        let tap = tap(&page);
        page.made(
            json!({ "op": "set_circle_name", "circle": { "circle": tap.to },
                          "name": "Hands-free" }),
        );
        let boxes: BTreeSet<String> = page
            .reads()
            .exits
            .into_iter()
            .filter(|exit| exit.from == tap.to && exit.on != "command")
            .map(|exit| exit.id)
            .collect();
        let shown = page.drawn();
        let whole = page.holds();
        let done = page.remove(&tap.id).unwrap();
        assert!(!page.drawn_states().contains(&tap.to));
        let (circles, _, by_command) = told_of(&done.told);
        assert!(!circles.contains(&tap.to), "{:?}", done.told);
        assert!(by_command.circles.contains(&tap.to), "{:?}", done.told);
        let told: BTreeSet<String> = by_command.exits.into_iter().collect();
        assert!(boxes.intersection(&shown).count() > 0);
        assert!(boxes.intersection(&shown).all(|id| told.contains(id)));
        let named = page.reads().circle_names;
        assert!(named.iter().any(|one| one.name == "Hands-free"));
        let back = page.made(done.undo.unwrap());
        assert_eq!(back.told, Told::Changed);
        assert_eq!(page.holds(), whole);
    });
}

/// Whatever box goes, what else left the picture is told, and nothing that is
/// still there.
#[test]
fn whatever_leaves_the_picture_with_a_box_is_told() {
    each_way(whatever_leaves_is_told);
}

/// The same where ⌃Space starts and ⌃⇧Space holds, on one main key, and each
/// ends: a state that waits for the one to go up is no part of the other one's
/// box. Nothing is post-processed: an instruction would lead to both states
/// another way too.
#[test]
fn whatever_leaves_the_picture_is_told_with_two_starts_on_one_main_key() {
    let separate = Template::SeparateKeys;
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows] {
        let page = || {
            let mut page =
                Page::with_keys_of(separate, platform, KeyboardImplementation::HandyKeys);
            let values = page.settings.default_values.as_mut().unwrap();
            values.post_process_mode = crate::settings::PostProcessMode::Never;
            let mut end = values.end_keys[0].clone();
            end.id = "second".to_string();
            end.shortcut = values.hold_keys[0].shortcut.clone();
            values.end_keys.push(end);
            crate::profile_layers::propagate(&mut page.settings);
            stored::settle(&mut page.settings, platform, None);
            page
        };
        switched_off(|| whatever_leaves_is_told(page()));
        switched_on(|| whatever_leaves_is_told(page()));
    }
}

fn whatever_leaves_is_told(page: Page) {
    let (states, shown) = (page.drawn_states(), page.drawn());
    for exit in page.reads().exits {
        let mut after = page.copy();
        let done = after.remove(&exit.id).unwrap();
        let (circles, exits, by_command) = told_of(&done.told);
        let what = format!("{exit:?}: {:?}", done.told);

        let mut told: BTreeSet<u32> = circles.intersection(&states).copied().collect();
        told.extend(&by_command.circles);
        let left = after.drawn_states();
        let mut left: BTreeSet<u32> = states.difference(&left).copied().collect();
        // The release of the key the box itself pressed is part of it, but
        // not a state another box leads to as well.
        let all = page.reads().exits;
        let own = |id: u32| {
            let mut out = all.iter().filter(|one| one.from == id).peekable();
            let same = |one: &EditableExit| one.on == "release" && one.keys == exit.keys;
            let into = |one: &&EditableExit| one.on != "command" && one.to == id;
            let mut into = all.iter().filter(into);
            rests(&all, id)
                && out.peek().is_some()
                && out.all(same)
                && into.all(|one| one.id == exit.id)
        };
        assert!(!told.iter().any(|circle| own(*circle)), "{what}");
        let parts: BTreeSet<u32> = left.iter().copied().filter(|id| own(*id)).collect();
        left.retain(|circle| !parts.contains(circle));
        assert_eq!(told, left, "{what}");

        let mut told: BTreeSet<String> = exits.intersection(&shown).cloned().collect();
        told.extend(by_command.exits.iter().cloned());
        let mut left: BTreeSet<String> = shown.difference(&after.drawn()).cloned().collect();
        left.remove(&exit.id);
        left.retain(|id| {
            !all.iter()
                .any(|one| one.id == *id && parts.contains(&one.from))
        });
        assert_eq!(told, left, "{what}");

        let kept = after.reads();
        let is_there = |id: &String| kept.exits.iter().any(|exit| exit.id == *id);
        assert!(by_command.exits.iter().all(is_there), "{what}");
        assert!(!exits.iter().any(is_there), "{what}");
        let is_there = |circle: &u32| kept.circles.contains(circle);
        assert!(by_command.circles.iter().all(is_there), "{what}");
        assert!(!circles.iter().any(is_there), "{what}");
    }
}

/// Played in the app (2026-12-29): with the key that leads into a branch went
/// the state in which the same key leads out of it, and nobody was told.
#[test]
fn a_state_that_waits_for_the_same_key_behind_another_box_is_told() {
    const KEY: &str = "ctrl+alt+f9";
    each_way(|mut page| {
        let new = |n: u32| json!({ "new": n });
        let leads = |from: Value, on: &str, to: Value| {
            json!({ "op": "add_exit", "from": from, "on": on, "keys": KEY, "to": to,
                    "steps": [], "like": null })
        };
        let rest = json!({ "circle": 0 });
        page.made(json!({ "op": "several", "edits": [
            leads(rest.clone(), "press", new(0)),
            leads(new(0), "release", new(1)),
            leads(new(1), "press", new(2)),
            leads(new(2), "release", rest),
        ]}));
        let exits = page.reads().exits;
        let mut on_key = exits
            .iter()
            .filter(|exit| exit.keys.as_deref() == Some(KEY));
        let first = on_key.find(|exit| exit.from == 0).unwrap();
        let states = page.drawn_states();
        let done = page.remove(&first.id).unwrap();
        let left: BTreeSet<u32> = states.difference(&page.drawn_states()).copied().collect();
        assert_eq!(left.len(), 3, "{left:?}");
        assert_eq!(told_of(&done.told).0, left, "{:?}", done.told);
    });
}

/// The page with the user's keys as the defaults.
fn with_the_user_s_keys() -> Page {
    use crate::profiles::{ensure_profiles, ProfileValues};
    let mut page = Page::new(KeyPlatform::Macos, LIBRARIES[0]);
    let mut values = crate::workflow::tests::users_keys::users_keys();
    values.workflow = None;
    page.settings.default_values = None;
    page.settings.profiles = Vec::new();
    values.apply_to(&mut page.settings);
    page.settings.default_values = Some(ProfileValues::from_settings(&page.settings));
    ensure_profiles(&mut page.settings);
    stored::settle(&mut page.settings, page.platform, None);
    page
}

/// Another key for an end by a press: a state that waits for the new key's
/// release takes the place of the one that waited for the old one's. No box
/// went, so the page says that it is saved and no more, also where a command
/// from outside still leads to the old one, which no picture shows.
#[test]
fn another_key_for_an_end_is_told_as_saved_and_no_more() {
    let mut pages = vec![("the user's".to_string(), with_the_user_s_keys())];
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = Page::new(platform, library);
            // Linux takes no end on a key of its own: there the workflow is
            // changed as on another computer.
            if platform == KeyPlatform::Linux {
                page.platform = KeyPlatform::Windows;
            }
            pages.push((format!("{platform:?} {library:?}"), page));
        }
    }
    let mut wrong = Vec::new();
    for (name, page) in pages {
        let exits = page.reads().exits;
        let mut keys = BTreeSet::new();
        let ends = exits.iter().filter(|exit| {
            exit.on == "press" && exit.from != 0 && exit.to != 0 && rests(&exits, exit.to)
        });
        // One end of each key: a change of a workflow like the user's takes long.
        for end in ends.filter(|end| keys.insert(end.keys.clone())) {
            let done = page.copy().made(
                json!({ "op": "set_event", "exit": end.id, "on": "press", "keys": "ctrl+alt+f9" }),
            );
            if done.told != Told::Changed {
                wrong.push(format!("{name}, {:?}: {:?}", end.keys, done.told));
            }
        }
        assert!(!keys.is_empty(), "{name}: no end by a press");
    }
    let count = wrong.len();
    assert!(
        wrong.is_empty(),
        "{count} told of more:\n{}",
        wrong.join("\n")
    );
}
