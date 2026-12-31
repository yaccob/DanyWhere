//! A box added on the page that does what another one does (`AddExit` with
//! `like`): it works beside that one, on its own key.

use super::*;
use crate::end_keys::EndKey;
use crate::key_sides::identical_press;
use crate::start_keys::{Roles, StartKey};
use crate::workflow::decide::{of_exit, Decision};
use crate::workflow::edit::{LIKE, STANDS_FOR};
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::{phases_of, Phase};

const FIRST: &str = "ctrl+f9";
const NEW: &str = "ctrl+f1";

/// One key that starts and ends, whose end keeps the context back.
fn one_key() -> AppSettings {
    let mut settings = three_profiles();
    let defaults = settings.default_values.as_mut().unwrap();
    let start = crate::start_keys::StartKey {
        id: "one".to_string(),
        shortcut: FIRST.to_string(),
    };
    defaults.start_keys = vec![start];
    defaults.end_keys = vec![EndKey {
        id: "one_end".to_string(),
        shortcut: FIRST.to_string(),
        post_processes: true,
        send_collected_context: false,
        ..EndKey::default()
    }];
    defaults.hold_keys.clear();
    defaults.instruction_keys.clear();
    defaults.post_process_mode = crate::settings::PostProcessMode::WithInstructionKey;
    defaults.workflow = None;
    settle(&mut settings, platform(), None);
    settings
}

fn begin(settings: &AppSettings) -> crate::workflow::Exit {
    let workflow = workflow_of(&layer(settings, DEFAULT_PROFILE_ID));
    let mut presses = workflow
        .exits_from(REST)
        .filter(|exit| exit.on == On::Press);
    presses.next().expect("the start").clone()
}

fn added(
    from: Target,
    on: On,
    to: Target,
    steps: &[Step],
    like: Option<&crate::workflow::Exit>,
) -> Edit {
    Edit::AddExit {
        from,
        on,
        keys: Some(NEW.to_string()),
        ms: None,
        to,
        steps: steps.to_vec(),
        like: like.map(|exit| exit.id.clone()),
    }
}

fn change(settings: &mut AppSettings, edit: &Edit) {
    edit_layer(settings, DEFAULT_PROFILE_ID, edit, platform()).expect("the page takes it");
    settle(settings, platform(), None);
}

/// The bindings registered at rest for the start keys, with their keys.
fn at_rest(settings: &AppSettings, made: &Made) -> Vec<String> {
    let values = layer(settings, DEFAULT_PROFILE_ID);
    let starting = crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys);
    let mut keys: Vec<String> = crate::workflow::registration::at_rest_of(starting, &values, made)
        .into_iter()
        .map(|binding| binding.current_binding)
        .collect();
    keys.sort();
    keys
}

