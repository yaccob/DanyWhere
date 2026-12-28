//! Steps at random in the defaults and in a profile with shortcuts of its
//! own, held to a rule written down here on its own, by the workflow that
//! runs and never by the lists:
//!
//! - a step in the defaults leaves what a shortcut of the profile's own ends
//!   or cuts a recording with as it was;
//! - keys of the profile's own that sent no text to a language model send
//!   none after a step in the defaults, whichever shortcut has them now;
//!   nor does the plain command from outside after a key renamed or added
//!   there, unless the defaults' does; but "Previous State", which stores the
//!   lists as a whole, may bring a shortcut of another list onto them;
//! - a recording that some key ended still has one that does;
//! - no shortcut of the profile's own is left out for another on its press.

use super::*;
use crate::workflow::edit::Target;
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::Phase;

const KEYS: [&str; 6] = [
    "ctrl+f6",
    "ctrl+f7",
    "ctrl+f8",
    "ctrl+f9",
    "ctrl+f10",
    "ctrl+space",
];

/// An own shortcut of the profile: its list, id and keys.
type Own = (&'static str, String, String);

/// The profile's own shortcuts.
fn own_of(rig: &Rig) -> Vec<Own> {
    let profile = &rig.settings.profiles[0];
    let values = serde_json::to_value(&profile.values).unwrap();
    let mut own = Vec::new();
    for list in LISTS {
        for entry in values[list].as_array().unwrap() {
            let id = entry["id"].as_str().unwrap();
            let held = profile.own_entries.get(list);
            if held.is_some_and(|held| held.own.contains(id)) {
                let keys = entry["shortcut"].as_str().unwrap();
                own.push((list, id.to_string(), keys.to_string()));
            }
        }
    }
    own
}

/// What the profile did and does, as the rule reads it.
struct Seen {
    /// By own shortcut: what it ends or cuts with.
    does: Vec<(Own, Vec<String>)>,
    /// The own keys that send a text.
    sends: Vec<String>,
    /// The plain command sends, and the defaults' does.
    command: (bool, bool),
    /// Some key ends a recording.
    ends: bool,
    left_out: Vec<String>,
}

fn sends(exit: &crate::workflow::Exit) -> bool {
    let sending = [Action::PostProcess, Action::StartInstruction];
    exit.steps.iter().any(|step| sending.contains(&step.action))
}

fn command_sends(made: &Made) -> bool {
    let phases = crate::workflow::checks::phases_of(&made.workflow);
    made.workflow.exits.iter().any(|exit| {
        exit.on == On::Command
            && exit.keys.as_deref() == Some(crate::workflow::model::TOGGLE)
            && phases.get(&exit.from) == Some(&Phase::Text)
            && sends(exit)
    })
}

fn seen(rig: &Rig) -> Seen {
    let made = rig.runs(WORK);
    let on = |exit: &crate::workflow::Exit, keys: &str| {
        let own = exit.keys.as_deref().filter(|_| exit.on != On::Command);
        own.is_some_and(|own| crate::key_sides::identical_press(own, keys))
    };
    let own = own_of(rig);
    let does = own.iter().map(|own| {
        let mut does: Vec<String> = Vec::new();
        for exit in made.workflow.exits.iter().filter(|exit| on(exit, &own.2)) {
            let Some(origin @ (Origin::Ends(_) | Origin::Instructs { .. })) =
                made.origins.get(&exit.id)
            else {
                continue;
            };
            // After a spoken instruction, which another shortcut may bring.
            let after = |step: &Step| step.action == Action::PostProcessWithInstruction;
            if exit.steps.iter().any(after) {
                continue;
            }
            let said = format!("{origin:?}");
            if said.contains(&format!("\"{}\"", own.1)) {
                does.push(format!("{said} {:?}", exit.steps));
            }
        }
        does.sort();
        does.dedup();
        (own.clone(), does)
    });
    let does = does.collect();
    let mut sending: Vec<String> = own.iter().map(|own| own.2.clone()).collect();
    sending.retain(|keys| {
        let mut exits = made.workflow.exits.iter();
        exits.any(|exit| on(exit, keys) && sends(exit))
    });
    let ends = made.workflow.exits.iter().any(|exit| {
        exit.on != On::Command
            && exit.steps.iter().any(|step| step.action == Action::Insert)
            && on(exit, exit.keys.as_deref().unwrap_or_default())
    });
    let values = rig.values(WORK);
    let (_, left_out) = crate::workflow::from_lists::usable(&values);
    Seen {
        does,
        sends: sending,
        command: (
            command_sends(&made),
            command_sends(&rig.runs(DEFAULT_PROFILE_ID)),
        ),
        ends,
        left_out: own
            .iter()
            .map(|own| own.2.clone())
            .filter(|keys| {
                let lost = format!(":{keys}");
                left_out.iter().any(|out| out.reason.ends_with(&lost))
            })
            .collect(),
    }
}

/// What of the rule the step from `was` to `is` breaks.
fn broken(was: &Seen, is: &Seen) -> Vec<String> {
    let mut broken = Vec::new();
    for (own, does) in &was.does {
        let now = is.does.iter().find(|(now, _)| now == own);
        if now.map(|now| &now.1) != Some(does) {
            broken.push(format!("{own:?} did {does:?}, does {now:?}"));
        }
        if !was.sends.contains(&own.2) && is.sends.contains(&own.2) {
            broken.push(format!("{own:?}: its keys send now"));
        }
    }
    if !was.command.0 && is.command.0 && !is.command.1 {
        broken.push("the command sends now, the defaults' doesn't".to_string());
    }
    if was.ends && !is.ends {
        broken.push("no key ends a recording".to_string());
    }
    let new = |keys: &&String| !was.left_out.contains(keys);
    broken.extend(
        is.left_out
            .iter()
            .filter(new)
            .map(|k| format!("{k} left out")),
    );
    broken
}

fn any_list(numbers: &mut Numbers) -> &'static str {
    // An end twice as often as another.
    [
        "start_keys",
        "hold_keys",
        "end_keys",
        "end_keys",
        "instruction_keys",
    ][numbers.below(5)]
}

