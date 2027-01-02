//! What the page "Workflow" shows of a layer.

use std::collections::BTreeSet;
use std::path::Path;

use super::super::diagram::{WorkflowMoves, WorkflowTransition};
use super::super::view::{
    view, PieceRuleView, PiecesView, WorkflowKeysUnheard, WorkflowLeftOut, WorkflowView,
};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::profile_layers::Scope;
use crate::profiles::Profile;
use crate::settings::{get_default_settings_for, AppSettings, KeyboardImplementation, SystemFacts};
use crate::workflow::complete::testing::as_in_the_files;

fn profile(id: &str, settings: &AppSettings) -> Profile {
    let values = settings
        .default_values
        .clone()
        .unwrap_or_else(|| crate::profiles::ProfileValues::from_settings(settings));
    Profile::new(id, id, values)
}

pub(super) fn settings_on(platform: KeyPlatform) -> AppSettings {
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    // The factory values of `platform`, not of the system the test runs on.
    let factory = get_default_settings_for(&facts);
    crate::settings::loaded_for(&facts, serde_json::to_value(factory).unwrap())
}

fn of(settings: &AppSettings, scope: &Scope) -> WorkflowView {
    view(settings, scope, KeyPlatform::Macos, false).unwrap()
}

fn profile_scope(id: &str) -> Scope {
    Scope::Profile { id: id.to_string() }
}

#[test]
fn a_profile_with_the_defaults_keys_follows_their_workflow_and_one_with_its_own_doesn_t() {
    let mut settings = settings_on(KeyPlatform::Macos);
    settings.profiles.push(profile("same", &settings));
    let mut own = profile("own", &settings);
    own.values.end_keys.push(EndKey {
        id: "own_end".to_string(),
        shortcut: "f7".to_string(),
        ..EndKey::default()
    });
    let defaults = settings.default_values.clone().unwrap();
    crate::profile_layers::couple_equal(&mut own, &defaults);
    settings.profiles.push(own);
    crate::workflow::stored::settle(&mut settings, KeyPlatform::Macos, None);
    assert!(!of(&settings, &Scope::Defaults).follows_defaults);
    assert!(of(&settings, &profile_scope("same")).follows_defaults);
    assert!(!of(&settings, &profile_scope("own")).follows_defaults);
    assert_eq!(
        view(&settings, &profile_scope("gone"), KeyPlatform::Macos, false),
        None
    );
}

#[test]
fn the_pieces_rules_stand_once_for_the_whole_workflow() {
    let settings = settings_on(KeyPlatform::Macos);
    let shown = of(&settings, &Scope::Defaults);
    assert_eq!(
        shown.pieces,
        PiecesView {
            text: PieceRuleView {
                along: true,
                after: "disabled".to_string(),
            },
            context: PieceRuleView {
                along: true,
                after: "kept".to_string(),
            },
        }
    );
}

#[test]
fn an_end_that_sends_no_context_differs_from_the_workflow_s_pieces_in_its_exit() {
    let mut settings = settings_on(KeyPlatform::Macos);
    let mut values = settings.default_values.clone().unwrap();
    values.end_keys = vec![EndKey {
        id: "quiet".to_string(),
        shortcut: "f7".to_string(),
        post_processes: true,
        send_collected_context: false,
        ..EndKey::default()
    }];
    settings.default_values = Some(values);
    let shown = of(&settings, &Scope::Defaults);
    assert!(!shown.exit_pieces.is_empty());
    assert!(shown
        .exit_pieces
        .iter()
        .all(|exit| !exit.pieces.context.along && exit.pieces.text.along));
}

#[test]
fn an_entry_left_out_of_the_lists_says_why() {
    let mut settings = settings_on(KeyPlatform::Macos);
    let mut values = settings.default_values.clone().unwrap();
    values.end_keys = vec![
        EndKey {
            id: "a".to_string(),
            shortcut: "shift+return".to_string(),
            ..EndKey::default()
        },
        EndKey {
            id: "b".to_string(),
            shortcut: "shift+return".to_string(),
            ..EndKey::default()
        },
        EndKey {
            id: "c".to_string(),
            shortcut: "ctrl+nonsense".to_string(),
            ..EndKey::default()
        },
    ];
    settings.default_values = Some(values);
    assert_eq!(
        of(&settings, &Scope::Defaults).left_out,
        vec![
            WorkflowLeftOut::Twice {
                list: "end".to_string(),
                keys: "shift+return".to_string(),
            },
            WorkflowLeftOut::Unreadable {
                list: "end".to_string(),
                keys: "ctrl+nonsense".to_string(),
            },
        ]
    );
    assert_eq!(
        WorkflowLeftOut::of("keys-overlap:ctrl+space:ctrl_left+space"),
        WorkflowLeftOut::Overlap {
            first: "ctrl+space".to_string(),
            keys: "ctrl_left+space".to_string(),
        }
    );
    assert_eq!(
        WorkflowLeftOut::of("something-new"),
        WorkflowLeftOut::Other {
            reason: "something-new".to_string(),
        }
    );
}

