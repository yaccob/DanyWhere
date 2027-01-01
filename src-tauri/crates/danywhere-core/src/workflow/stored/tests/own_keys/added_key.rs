//! A key a person added to a transition of the lists ("+ Key"), and then the
//! lists without the shortcut the transition stands for: the lists take their own
//! key alone, where it is pressed and where it is let go of, and no key of the
//! person's; on every system, with each library it has.

use super::*;
use crate::end_keys::EndChoice;
use crate::workflow::stored::refusal;
use crate::workflow::{Exit, REST};

const D: &str = DEFAULT_PROFILE_ID;
/// The end the lists lose, and its key.
const LOST: &str = "lost";
const KEY: &str = "ctrl+f6";
/// The same main key with another modifier.
const BESIDE: &str = "alt+f6";
const ADDED: &str = "ctrl+f5";
const MORE: &str = "ctrl+f4";

/// Changes the lists of the defaults as their commands do, but for what this
/// computer's system asks of one: the rigs are of every system.
fn change_lists(settings: &mut AppSettings, change: impl FnOnce(&mut ProfileValues)) {
    change(settings.default_values.as_mut().unwrap());
    crate::profile_layers::propagate(settings);
}

/// Each system with the end to lose, and with further shortcuts where `others`.
fn systems(others: bool) -> Vec<Rig> {
    use KeyboardImplementation::{HandyKeys, Tauri};
    let systems = [
        (KeyPlatform::Macos, HandyKeys),
        (KeyPlatform::Macos, Tauri),
        (KeyPlatform::Windows, HandyKeys),
        (KeyPlatform::Windows, Tauri),
        (KeyPlatform::Linux, Tauri),
    ];
    let rigs = systems.into_iter().map(|(platform, library)| {
        let mut rig = Rig::on(platform);
        rig.store(|settings| {
            settings.keyboard_implementation = library;
            change_lists(settings, |lists| {
                lists.end_keys.push(end(LOST, KEY));
                if others {
                    lists.start_keys.push(start("s2", "ctrl+f9"));
                    lists.hold_keys = vec![end("h", "ctrl+f8")];
                    lists.instruction_keys = vec![end("i", "ctrl+f3")];
                }
            });
            Ok(())
        })
        .unwrap();
        rig.restart();
        rig
    });
    rigs.collect()
}

fn named(rig: &Rig) -> String {
    format!(
        "{:?} {:?}",
        rig.platform, rig.settings.keyboard_implementation
    )
}

fn keys_of(exit: &Exit) -> Vec<String> {
    let keys = exit.triggers().filter_map(|key| key.keys);
    keys.map(str::to_string).collect()
}

fn exits(rig: &Rig, id: &str) -> Vec<Exit> {
    workflow_of(&rig.values(id)).exits
}

fn exit(rig: &Rig, id: &str, exit: &str) -> Option<Exit> {
    exits(rig, id).into_iter().find(|other| other.id == exit)
}

/// The press of the end [`LOST`] where a recording runs on without a key down,
/// and the release behind it.
fn press_and_release(rig: &Rig, id: &str) -> [Exit; 2] {
    let made = rig.runs(id);
    let exits = &made.workflow.exits;
    let lost = Origin::Ends(EndChoice::Key(LOST.to_string()));
    let releases = |circle: u32| {
        let out = made.workflow.exits_from(circle);
        out.filter(|exit| exit.on == On::Release)
            .collect::<Vec<_>>()
    };
    let press = exits
        .iter()
        .find(|exit| made.origins.get(&exit.id) == Some(&lost) && releases(exit.from).is_empty());
    let press = press.expect("setup: its press");
    let [release] = releases(press.to)[..] else {
        panic!("setup: one release");
    };
    [press.clone(), release.clone()]
}

fn set_keys(exit: &Exit, keys: &[&str]) -> Value {
    json!({ "op": "set_keys", "exit": exit.id, "keys": keys })
}

fn add(from: u32, on: &str, keys: &str, to: Value, does: &[&str]) -> Value {
    let steps: Value = does.iter().map(|step| json!({ "do": step })).collect();
    json!({ "op": "add_exit", "from": { "circle": from }, "on": on, "keys": keys, "to": to,
            "steps": steps, "like": null })
}

fn draw(rig: &mut Rig, id: &str, edits: Vec<Value>) {
    let edit = json!({ "op": "several", "edits": edits });
    let edit = serde_json::from_value(edit).unwrap();
    rig.edit(id, &edit).unwrap();
    rig.restart();
}

/// Takes the shortcut `gone` from the lists of the defaults, where no workflow
/// refuses it.
fn lose(rig: &mut Rig, gone: &str) -> Result<(), String> {
    let mut made = rig.settings.clone();
    change_lists(&mut made, |lists| {
        lists.start_keys.retain(|key| key.id != gone);
        for list in [
            &mut lists.hold_keys,
            &mut lists.end_keys,
            &mut lists.instruction_keys,
        ] {
            list.retain(|key| key.id != gone);
        }
    });
    if let Some(code) = refusal(&rig.settings, &made, rig.platform) {
        return Err(code);
    }
    rig.store(|settings| {
        *settings = made;
        Ok(())
    })?;
    rig.restart();
    Ok(())
}