fn any_entry(numbers: &mut Numbers, list: &str, id: &str) -> Value {
    let posts = numbers.below(2) == 0;
    let keys = KEYS[numbers.below(KEYS.len())];
    entry(list, id, keys, &|end| end.post_processes = posts)
}

/// One step in layer `id`; what it was, and whether it went in.
fn step(
    rig: &mut Rig,
    numbers: &mut Numbers,
    id: &str,
    nr: usize,
    undos: &mut Vec<Edit>,
) -> String {
    let scope = || match id {
        DEFAULT_PROFILE_ID => Scope::Defaults,
        id => Scope::Profile { id: id.to_string() },
    };
    let (said, done) = match numbers.below(7) {
        0..=1 if id == DEFAULT_PROFILE_ID => {
            // As the page adds one: an end like one that is there.
            let made = rig.runs(id);
            let ends = |exit: &&crate::workflow::Exit| {
                exit.on == On::Press && exit.steps.iter().any(|s| s.action == Action::Insert)
            };
            let ends: Vec<_> = made.workflow.exits.iter().filter(ends).collect();
            let Some(like) = ends.get(numbers.below(ends.len().max(1))) else {
                return "no end to add one like".to_string();
            };
            let keys = KEYS[numbers.below(KEYS.len())];
            let edit = Edit::AddExit {
                from: Target::Circle(like.from),
                on: On::Press,
                keys: Some(keys.to_string()),
                ms: None,
                to: Target::Circle(like.to),
                steps: like.steps.clone(),
                like: Some(like.id.clone()),
            };
            let done = rig.edit(id, &edit).map(|undo| undos.extend(undo));
            (format!("add an end on {keys}"), done)
        }
        0..=1 => {
            let list = any_list(numbers);
            let added = any_entry(numbers, list, &format!("n{nr}"));
            let said = format!("add {added} to {list}");
            let value = with(&rig.values(id), list, added);
            let done = rig.store(|settings| {
                crate::profile_layers::set_value(settings, &scope(), list, value)
            });
            (said, done)
        }
        2..=3 => {
            let (from, to) = (KEYS[numbers.below(6)], KEYS[numbers.below(6)]);
            let done = rig.rename(id, from, to);
            let done = done.map(|undo| undos.extend(undo));
            (format!("rename {from} to {to}"), done)
        }
        4 => {
            let list = any_list(numbers);
            let values = serde_json::to_value(rig.values(id)).unwrap();
            let entries = values[list].as_array().unwrap();
            if entries.is_empty() {
                return "nothing to remove".to_string();
            }
            let entry = entries[numbers.below(entries.len())]["id"].clone();
            let entry = entry.as_str().unwrap().to_string();
            let done = rig.store(|settings| {
                crate::profile_layers::remove_entry(settings, &scope(), list, &entry)
            });
            (format!("remove {entry} of {list}"), done)
        }
        5 => match undos.pop() {
            Some(undo) => ("undo".to_string(), rig.edit(id, &undo).map(|_| ())),
            None => return "nothing to undo".to_string(),
        },
        _ => {
            let (kept, platform) = (rig.kept.clone(), rig.platform);
            let done = rig.store_made(MadeBy::Restored, |settings| {
                bring_back(settings, &kept, id, platform).map(|_| ())
            });
            ("previous state".to_string(), done)
        }
    };
    format!("{id}: {said}: {done:?}")
}