#[test]
fn a_press_this_system_doesn_t_register_is_named_and_stays_in_the_drawing() {
    // F8 alone holds on Windows with handy-keys, which registers no key
    // without Ctrl, Alt or Win there.
    let mut settings = settings_on(KeyPlatform::Windows);
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    let mut values = settings.default_values.clone().unwrap();
    values.hold_keys[0].shortcut = "f8".to_string();
    settings.default_values = Some(values);
    let shown = view(&settings, &Scope::Defaults, KeyPlatform::Windows, false).unwrap();
    assert!(!shown.unregistered.is_empty());
    assert_eq!(shown.keys_unheard, None);
    // A press that leaves its circle as it is and does nothing isn't
    // drawn; every one that is drawn is F8's.
    let drawn: Vec<_> = shown
        .diagram
        .transitions
        .iter()
        .filter(|transition| {
            transition
                .exit
                .as_ref()
                .is_some_and(|exit| shown.unregistered.contains(exit))
        })
        .collect();
    assert!(!drawn.is_empty());
    assert!(drawn.iter().all(|transition| transition.keys == "f8"));
    assert!(shown
        .hints
        .iter()
        .all(|hint| hint.code != "not-on-this-system"));
    let mut settings = settings_on(KeyPlatform::Macos);
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    assert!(of(&settings, &Scope::Defaults).unregistered.is_empty());
}

/// Whether `way` is drawn grey: one out of a state nobody comes to, or a press
/// that isn't registered here.
fn is_grey(shown: &WorkflowView, way: &WorkflowTransition) -> bool {
    let mut exit = way.exit.iter();
    shown.unreached_states.contains(&way.from)
        || (way.on == WorkflowMoves::Press && exit.any(|exit| shown.unregistered.contains(exit)))
}

/// The boxes of `shown`, each exit once, and those of them that are grey
/// wherever they stand.
fn boxes(shown: &WorkflowView) -> (BTreeSet<&String>, BTreeSet<&String>) {
    let all: BTreeSet<&String> = shown
        .diagram
        .transitions
        .iter()
        .filter_map(|transition| transition.exit.as_ref())
        .collect();
    let works: BTreeSet<&String> = shown
        .diagram
        .transitions
        .iter()
        .filter(|transition| !is_grey(shown, transition))
        .filter_map(|transition| transition.exit.as_ref())
        .collect();
    let grey = all.difference(&works).copied().collect();
    (all, grey)
}

/// How many of `boxes` are the releases a complete workflow has before rest,
/// out of the states that wait for them.
fn releases_before_rest(shown: &WorkflowView, boxes: &BTreeSet<&String>) -> usize {
    let mut ways = shown.diagram.transitions.iter();
    let of_these = ways.by_ref().filter(|way| {
        way.exit.as_ref().is_some_and(|exit| boxes.contains(exit)) && waits(shown, way.from)
    });
    of_these.map(|way| &way.exit).collect::<BTreeSet<_>>().len()
}

/// Whether nothing but releases without a step lead out of `state`, on to
/// rest or to another such state.
fn waits(shown: &WorkflowView, state: u32) -> bool {
    let ways = shown.diagram.transitions.iter();
    state != 0
        && ways.filter(|way| way.from == state).all(|way| {
            way.on == WorkflowMoves::Release
                && way.steps.is_empty()
                && way.to.is_none_or(|to| waits(shown, to))
        })
}