/// Whether a recording begun with the start shortcut ends by a press of `keys`.
fn ends_by(rig: &Rig, id: &str, keys: &str) -> bool {
    let workflow = rig.runs(id).workflow;
    let mut position = Position::rest();
    let events = [
        Event::Press("ctrl+space"),
        Event::Release("ctrl+space"),
        Event::Press(keys),
        Event::Release(keys),
    ];
    let mut stops = false;
    for (nr, event) in events.into_iter().enumerate() {
        let ran = run::step(&workflow, &position, event, nr as u64 * 50);
        let mut steps = ran.taken.iter().flat_map(|exit| &exit.steps);
        stops |= steps.any(|step| step.action == Action::StopRecording);
        position = ran.position;
    }
    stops && position.circle == REST
}

/// The added key stays, first or second in the file, and it alone: what is left
/// of the transition is an end of its own, which no list has.
#[test]
fn a_key_added_to_an_end_stays_when_the_lists_lose_theirs() {
    let cases: [(&[&str], &[&str], &[&str]); 6] = [
        (&[KEY, ADDED], &[KEY, ADDED], &[ADDED]),
        (&[ADDED, KEY], &[ADDED, KEY], &[ADDED]),
        (&[KEY, ADDED, MORE], &[MORE, KEY, ADDED], &[MORE, ADDED]),
        // A key the release has beside them is no concern of the lists.
        (&[KEY, ADDED], &[ADDED, KEY, MORE], &[ADDED, MORE]),
        // Of two on one main key either name is enough for the release.
        (&[KEY, BESIDE], &[KEY, BESIDE], &[BESIDE]),
        (&[BESIDE, KEY], &[KEY], &[KEY]),
    ];
    for system in systems(false) {
        // Drawn in the defaults, and in a profile that follows their lists.
        for at in [D, FOLLOWS] {
            for (press, release, let_go) in cases {
                let name = format!("{} {at} {press:?} {release:?}", named(&system));
                let mut rig = Rig {
                    settings: system.settings.clone(),
                    kept: system.kept.clone(),
                    platform: system.platform,
                };
                let [pressed, released] = press_and_release(&rig, at);
                let edits = vec![set_keys(&pressed, press), set_keys(&released, release)];
                draw(&mut rig, at, edits);
                let was = rig.runs(at);
                lose(&mut rig, LOST).expect(&name);

                let now = rig.runs(at);
                let mut stay = press.to_vec();
                stay.retain(|keys| *keys != KEY);
                let lost = Origin::Ends(EndChoice::Key(LOST.to_string()));
                for before in &was.workflow.exits {
                    let is = now.workflow.exits.iter().find(|is| is.id == before.id);
                    let mut left = before.clone();
                    if before.id == pressed.id {
                        left.set_keys(stay.iter().map(|keys| keys.to_string()));
                    } else if before.id == released.id {
                        left.set_keys(let_go.iter().map(|keys| keys.to_string()));
                    } else if was.origins.get(&before.id) == Some(&lost) {
                        assert_eq!(is, None, "{name}: {}", before.id);
                        continue;
                    }
                    assert_eq!(is, Some(&left), "{name}: {}", before.id);
                }
                assert_eq!(now.workflow.exits.len(), exits(&rig, at).len());
                let own = Origin::Ends(EndChoice::OfBox(pressed.id.clone()));
                assert_eq!(now.origins.get(&pressed.id), Some(&own), "{name}");
                assert_eq!(
                    now.not_carried_out.get(&pressed.id),
                    was.not_carried_out.get(&pressed.id),
                    "{name}"
                );
                assert!(
                    ends_by(&rig, at, stay[0]),
                    "{name}: {} doesn't end",
                    stay[0]
                );
                assert!(!ends_by(&rig, at, KEY), "{name}: {KEY} still ends");
            }
        }
    }
}