#[test]
fn no_step_in_the_defaults_changes_what_a_profile_s_own_keys_do() {
    let mut wrong: Vec<String> = Vec::new();
    let mut held = 0;
    for platform in SYSTEMS {
        for seed in 0..30u64 {
            let mut numbers = Numbers(0x5eed_2026_1227 + seed * 7919);
            let mut rig = Rig::on(platform);
            let mut said = Vec::new();
            let mut undos = [Vec::new(), Vec::new()];
            // The defaults' lists to begin with.
            for nr in 0..4 {
                let list = any_list(&mut numbers);
                let added = any_entry(&mut numbers, list, &format!("d{nr}"));
                said.push(format!("to begin with {added} in {list}"));
                let value = with(&rig.values(DEFAULT_PROFILE_ID), list, added);
                let _ = rig.store(|settings| {
                    crate::profile_layers::set_value(settings, &Scope::Defaults, list, value)
                });
            }
            // And two of the profile's own.
            for nr in 0..2 {
                let list = any_list(&mut numbers);
                let added = any_entry(&mut numbers, list, &format!("o{nr}"));
                said.push(format!("own to begin with {added} in {list}"));
                let value = with(&rig.values(WORK), list, added);
                let scope = Scope::Profile {
                    id: WORK.to_string(),
                };
                let _ = rig.store(|settings| {
                    crate::profile_layers::set_value(settings, &scope, list, value)
                });
            }
            for nr in 0..14 {
                match numbers.below(10) {
                    0 => {
                        let before = seen(&rig);
                        rig.restart();
                        said.push("restart".to_string());
                        wrong.extend(
                            broken(&before, &seen(&rig))
                                .into_iter()
                                .map(|rule| format!("{platform:?} {seed}: {rule}\n{said:#?}")),
                        );
                    }
                    1 => {
                        let id = [DEFAULT_PROFILE_ID, WORK, FOLLOWS][numbers.below(3)];
                        let before = seen(&rig);
                        rig.store(|settings| {
                            crate::profiles::switch_to(settings, id, false).map(|_| ())
                        })
                        .unwrap();
                        said.push(format!("switch to {id}"));
                        assert!(broken(&before, &seen(&rig)).is_empty(), "{said:#?}");
                    }
                    2..=4 => {
                        let done = step(&mut rig, &mut numbers, WORK, nr, &mut undos[1]);
                        said.push(done);
                    }
                    _ => {
                        let (before, was) = (rig.settings.clone(), seen(&rig));
                        let undos = &mut undos[0];
                        let done = step(&mut rig, &mut numbers, DEFAULT_PROFILE_ID, nr, undos);
                        // A start shortcut that goes leaves it to another.
                        let mut was = was;
                        was.command.0 |= !(done.contains(": rename") || done.contains(": add"));
                        if done.contains(": previous state") {
                            was.sends = own_of(&rig).into_iter().map(|own| own.2).collect();
                        }
                        said.push(done);
                        // The page asks before a changed workflow goes.
                        let asked = super::super::super::beside_lists::replaced;
                        if asked(&before, &rig.settings).iter().any(|id| id == WORK) {
                            continue;
                        }
                        held += usize::from(!was.does.is_empty());
                        wrong.extend(
                            broken(&was, &seen(&rig))
                                .into_iter()
                                .map(|rule| format!("{platform:?} {seed}: {rule}\n{said:#?}")),
                        );
                    }
                }
                if !wrong.is_empty() && wrong.len() > 40 {
                    panic!("{}", wrong[0]);
                }
            }
        }
    }
    assert!(held > 100, "only {held} steps met a shortcut of its own");
    assert!(wrong.is_empty(), "{}: {}", wrong.len(), wrong[0]);
}