/// The states of `shown` that keys which are registered here lead to, or a
/// command from outside, found in the drawing itself.
fn states_led_to(shown: &WorkflowView, commands: &[u32]) -> BTreeSet<u32> {
    let mut found: BTreeSet<u32> = shown
        .diagram
        .states
        .iter()
        .zip(0u32..)
        .filter(|(state, _)| state.held.is_empty())
        .filter(|(state, index)| *index == 0 || commands.contains(&state.circle))
        .map(|(_, index)| index)
        .collect();
    loop {
        let next: BTreeSet<u32> = shown
            .diagram
            .transitions
            .iter()
            .filter(|transition| found.contains(&transition.from))
            .filter(|transition| {
                transition.on != WorkflowMoves::Press
                    || transition
                        .exit
                        .as_ref()
                        .is_none_or(|exit| !shown.unregistered.contains(exit))
            })
            .filter_map(|transition| transition.to)
            .collect();
        if next.is_subset(&found) {
            return found;
        }
        found.extend(next);
    }
}

/// The user's keys on macOS as the repository keeps them, the boxes of
/// their hold shortcuts at rest taken away one after the other: no box, no
/// circle looks as if it worked that no working way leads to, none is grey
/// that one does, and brought back, everything looks as before.
#[test]
fn what_no_working_way_leads_to_is_grey() {
    use crate::profiles::DEFAULT_PROFILE_ID;
    use crate::workflow::{edit::Edit, stored, On, Workflow, REST};
    let platform = KeyPlatform::Macos;
    let mut settings = settings_on(platform);
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    settings.default_values = Some(super::users_keys::users_keys());
    stored::settle(&mut settings, platform, None);
    let workflow = |settings: &AppSettings| {
        let values = settings.default_values.as_ref().unwrap();
        Workflow::from_json(values.workflow.as_ref().unwrap()).unwrap()
    };
    let whole = of(&settings, &Scope::Defaults);
    assert!(whole.unreached_states.is_empty());
    let holds: Vec<String> = workflow(&settings)
        .exits_from(REST)
        .filter(|exit| exit.on == On::Press)
        .filter(|exit| {
            exit.steps.first().map(|step| &step.action)
                == Some(&crate::workflow::Action::StartSecret)
        })
        .map(|exit| exit.id.clone())
        .collect();
    assert!(holds.len() > 2, "{holds:?}");
    let mut undo = Vec::new();
    let (mut looks_alive, mut greyed) = (0, 0);
    for exit in &holds {
        let edit = Edit::RemoveExit { exit: exit.clone() };
        let done = stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform).unwrap();
        stored::settle(&mut settings, platform, None);
        undo.push(done.undo.unwrap());
        let shown = of(&settings, &Scope::Defaults);
        let commands: Vec<u32> = workflow(&settings)
            .exits_from(REST)
            .filter(|exit| exit.on == On::Command)
            .map(|exit| exit.to)
            .collect();
        let led_to = states_led_to(&shown, &commands);
        for (_, index) in shown.diagram.states.iter().zip(0u32..) {
            let grey = shown.unreached_states.contains(&index);
            assert!(
                !(grey && led_to.contains(&index)),
                "state {index} is come to"
            );
            looks_alive += usize::from(!grey && !led_to.contains(&index));
        }
        for transition in &shown.diagram.transitions {
            let grey = is_grey(&shown, transition);
            let unheard = transition.on == WorkflowMoves::Press
                && transition
                    .exit
                    .as_ref()
                    .is_some_and(|exit| shown.unregistered.contains(exit));
            let works = led_to.contains(&transition.from) && !unheard;
            assert!(!(grey && works), "{transition:?} works");
            looks_alive += usize::from(!grey && !works);
            greyed += usize::from(grey);
        }
    }
    assert_eq!(looks_alive, 0, "boxes and circles look as if they worked");
    assert!(greyed > 0);
    for edit in undo.iter().rev() {
        stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, edit, platform).unwrap();
        stored::settle(&mut settings, platform, None);
    }
    assert_eq!(of(&settings, &Scope::Defaults), whole);
}

/// The factory's keys: on every system every box works. Those of a Mac in a
/// profile brought to Linux, which registers no key of a recording's own:
/// the presses of three such keys don't, in the state each does something in
/// and in the one each does nothing in, nor do the boxes behind them, 23 in all.
#[test]
fn of_the_factory_s_keys_nothing_is_grey_but_a_mac_s_on_linux() {
    let library = KeyboardImplementation::HandyKeys;
    let macs = settings_on(KeyPlatform::Macos).default_values;
    for (platform, brought, expected) in [
        (KeyPlatform::Macos, None, (28, 0, 0)),
        (KeyPlatform::Windows, None, (28, 0, 0)),
        (KeyPlatform::Linux, None, (15, 0, 0)),
        (KeyPlatform::Linux, macs, (28, 6, 23)),
    ] {
        let mut settings = settings_on(platform);
        settings.keyboard_implementation = library;
        let from_a_mac = brought.is_some();
        settings.default_values = brought.or(settings.default_values);
        let shown = view(&settings, &Scope::Defaults, platform, false).unwrap();
        let (all, dead) = boxes(&shown);
        let presses = all
            .iter()
            .filter(|exit| shown.unregistered.contains(**exit))
            .count();
        assert_eq!(
            (
                all.len() - releases_before_rest(&shown, &all),
                presses,
                dead.len() - releases_before_rest(&shown, &dead)
            ),
            expected,
            "{platform:?}, from a Mac: {from_a_mac}"
        );
        assert_eq!(shown.unreached_states.is_empty(), dead.is_empty());
    }
}

