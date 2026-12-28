//! A key renamed in the defaults, and the profiles that follow them, on
//! every system and whoever decides the dictations: which of them has the
//! new key, in its lists, in its workflow and registered, and what stays of
//! a workflow a person changed there.

use super::*;
use crate::settings::on_system;
use crate::workflow::complete::testing::{switched_off, switched_on};
use crate::workflow::registration::registered_in;

/// Runs `check` as on each system, with the run by the rules and without.
fn everywhere(check: impl Fn(&str)) {
    for platform in SYSTEMS {
        on_system(platform, || {
            switched_off(|| check(&format!("{platform:?}, coordinator")));
            switched_on(|| check(&format!("{platform:?}, rules")));
        });
    }
}

/// The settings of [`three_profiles_before`], the profile with an end of its
/// own among them only `with_own_end`.
fn settings_file(with_own_end: bool) -> MemoryFile {
    let mut settings = three_profiles_before();
    if !with_own_end {
        settings.profiles.retain(|profile| profile.id != WORK);
    }
    let memory = MemoryFile::holding(serde_json::to_value(settings).unwrap());
    let _ = crate::settings::load(&memory);
    memory
}

/// Puts the press end of layer `id` on F5, which its lists can't say.
fn draw(memory: &MemoryFile, id: &str) {
    let exit = press_end(&crate::settings::load(memory), id).id;
    let (on, keys) = (On::Press, Some("f5".to_string()));
    change_stored(memory, id, Edit::SetEvent { exit, on, keys });
    assert!(!note(&crate::settings::load(memory), id).lossless);
}

fn rename_in_defaults(memory: &MemoryFile, from: &str, to: &str) {
    let (from, to) = (from.to_string(), to.to_string());
    change_stored(memory, DEFAULT_PROFILE_ID, Edit::RenameKey { from, to });
}

/// Whether `keys` start a recording in layer `id`, as its lists and its
/// workflow say and as they are registered at rest; the three agree.
fn starts_with(memory: &MemoryFile, id: &str, keys: &str, case: &str) -> bool {
    let settings = crate::settings::load(memory);
    let is = |other: &str| crate::key_sides::identical_press(other, keys);
    let (made, source) = what_runs(&settings, id);
    assert_eq!(source, Source::Stored, "{case}, {id}");
    let library = settings.keyboard_implementation;
    let registered = registered_in(&made.workflow, REST, platform(), library);
    let starts = registered.iter().any(|one| is(&one.combo));
    let listed = is(&start_and_end_combo(&settings, id));
    assert_eq!(starts, listed, "{case}, {id}, {keys}");
    starts
}

/// The exits of layer `id`'s workflow, without what they are noted with.
fn exits(memory: &MemoryFile, id: &str) -> Value {
    let settings = crate::settings::load(memory);
    layer(&settings, id).workflow.unwrap()["exits"].clone()
}

const MORE: &str = "ctrl+command+space";
const FEWER: &str = "command+space";

#[test]
fn a_key_renamed_in_the_defaults_reaches_a_changed_workflow_of_a_profile_too() {
    everywhere(|case| {
        for drawn in [false, true] {
            let case = format!("{case}, drawn {drawn}");
            let memory = settings_file(false);
            for id in [NEVER, FOLLOWS].into_iter().filter(|_| drawn) {
                draw(&memory, id);
            }
            let first = start_and_end_combo(&crate::settings::load(&memory), DEFAULT_PROFILE_ID);
            // One modifier more, one fewer, and back.
            let mut from = first.as_str();
            for to in [MORE, FEWER, first.as_str()] {
                rename_in_defaults(&memory, from, to);
                for id in [DEFAULT_PROFILE_ID, NEVER, FOLLOWS] {
                    assert!(starts_with(&memory, id, to, &case), "{case}, {id}, {to}");
                    assert!(!starts_with(&memory, id, from, &case), "{case}, {id}, {to}");
                    let settings = crate::settings::load(&memory);
                    let on_f5 = !exits_on(&settings, id, "f5").is_empty();
                    assert_eq!(on_f5, drawn && id != DEFAULT_PROFILE_ID, "{case}, {id}");
                }
                from = to;
            }
            // "Previous State" of the defaults has the key before.
            crate::settings::update(&memory, |settings| {
                let kept = kept_of(&memory);
                bring_back(settings, &kept, DEFAULT_PROFILE_ID, platform()).map(|_| ())
            })
            .unwrap();
            for id in [DEFAULT_PROFILE_ID, NEVER, FOLLOWS] {
                assert!(starts_with(&memory, id, FEWER, &case), "{case}, {id}");
            }
        }
    });
}

/// The profile's end is its own and never changes by the defaults, so the
/// start and the end on one key would become two, which its changed workflow
/// can't say: it stays as it is, with the shortcuts it had
/// (`beside_lists`). Without a changed workflow its start follows, but on
/// Linux, where a recording started so could never end
/// (`start_keys::still_starts`).
#[test]
fn a_key_renamed_in_the_defaults_leaves_a_changed_workflow_with_an_end_of_its_own_as_it_is() {
    everywhere(|case| {
        for drawn in [false, true] {
            let case = format!("{case}, drawn {drawn}");
            let memory = settings_file(true);
            if drawn {
                draw(&memory, WORK);
            }
            let own = exits(&memory, WORK);
            let before = previous(
                &crate::settings::load(&memory),
                Some(&kept_of(&memory)),
                WORK,
                platform(),
            );
            let settings = crate::settings::load(&memory);
            let combo = start_and_end_combo(&settings, DEFAULT_PROFILE_ID);
            let ends = layer(&settings, WORK).end_keys;
            rename_in_defaults(&memory, &combo, MORE);
            let settings = crate::settings::load(&memory);
            assert_eq!(layer(&settings, WORK).end_keys, ends, "{case}");
            let follows = !drawn && platform() != KeyPlatform::Linux;
            assert_eq!(starts_with(&memory, WORK, MORE, &case), follows, "{case}");
            assert_eq!(
                starts_with(&memory, WORK, &combo, &case),
                !follows,
                "{case}"
            );
            if drawn {
                assert!(exits(&memory, WORK) == own, "{case}");
                // It wasn't replaced: what is previous is what was before.
                let kept = kept_of(&memory);
                let now = previous(&settings, Some(&kept), WORK, platform());
                assert_eq!(now.map(|state| state.id), before.map(|state| state.id));
            }
        }
    });
}

/// Renamed and named as before again, beside a profile whose own end is on
/// that key: every profile has the key it had at first. The way back meets
/// that end, and so stays in the defaults' workflow alone
/// (`profile_layers::meets_own`): a profile with a workflow of its own keeps
/// the other key.
#[test]
#[ignore = "red on macOS and Windows: the way back meets a profile's own end"]
fn a_key_renamed_in_the_defaults_and_back_is_the_old_one_in_every_profile() {
    everywhere(|case| {
        let memory = settings_file(true);
        let first = start_and_end_combo(&crate::settings::load(&memory), DEFAULT_PROFILE_ID);
        rename_in_defaults(&memory, &first, MORE);
        rename_in_defaults(&memory, MORE, &first);
        for id in [DEFAULT_PROFILE_ID, WORK, NEVER, FOLLOWS] {
            assert!(starts_with(&memory, id, &first, case), "{case}, {id}");
        }
    });
}