/// The key goes wherever it is let go of or held after the press, and stays
/// where another transition still brings it.
#[test]
fn the_lists_key_goes_as_far_as_it_is_down_and_no_further() {
    for mut rig in systems(false) {
        let name = named(&rig);
        let [pressed, released] = press_and_release(&rig, D);
        // Held on, it is let go of one state further; there each key has a
        // release of its own, and this one lets its key through.
        let further = json!({ "new": 1 });
        let edits = vec![
            set_keys(&pressed, &[KEY, ADDED]),
            set_keys(&released, &[KEY, ADDED]),
            add(pressed.to, "time", KEY, further, &[]),
            json!({ "op": "set_keys", "keys": [KEY, ADDED] }),
        ];
        draw(&mut rig, D, edits);
        let mut held = exits(&rig, D).into_iter();
        let held = held.find(|exit| exit.on == On::Time && exit.from == pressed.to);
        let held = held.expect("setup: the hold time");
        let rest = || json!({ "circle": REST });
        let passes = json!({ "op": "set_steps", "exit": released.id,
                             "steps": [{ "do": "pass_key", "key": KEY }] });
        let edits = vec![
            add(held.to, "release", KEY, rest(), &[]),
            add(held.to, "release", ADDED, rest(), &[]),
            passes,
        ];
        draw(&mut rig, D, edits);
        let further = |rig: &Rig| {
            let mut out = exits(rig, D);
            out.retain(|exit| exit.from == held.to);
            out.iter().map(keys_of).collect::<Vec<_>>()
        };
        assert_eq!(further(&rig), [[KEY], [ADDED]], "setup");

        // The same with another way into the state on the lists' key.
        let mut brought = Rig {
            settings: rig.settings.clone(),
            kept: rig.kept.clone(),
            platform: rig.platform,
        };
        let there = json!({ "circle": pressed.to });
        let edits = vec![add(REST, "press", KEY, there, &[])];
        draw(&mut brought, D, edits);

        lose(&mut rig, LOST).expect(&name);
        for id in [&pressed.id, &released.id, &held.id] {
            assert_eq!(
                keys_of(&exit(&rig, D, id).unwrap()),
                [ADDED],
                "{name}: {id}"
            );
        }
        assert_eq!(further(&rig), [[ADDED]], "{name}");
        let passed = exit(&rig, D, &released.id).unwrap().steps[0].key.clone();
        assert_eq!(passed.as_deref(), Some(ADDED), "{name}");

        lose(&mut brought, LOST).expect(&name);
        assert_eq!(keys_of(&exit(&brought, D, &pressed.id).unwrap()), [ADDED]);
        for id in [&released.id, &held.id] {
            let keys = keys_of(&exit(&brought, D, id).unwrap());
            assert_eq!(keys, [KEY, ADDED], "{name}: {id}");
        }
        assert_eq!(further(&brought), [[KEY], [ADDED]], "{name}");
    }
}

/// So does one a person put in the place of the lists' in one state alone, where
/// the lists go on saying theirs.
#[test]
fn a_key_in_the_place_of_the_lists_stays_when_they_lose_theirs() {
    for mut rig in systems(true) {
        let name = named(&rig);
        let [pressed, released] = press_and_release(&rig, D);
        let edits = vec![set_keys(&pressed, &[ADDED]), set_keys(&released, &[ADDED])];
        draw(&mut rig, D, edits);
        let lists = rig.values(D).end_keys;
        assert!(lists.iter().any(|end| end.shortcut == KEY), "setup: {name}");
        lose(&mut rig, LOST).expect(&name);
        for id in [&pressed.id, &released.id] {
            let keys = keys_of(&exit(&rig, D, id).unwrap());
            assert_eq!(keys, [ADDED], "{name}: {id}");
        }
        assert!(ends_by(&rig, D, ADDED) && !ends_by(&rig, D, KEY), "{name}");
    }
}

/// What the person drew the transition to do otherwise doesn't keep the lists
/// from losing their key: it stays with the added one.
#[test]
fn an_end_drawn_otherwise_stays_with_the_added_key() {
    for mut rig in systems(false) {
        let [pressed, released] = press_and_release(&rig, D);
        let mut steps = pressed.steps.clone();
        for step in &mut steps {
            if step.action == Action::Insert {
                step.action = Action::Clipboard;
            }
        }
        let edits = vec![
            set_keys(&pressed, &[KEY, ADDED]),
            set_keys(&released, &[KEY, ADDED]),
            json!({ "op": "set_steps", "exit": pressed.id, "steps": steps }),
        ];
        draw(&mut rig, D, edits);
        let name = named(&rig);
        lose(&mut rig, LOST).expect(&name);
        let now = exit(&rig, D, &pressed.id).unwrap();
        assert_eq!((keys_of(&now), now.steps), (vec![ADDED.to_string()], steps));
    }
}

/// The lists lose no start, hold or instruction shortcut beside a drawing, so a
/// key added to one of its transitions stays too.
#[test]
fn a_key_added_to_a_start_hold_or_instruction_stays_since_the_lists_keep_theirs() {
    let lists = [("s2", "ctrl+f9"), ("h", "ctrl+f8"), ("i", "ctrl+f3")];
    for (id, keys) in lists {
        for system in systems(true) {
            for both in [[keys, ADDED], [ADDED, keys]] {
                let name = format!("{} {id} {both:?}", named(&system));
                let mut rig = Rig {
                    settings: system.settings.clone(),
                    kept: system.kept.clone(),
                    platform: system.platform,
                };
                let made = rig.runs(D);
                let of_it = made.workflow.exits.iter().filter(|exit| {
                    let stands = made.origins.contains_key(&exit.id);
                    stands && exit.on != On::Command && keys_of(exit) == [keys]
                });
                let edits: Vec<Value> = of_it.map(|exit| set_keys(exit, &both)).collect();
                assert!(!edits.is_empty(), "setup: {name}");
                draw(&mut rig, D, edits);
                let before = serde_json::to_value(&rig.settings).unwrap();
                let lost = lose(&mut rig, id);
                assert_eq!(
                    lost.err().as_deref(),
                    Some("workflow-stays:default"),
                    "{name}"
                );
                assert!(
                    before == serde_json::to_value(&rig.settings).unwrap(),
                    "{name}"
                );
            }
        }
    }
}