#[test]
fn where_no_key_is_heard_the_keys_stay_in_the_drawing_every_press_unregistered() {
    let tauri = {
        let mut settings = settings_on(KeyPlatform::Linux);
        settings.keyboard_implementation = KeyboardImplementation::Tauri;
        settings
    };
    let heard = view(&tauri, &Scope::Defaults, KeyPlatform::Linux, false).unwrap();
    let presses = |shown: &WorkflowView| {
        shown
            .diagram
            .transitions
            .iter()
            .filter(|transition| {
                transition.on == WorkflowMoves::Press && transition.keys != "other"
            })
            .filter_map(|transition| transition.exit.clone())
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(heard.keys_unheard, None);
    assert!(!presses(&heard).is_empty());
    let desktop = view(&tauri, &Scope::Defaults, KeyPlatform::Linux, true).unwrap();
    assert_eq!(desktop.keys_unheard, Some(WorkflowKeysUnheard::Desktop));
    assert_eq!(desktop.diagram, heard.diagram);
    assert!(presses(&desktop)
        .iter()
        .all(|exit| desktop.unregistered.contains(exit)));
    let mut none = tauri.clone();
    none.keyboard_implementation = KeyboardImplementation::None;
    let none = view(&none, &Scope::Defaults, KeyPlatform::Linux, false).unwrap();
    assert_eq!(none.keys_unheard, Some(WorkflowKeysUnheard::NoLibrary));
    assert_eq!(none.diagram, heard.diagram);
    assert!(presses(&none)
        .iter()
        .all(|exit| none.unregistered.contains(exit)));
    // Wayland counts only with the system's shortcuts on Linux.
    let mut macos = settings_on(KeyPlatform::Macos);
    macos.keyboard_implementation = KeyboardImplementation::Tauri;
    assert_eq!(
        view(&macos, &Scope::Defaults, KeyPlatform::Macos, true)
            .unwrap()
            .keys_unheard,
        None
    );
}

/// Whether each drawn exit is, by its id, that very exit of the workflow
/// the page changes: a click on its box changes it by that id.
fn draws_what_is_edited(settings: &AppSettings, platform: KeyPlatform, wayland: bool) -> bool {
    let shown = view(settings, &Scope::Defaults, platform, wayland).unwrap();
    let editing = crate::workflow::page::editing(settings, &Scope::Defaults, platform).unwrap();
    let moves = |on: WorkflowMoves| serde_json::to_value(on).unwrap();
    shown.diagram.transitions.iter().all(|drawn| {
        let Some(id) = drawn.exit.as_ref() else {
            return true;
        };
        let from = shown.diagram.states[drawn.from as usize].circle;
        editing.exits.iter().any(|exit| {
            &exit.id == id
                && exit.from == from
                && moves(drawn.on) == exit.on.as_str()
                && exit.keys.as_deref() == Some(drawn.keys.as_str())
        })
    })
}

#[test]
fn where_no_key_is_heard_the_boxes_are_the_exits_the_page_changes() {
    let mut settings = settings_on(KeyPlatform::Linux);
    settings.keyboard_implementation = KeyboardImplementation::Tauri;
    crate::workflow::stored::settle(&mut settings, KeyPlatform::Linux, None);
    assert!(draws_what_is_edited(&settings, KeyPlatform::Linux, true));
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let mut settings = settings_on(platform);
        settings.keyboard_implementation = KeyboardImplementation::None;
        crate::workflow::stored::settle(&mut settings, platform, None);
        assert!(
            draws_what_is_edited(&settings, platform, false),
            "{platform:?}"
        );
    }
}