#[test]
fn a_second_start_key_leaves_the_first_one_its_key() {
    let mut settings = one_key();
    let first = begin(&settings);
    let (home, text) = (Target::Circle(REST), Target::Circle(first.to));
    let edit = added(home, On::Press, text, &first.steps, Some(&first));
    change(&mut settings, &edit);
    let (made, source) = what_runs(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(source, Source::Stored);
    assert_eq!(at_rest(&settings, &made), [NEW, FIRST]);
    // The first one gone, the second starts all the same.
    change(&mut settings, &Edit::RemoveExit { exit: first.id });
    let (made, _) = what_runs(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(at_rest(&settings, &made), [NEW]);
    // The only one again, it stands for the entry of the lists: a start
    // added like the command's, which starts as that entry does.
    let workflow = workflow_of(&layer(&settings, DEFAULT_PROFILE_ID));
    let mut commands = workflow
        .exits_from(REST)
        .filter(|exit| exit.on == On::Command);
    let command = commands.next().expect("a command starts").clone();
    let mut edit = added(home, On::Press, text, &command.steps, Some(&command));
    if let Edit::AddExit { keys, .. } = &mut edit {
        *keys = Some(FIRST.to_string());
    }
    change(&mut settings, &edit);
    let starts = Origin::Starts {
        binding_id: crate::start_keys::start_binding_id("one"),
    };
    let stands_for = standing_for(&settings, DEFAULT_PROFILE_ID, FIRST);
    assert!(stands_for.contains(&starts), "{stands_for:?}");
}

/// A key a person draws to record while it is held: let go of too soon it
/// discards, after its hold time it ends as the first key's press does.
#[test]
fn a_key_that_records_while_held_is_one_the_coordinator_holds() {
    let mut settings = one_key();
    let first = begin(&settings);
    let finish = press_end(&settings, DEFAULT_PROFILE_ID);
    let (home, new, long) = (Target::Circle(REST), Target::New(1), Target::New(2));
    let discard = [Step::of(Action::DiscardRecording)];
    let roles_with = |settings: &AppSettings, short: Edit| -> Roles {
        let mut settings = settings.clone();
        let edits = vec![
            added(home, On::Press, new, &first.steps, None),
            short,
            added(new, On::Time, long, &[], None),
            added(long, On::Release, home, &finish.steps, Some(&finish)),
        ];
        change(&mut settings, &Edit::Several { edits });
        let (made, _) = what_runs(&settings, DEFAULT_PROFILE_ID);
        let exits = made.workflow.exits_from(REST);
        let mine = exits.filter(|exit| exit.keys.as_deref() == Some(NEW));
        let id = mine.map(|exit| exit.id.clone()).next().expect("the box");
        crate::workflow::roles::roles_of(&made, &crate::workflow::decide::binding_of_exit(&id))
    };
    let only_held = roles_with(&settings, added(new, On::Release, home, &discard, None));
    assert!(
        only_held.start.is_none() && only_held.hold.is_some(),
        "{only_held:?}"
    );
    let text = Target::Circle(first.to);
    let tapped_too = roles_with(&settings, added(new, On::Release, text, &[], None));
    assert!(
        tapped_too.start.is_some() && tapped_too.hold.is_some(),
        "{tapped_too:?}"
    );
    // A key that only starts holds nothing.
    let start = added(home, On::Press, text, &first.steps, None);
    change(&mut settings, &start);
    let (made, _) = what_runs(&settings, DEFAULT_PROFILE_ID);
    for (binding, roles) in crate::workflow::roles::all(&made) {
        assert!(
            roles.start.is_some() && roles.hold.is_none(),
            "{binding}: {roles:?}"
        );
    }
}

#[test]
fn a_second_end_key_keeps_the_pieces_back_as_the_first_one_does() {
    let mut settings = one_key();
    let finish = press_end(&settings, DEFAULT_PROFILE_ID);
    assert!(finish.pieces.is_some(), "the end keeps the context back");
    let text = Target::Circle(finish.from);
    let phases = phases_of(&workflow_of(&layer(&settings, DEFAULT_PROFILE_ID)));
    assert_eq!(phases[&finish.from], Phase::Text);
    let home = Target::Circle(REST);
    let edit = added(text, On::Press, home, &finish.steps, Some(&finish));
    change(&mut settings, &edit);
    let workflow = workflow_of(&layer(&settings, DEFAULT_PROFILE_ID));
    let new = workflow
        .exits
        .iter()
        .find(|exit| exit.keys.as_deref() == Some(NEW));
    assert_eq!(new.unwrap().pieces, finish.pieces);
}

/// What is wrong with the keys drawn at rest whose boxes run (two on one key
/// don't): each has to be registered once, under the binding its box starts, and
/// to be drawn as heard. Only a
/// second key that records secretly like a hold shortcut, whose binding the
/// first one has, is drawn grey and takes nothing.
fn wrong_at_rest(settings: &AppSettings) -> Vec<String> {
    let (made, source) = what_runs(settings, DEFAULT_PROFILE_ID);
    if source != Source::Stored {
        return Vec::new();
    }
    let (made, _) = crate::workflow::stored::what_runs(made);
    let values = layer(settings, DEFAULT_PROFILE_ID);
    let starting = crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys);
    let registered = crate::workflow::registration::at_rest_of(starting, &values, &made);
    let library = settings.keyboard_implementation;
    let heard = crate::workflow::registration::heard(&values, &made, platform(), library);
    let presses = made.workflow.exits_from(REST);
    let (mut wrong, mut secret) = (Vec::new(), Vec::new());
    for exit in presses.filter(|exit| exit.on == On::Press) {
        let keys = exit.keys.as_deref().unwrap();
        let under = match of_exit(&made, exit).unwrap().into_iter().next() {
            Some(
                Decision::Start { binding_id }
                | Decision::StartSecret { binding_id }
                | Decision::StartInstruction { binding_id },
            ) => binding_id,
            other => panic!("{keys} starts nothing: {other:?}"),
        };
        let secretly = exit.steps[0].action == Action::StartSecret;
        if secretly && secret.contains(&under) {
            if registered
                .iter()
                .any(|one| identical_press(&one.current_binding, keys))
                || heard.contains(&exit.id)
            {
                wrong.push(format!("{keys} takes the key of {under}"));
            }
            continue;
        }
        if secretly {
            secret.push(under.clone());
        }
        let mine: Vec<&str> = registered
            .iter()
            .filter(|binding| identical_press(&binding.current_binding, keys))
            .map(|binding| binding.id.as_str())
            .collect();
        let of_that_id = registered.iter().filter(|one| one.id == under).count();
        if mine != [under.as_str()] || of_that_id != 1 || !heard.contains(&exit.id) {
            wrong.push(format!("{keys} starts {under}, registered {mine:?}"));
        }
    }
    wrong
}

/// Two start keys, a hold key and an end key.
fn some_keys() -> AppSettings {
    let mut settings = one_key();
    let defaults = settings.default_values.as_mut().unwrap();
    defaults.start_keys.push(StartKey {
        id: "two".to_string(),
        shortcut: "ctrl+f8".to_string(),
    });
    defaults.hold_keys = vec![EndKey {
        id: "held".to_string(),
        shortcut: "ctrl+f7".to_string(),
        ..EndKey::default()
    }];
    settle(&mut settings, platform(), None);
    settings
}

/// Starts added, moved to another key and taken away on the page in any
/// order, each like one that is there or like none: every key drawn at
/// rest starts what its box says.
#[test]
fn every_key_drawn_at_rest_starts_however_starts_are_added() {
    let (mut taken, mut wrong) = (0, Vec::new());
    for seed in 0..120 {
        let mut numbers = Numbers(0x5eed_2026_1224 * (seed + 1));
        let mut settings = some_keys();
        for step in 0..8 {
            let workflow = workflow_of(&layer(&settings, DEFAULT_PROFILE_ID));
            let presses: Vec<_> = workflow
                .exits_from(REST)
                .filter(|exit| exit.on == On::Press)
                .collect();
            if presses.is_empty() {
                break;
            }
            let one = presses[numbers.below(presses.len())].clone();
            let keys = Some(format!("ctrl+alt+f{}", 1 + numbers.below(12)));
            let edit = match numbers.below(6) {
                0 => Edit::RemoveExit { exit: one.id },
                1 => Edit::SetEvent {
                    exit: one.id,
                    on: On::Press,
                    keys,
                },
                choice => Edit::AddExit {
                    from: Target::Circle(REST),
                    on: On::Press,
                    keys,
                    ms: None,
                    to: Target::Circle(one.to),
                    like: (choice > 2).then(|| one.id.clone()),
                    steps: one.steps,
                },
            };
            let mut next = settings.clone();
            if edit_layer(&mut next, DEFAULT_PROFILE_ID, &edit, platform()).is_err() {
                continue;
            }
            settle(&mut next, platform(), None);
            settings = next;
            taken += 1;
            for fault in wrong_at_rest(&settings) {
                wrong.push(format!("seed {seed}, step {step}: {fault}"));
            }
        }
    }
    assert!(taken > 300, "the page took only {taken} changes");
    let some: Vec<_> = wrong.iter().take(4).collect();
    let count = wrong.len();
    assert!(count == 0, "{count} after {taken} changes: {some:#?}");
}

/// A workflow stored before a second start key had a binding of its own
/// notes the first one's entry for both. Read now, each starts, and what is
/// stored stays as it was.
#[test]
fn start_keys_stored_for_one_entry_are_told_apart() {
    let mut settings = one_key();
    let first = begin(&settings);
    let (home, text) = (Target::Circle(REST), Target::Circle(first.to));
    for keys in [NEW, "ctrl+f2"] {
        let mut edit = added(home, On::Press, text, &first.steps, Some(&first));
        if let Edit::AddExit { keys: of, .. } = &mut edit {
            *of = Some(keys.to_string());
        }
        change(&mut settings, &edit);
    }
    let defaults = settings.default_values.as_mut().unwrap();
    let mut stored = defaults.workflow.clone().unwrap();
    let noted = stored[STANDS_FOR].as_object_mut().unwrap();
    let entry = noted[&first.id].clone();
    let mut again = 0;
    for (id, origin) in noted.iter_mut().filter(|(id, _)| id.starts_with('w')) {
        assert_ne!(*id, first.id);
        *origin = entry.clone();
        again += 1;
    }
    assert_eq!(again, 2);
    defaults.workflow = Some(stored.clone());
    settle(&mut settings, platform(), None);
    assert_eq!(wrong_at_rest(&settings), Vec::<String>::new());
    let (made, source) = what_runs(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(source, Source::Stored);
    assert_eq!(at_rest(&settings, &made), [NEW, "ctrl+f2", FIRST]);
    let still = settings.default_values.as_ref().unwrap().workflow.clone();
    assert_eq!(still, Some(stored));
    // The first one gone, the entry goes to the next.
    change(&mut settings, &Edit::RemoveExit { exit: first.id });
    assert_eq!(wrong_at_rest(&settings), Vec::<String>::new());
    let (made, _) = what_runs(&settings, DEFAULT_PROFILE_ID);
    assert_eq!(at_rest(&settings, &made), [NEW, "ctrl+f2"]);
    let mut left = made.workflow.exits_from(REST);
    assert!(left.all(|exit| exit.on != On::Press || exit.extra.contains_key(LIKE)));
}