#[test]
fn a_command_s_hint_names_the_command_never_a_key_and_each_hint_stands_once() {
    // An end that names a prompt that's gone: every way to it, the keys'
    // and the commands' from outside, has the same problem.
    let mut settings = settings_on(KeyPlatform::Macos);
    let mut values = settings.default_values.clone().unwrap();
    for end in &mut values.end_keys {
        end.post_processes = true;
        end.prompt_id = "prompt_gone".to_string();
    }
    settings.default_values = Some(values);
    let hints: Vec<_> = of(&settings, &Scope::Defaults)
        .hints
        .into_iter()
        .filter(|hint| hint.code == "unknown-prompt")
        .collect();
    assert!(!hints.is_empty());
    let commands = [
        super::super::model::TOGGLE,
        super::super::model::TOGGLE_POST_PROCESS,
    ];
    for hint in &hints {
        assert!(
            hint.keys
                .as_deref()
                .is_none_or(|keys| !commands.contains(&keys)),
            "{hint:?}"
        );
        assert!(hint.keys.is_some() != hint.command.is_some(), "{hint:?}");
    }
    assert!(hints
        .iter()
        .any(|hint| hint.command.as_deref() == Some(super::super::model::TOGGLE_POST_PROCESS)));
    let said: Vec<_> = hints
        .iter()
        .map(|hint| (&hint.keys, &hint.command))
        .collect();
    let once: BTreeSet<_> = said.iter().collect();
    assert_eq!(said.len(), once.len(), "{said:?}");
}

/// The views the window's tests draw: the user's keys, the factory's keys
/// of each system, a profile that follows the defaults, a hold key Windows
/// doesn't register, one single start key, and every layer of every settings file. `DANYWHERE_WRITE_WORKFLOW_VIEWS=1` writes the file anew.
#[test]
fn the_views_the_window_draws_are_the_programs() {
    as_in_the_files(views_the_window_draws);
}

fn views_the_window_draws() {
    // A view equal to one before it but for whether it follows the
    // defaults is written as that one's name, to keep the file small.
    let mut views = serde_json::Map::new();
    let mut add = |name: String, view: WorkflowView| {
        let follows = view.follows_defaults;
        let value = serde_json::to_value(WorkflowView {
            follows_defaults: false,
            ..view
        })
        .unwrap();
        let same = views
            .iter()
            .find(|(_, before)| **before == value)
            .map(|(before, _)| before.clone());
        let written = match same {
            Some(before) => serde_json::json!({ "same_as": before, "follows_defaults": follows }),
            None => {
                let mut value = value;
                value["follows_defaults"] = serde_json::json!(follows);
                value
            }
        };
        views.insert(name, written);
    };
    let mut settings = settings_on(KeyPlatform::Macos);
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    settings.default_values = Some(super::users_keys::users_keys());
    add("users-keys".to_string(), of(&settings, &Scope::Defaults));
    for (platform, name) in [
        (KeyPlatform::Macos, "macos"),
        (KeyPlatform::Windows, "windows"),
        (KeyPlatform::Linux, "linux"),
    ] {
        let settings = settings_on(platform);
        add(
            format!("factory-{name}"),
            view(&settings, &Scope::Defaults, platform, false).unwrap(),
        );
    }
    // A profile that follows the defaults.
    let mut settings = settings_on(KeyPlatform::Macos);
    settings.profiles.push(profile("follows", &settings));
    crate::workflow::stored::settle(&mut settings, KeyPlatform::Macos, None);
    add(
        "following-profile".to_string(),
        of(&settings, &profile_scope("follows")),
    );
    // F8 alone holds on Windows with handy-keys, which doesn't register it.
    let mut settings = settings_on(KeyPlatform::Windows);
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    let mut values = settings.default_values.clone().unwrap();
    values.hold_keys[0].shortcut = "f8".to_string();
    settings.default_values = Some(values);
    let shown = view(&settings, &Scope::Defaults, KeyPlatform::Windows, false).unwrap();
    assert!(!shown.unregistered.is_empty());
    add("windows-unregistered-f8".to_string(), shown);
    let mut settings = settings_on(KeyPlatform::Macos);
    let mut values = settings.default_values.clone().unwrap();
    values.start_keys.truncate(1);
    values.hold_keys.clear();
    values.end_keys.clear();
    values.instruction_keys.clear();
    settings.default_values = Some(values);
    add("one-start-key".to_string(), of(&settings, &Scope::Defaults));

    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../danywhere-storage/settings-files");
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().to_string())
        .filter(|name| folder.join(name).join("settings_store.json").is_file())
        .collect();
    names.sort();
    assert!(names.len() >= 9, "{names:?}");
    for name in names {
        let text = std::fs::read_to_string(folder.join(&name).join("settings_store.json")).unwrap();
        let stored: serde_json::Value = serde_json::from_str(&text).unwrap();
        let facts = SystemFacts {
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        };
        let settings = crate::settings::loaded_for(&facts, stored["settings"].clone());
        let scopes = std::iter::once(("defaults".to_string(), Scope::Defaults)).chain(
            settings
                .profiles
                .iter()
                .map(|profile| (profile.id.clone(), profile_scope(&profile.id))),
        );
        for (layer, scope) in scopes {
            let shown = view(&settings, &scope, KeyPlatform::Macos, false).unwrap();
            assert!(
                shown.hints.iter().all(|hint| !hint.error),
                "{name}, {layer}"
            );
            add(format!("file-{name}-{layer}"), shown);
        }
    }
    let written = serde_json::to_string(&serde_json::Value::Object(views)).unwrap() + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/components/settings/workflow/testdata/views.json");
    if std::env::var_os("DANYWHERE_WRITE_WORKFLOW_VIEWS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &written).unwrap();
    }
    let kept = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(
        kept == written,
        "{} is not what the program shows; write it anew with DANYWHERE_WRITE_WORKFLOW_VIEWS=1",
        path.display()
    );
}

#[test]
fn a_workflow_changed_on_the_page_is_what_the_picture_shows() {
    let platform = crate::settings::system_platform();
    let mut settings = crate::settings::loaded_for(
        &SystemFacts {
            platform: Some(platform),
            ..SystemFacts::default()
        },
        serde_json::json!({}),
    );
    let before = view(&settings, &Scope::Defaults, platform, false).unwrap();
    let end = before
        .diagram
        .transitions
        .iter()
        .find(|transition| {
            transition.from != 0
                && transition.to.is_none_or(|to| waits(&before, to))
                && transition.on == WorkflowMoves::Press
                && transition.exit.is_some()
        })
        .unwrap()
        .exit
        .clone()
        .unwrap();
    crate::workflow::stored::edit_layer(
        &mut settings,
        crate::profiles::DEFAULT_PROFILE_ID,
        &crate::workflow::edit::Edit::SetEvent {
            exit: end.clone(),
            on: crate::workflow::On::Press,
            keys: Some("f5".to_string()),
        },
        platform,
    )
    .unwrap();
    crate::workflow::stored::settle(&mut settings, platform, None);
    let after = view(&settings, &Scope::Defaults, platform, false).unwrap();
    assert!(after
        .diagram
        .transitions
        .iter()
        .any(
            |transition| transition.exit.as_deref() == Some(end.as_str())
                && transition.keys == "f5"
        ));
}

/// The view with many start keys beside the factory's, as the window's
/// tests and its measurement (`src/lib/workflowDiagram/measure.ts`) lay it
/// out, by how many were added. `DANYWHERE_WRITE_WORKFLOW_VIEWS=1` writes the
/// file anew.
#[test]
fn the_views_of_many_keys_the_window_measures_are_the_programs() {
    as_in_the_files(views_of_many_keys);
}

fn views_of_many_keys() {
    let mut views = serde_json::Map::new();
    for added in [1, 3, 10, 25, 40] {
        let mut settings = settings_on(KeyPlatform::Macos);
        settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
        let mut values = settings.default_values.clone().unwrap();
        values
            .start_keys
            .extend((0..added).map(|index| crate::start_keys::StartKey {
                id: format!("added{index}"),
                shortcut: format!(
                    "{}+f{}",
                    ["ctrl", "ctrl+shift", "ctrl+option", "shift+option"][index / 12],
                    index % 12 + 1
                ),
            }));
        settings.default_values = Some(values);
        let shown = serde_json::to_value(of(&settings, &Scope::Defaults)).unwrap();
        views.insert(added.to_string(), shown);
    }
    let written = serde_json::to_string(&serde_json::Value::Object(views)).unwrap() + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../src/lib/workflowDiagram/testdata/manyKeys.json");
    if std::env::var_os("DANYWHERE_WRITE_WORKFLOW_VIEWS").is_some() {
        std::fs::write(&path, &written).unwrap();
    }
    assert!(
        std::fs::read_to_string(&path).unwrap_or_default() == written,
        "{} is not what the program shows; write it anew with DANYWHERE_WRITE_WORKFLOW_VIEWS=1",
        path.display()
    );
}
