/// DanyWhere: a change whose keys couldn't be registered goes back
/// only while the stored keys are still those tried: a newer choice
/// made meanwhile stays.
#[test]
fn putting_a_change_back_never_overwrites_a_newer_choice() {
    let with = |keys: &str| {
        let mut settings = danywhere_core::settings::get_default_settings();
        let mut binding = settings.bindings["cancel"].clone();
        binding.current_binding = keys.to_string();
        settings.bindings.insert("cancel".to_string(), binding);
        settings
    };
    let previous = with("escape").bindings["cancel"].clone();

    let mut tried_still = with("f13");
    assert!(super::put_back_change(
        &mut tried_still,
        "cancel",
        "f13",
        Some(previous.clone())
    ));
    assert_eq!(tried_still.bindings["cancel"], previous);

    let mut newer = with("f14");
    assert!(!super::put_back_change(
        &mut newer,
        "cancel",
        "f13",
        Some(previous.clone())
    ));
    assert_eq!(newer.bindings["cancel"].current_binding, "f14");

    // One that had no binding before goes only while it is the tried.
    let mut gone = with("f14");
    assert!(!super::put_back_change(&mut gone, "cancel", "f13", None));
    assert!(gone.bindings.contains_key("cancel"));
    let mut tried = with("F13 ");
    assert!(super::put_back_change(&mut tried, "cancel", "f13", None));
    assert!(!tried.bindings.contains_key("cancel"));
}

use super::*;
use danywhere_core::end_keys::EndKey;
use danywhere_core::profiles::ensure_profiles;
use danywhere_core::workflow::complete::testing::rests;

/// Whether end shortcuts are registered during a recording here.
const END_KEYS_WHILE_RECORDING: bool = !cfg!(target_os = "linux");

/// [`desired_through`] on Linux through the system shortcuts or on
/// macOS through handy-keys, the factory choices.
fn desired_on(s: &AppSettings, recording: bool, service: bool, linux: bool) -> Registered {
    let platform = if linux {
        KeyPlatform::Linux
    } else {
        KeyPlatform::Macos
    };
    let implementation = KeyboardImplementation::factory_on(platform);
    desired_through(s, recording, service, platform, implementation)
}

/// A workflow with an error doesn't run: during a recording the lists'
/// ends and instruction keys are registered all the same, here as the
/// workflow of the same lists would have them, so that no key is dead.
#[test]
fn a_workflow_with_an_error_leaves_no_key_dead() {
    let s = get_default_settings();
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        for implementation in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
        ] {
            let mut kept = danywhere_core::workflow::make(
                &danywhere_core::profiles::ProfileValues::from_settings(&s),
                s.hold_threshold_ms,
                platform,
                implementation,
            );
            assert!(kept.runs);
            let running = desired_with(&s, true, true, platform, implementation, &kept);
            // Broken: no exit leads anywhere any more.
            kept.made.workflow.exits.clear();
            kept.runs = false;
            let broken = desired_with(&s, true, true, platform, implementation, &kept);
            assert_eq!(
                broken.keys().collect::<Vec<_>>(),
                running.keys().collect::<Vec<_>>(),
                "{platform:?} {implementation:?}"
            );
        }
    }
}

/// A workflow a person changed registers the keys it gives its exits:
/// a start renamed to F10 at rest, and on macOS and Windows an end
/// moved to F9 during a recording.
#[test]
fn the_keys_a_changed_workflow_gives_its_exits_are_registered() {
    use danywhere_core::workflow::change::apply;
    use danywhere_core::workflow::edit::{named, Edit, EditContext};
    use danywhere_core::workflow::{Action, CheckContext, On, Origin, REST};
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let s = new_on(platform);
        let implementation = KeyboardImplementation::HandyKeys;
        let mut kept = danywhere_core::workflow::make(
            &danywhere_core::profiles::ProfileValues::from_settings(&s),
            s.hold_threshold_ms,
            platform,
            implementation,
        );
        let lists = kept.made.clone();
        let first = |action: Action, at_rest: bool| {
            lists
                .workflow
                .exits
                .iter()
                .find(|exit| {
                    (exit.from == REST) == at_rest
                        && exit.on == On::Press
                        && (at_rest || rests(&lists.workflow.exits, exit.to))
                        && exit.steps.first().map(|step| &step.action) == Some(&action)
                })
                .unwrap()
                .clone()
        };
        let start = first(Action::StartRecording, true);
        let end = first(Action::StopRecording, false);
        let checks = CheckContext::new(platform, implementation);
        let mut edits = vec![Edit::RenameKey {
            from: start.keys.clone().unwrap(),
            to: "f10".to_string(),
        }];
        // Linux would never hear that end.
        if platform != KeyPlatform::Linux {
            edits.push(Edit::SetEvent {
                exit: end.id.clone(),
                on: On::Press,
                keys: Some("f9".to_string()),
            });
        }
        let edited = apply(
            &lists.workflow,
            &Edit::Several { edits },
            &EditContext {
                checks: checks.clone(),
                lists: &lists,
            },
        )
        .unwrap();
        kept.made = named(&edited.workflow, &checks, |_| lists.clone());
        assert!(kept.made.not_carried_out.is_empty());
        let Some(Origin::Starts { binding_id }) = kept.made.origins.get(&start.id).cloned() else {
            panic!("{platform:?}: the start starts");
        };
        let at_rest = desired_with(&s, false, true, platform, implementation, &kept);
        assert_eq!(
            keys(&at_rest, &binding_id).as_deref(),
            Some("f10"),
            "{platform:?}"
        );
        if platform == KeyPlatform::Linux {
            continue;
        }
        let during = desired_with(&s, true, true, platform, implementation, &kept);
        let Some(Origin::Ends(danywhere_core::end_keys::EndChoice::Key(end_id))) =
            kept.made.origins.get(&end.id)
        else {
            panic!("{platform:?}: the end ends");
        };
        let end_binding = danywhere_core::end_keys::binding_id(end_id);
        assert_eq!(
            keys(&during, &end_binding).as_deref(),
            Some("f9"),
            "{platform:?}"
        );
    }
}

/// A start a person added at rest, which stands for no entry of the lists
/// and runs under a binding of its own, is registered with its keys at
/// rest and during a recording, as a start shortcut of the lists is.
#[test]
fn a_start_added_at_rest_is_registered_at_rest_and_during_a_recording() {
    use danywhere_core::workflow::change::apply;
    use danywhere_core::workflow::edit::{named, Edit, EditContext, Target};
    use danywhere_core::workflow::{Action, CheckContext, On, Step, REST};
    for (platform, added) in [
        (KeyPlatform::Macos, "f9"),
        (KeyPlatform::Windows, "ctrl+f9"),
        (KeyPlatform::Linux, "ctrl+f9"),
    ] {
        let s = new_on(platform);
        let implementation = KeyboardImplementation::HandyKeys;
        let mut kept = danywhere_core::workflow::make(
            &danywhere_core::profiles::ProfileValues::from_settings(&s),
            s.hold_threshold_ms,
            platform,
            implementation,
        );
        let lists = kept.made.clone();
        let press_end = lists
            .workflow
            .exits
            .iter()
            .find(|exit| {
                exit.on == On::Press
                    && exit.from != REST
                    && rests(&lists.workflow.exits, exit.to)
                    && exit.steps.first().map(|step| &step.action) == Some(&Action::StopRecording)
            })
            .unwrap()
            .clone();
        let checks = CheckContext::new(platform, implementation);
        let edited = apply(
            &lists.workflow,
            &Edit::Several {
                edits: vec![
                    Edit::AddExit {
                        from: Target::Circle(REST),
                        on: On::Press,
                        keys: Some(added.to_string()),
                        ms: None,
                        to: Target::New(1),
                        steps: vec![Step::of(Action::StartRecording)],
                        like: None,
                    },
                    Edit::AddExit {
                        from: Target::New(1),
                        on: On::Press,
                        keys: Some(added.to_string()),
                        ms: None,
                        to: Target::Circle(REST),
                        steps: press_end.steps.clone(),
                        like: Some(press_end.id.clone()),
                    },
                ],
            },
            &EditContext {
                checks: checks.clone(),
                lists: &lists,
            },
        )
        .unwrap();
        kept.made = named(&edited.workflow, &checks, |_| lists.clone());
        assert!(kept.made.not_carried_out.is_empty());
        let start = kept
            .made
            .workflow
            .exits_from(REST)
            .find(|exit| exit.keys.as_deref() == Some(added))
            .unwrap()
            .id
            .clone();
        let binding = danywhere_core::workflow::decide::binding_of_exit(&start);
        for recording in [false, true] {
            let wanted = desired_with(&s, recording, true, platform, implementation, &kept);
            assert_eq!(
                keys(&wanted, &binding).as_deref(),
                Some(added),
                "{platform:?}, recording {recording}"
            );
        }
        // The workflow of the lists registers no such binding.
        let lists_kept = danywhere_core::workflow::make(
            &danywhere_core::profiles::ProfileValues::from_settings(&s),
            s.hold_threshold_ms,
            platform,
            implementation,
        );
        let wanted = desired_with(&s, false, true, platform, implementation, &lists_kept);
        assert!(
            wanted
                .keys()
                .all(|id| !danywhere_core::workflow::decide::is_exit_binding(id)),
            "{platform:?}"
        );
    }
}

/// What a new installation on `platform` has, with two ends of their own
/// (`end_keys::with_two_ends_on`): each system's own lists, whichever one the
/// tests run on. Of another's, an end may be on a key that Linux never hears,
/// as Tab, the instruction shortcut elsewhere, and doesn't run there.
fn new_on(platform: KeyPlatform) -> AppSettings {
    use danywhere_core::settings::{get_default_settings_for, SystemFacts};
    let facts = SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    danywhere_core::end_keys::with_two_ends_on(get_default_settings_for(&facts), platform)
}

/// A new installation's settings with the two built-in ends these tests
/// are written against (`end_keys::with_builtin_ends`): macOS has other
/// factory ends since 2026-11-24.
fn get_default_settings() -> danywhere_core::settings::AppSettings {
    danywhere_core::end_keys::with_builtin_ends(danywhere_core::settings::get_default_settings())
}

/// `settings` with its first start shortcut on `keys`.
fn with_start_key(mut settings: AppSettings, keys: &str) -> AppSettings {
    settings.start_keys[0].shortcut = keys.to_string();
    settings
}

fn send_key(shortcut: &str) -> EndKey {
    EndKey {
        id: "send".to_string(),
        name: "Send".to_string(),
        shortcut: shortcut.to_string(),
        append_text: "{Enter}".to_string(),
        send_context: false,
        post_processes: false,
        prompt_id: String::new(),
        send_collected_context: true,
    }
}

/// The defaults (in use, ⌃Space) and "work" (⌥Space, an end shortcut
/// ⌃↩, its own values) assigned to VS Code.
fn two_profiles() -> AppSettings {
    let mut s = get_default_settings();
    s = with_start_key(s, "ctrl+space");
    ensure_profiles(&mut s);
    let mut work = danywhere_core::profiles::profile_for_test(&s, "work", "Work", |values| {
        values.start_keys[0].shortcut = "option+space".to_string();
        values.end_keys.push(send_key("ctrl+enter"));
    });
    work.apps = vec!["com.microsoft.VSCode".to_string()];
    s.profiles.push(work);
    s
}

fn keys(set: &Registered, id: &str) -> Option<String> {
    set.get(id).map(|binding| binding.current_binding.clone())
}

#[test]
fn only_the_start_shortcuts_of_the_profile_that_applies_now_are_wanted() {
    let s = two_profiles();
    let here = danywhere_core::app_profiles::settings_now(&s, Some("com.apple.TextEdit"));
    let wanted = desired(&here, false, true, &KeptWorkflows::new());
    assert_eq!(
        keys(&wanted, "start_key:start").as_deref(),
        Some("ctrl+space")
    );
    let there = danywhere_core::app_profiles::settings_now(&s, Some("com.microsoft.VSCode"));
    let wanted = desired(&there, false, true, &KeptWorkflows::new());
    assert_eq!(
        keys(&wanted, "start_key:start").as_deref(),
        Some("option+space")
    );
    assert!(wanted.contains_key("paste_last_transcript"));
}

#[test]
fn the_cancel_shortcut_keeps_its_own_handling() {
    let s = two_profiles();
    assert!(!desired(&s, true, true, &KeptWorkflows::new()).contains_key("cancel"));
}

#[test]
fn end_shortcuts_only_while_a_recording_runs() {
    let s = two_profiles();
    let there = danywhere_core::app_profiles::settings_now(&s, Some("com.microsoft.VSCode"));
    assert!(!desired(&there, false, true, &KeptWorkflows::new()).contains_key("end_key:send"));
    let recording = desired(&there, true, true, &KeptWorkflows::new());
    if cfg!(target_os = "linux") {
        // Like Escape: no shortcuts registered only while recording.
        assert!(!recording.contains_key("end_key:send"));
    } else {
        assert_eq!(
            keys(&recording, "end_key:send").as_deref(),
            Some("ctrl+enter")
        );
    }
    // The other profile has none.
    let here = danywhere_core::app_profiles::settings_now(&s, Some("com.apple.TextEdit"));
    assert!(!desired(&here, true, true, &KeptWorkflows::new()).contains_key("end_key:send"));
}

#[test]
fn an_end_shortcut_on_a_start_shortcuts_keys_is_left_out() {
    let mut s = two_profiles();
    s.profiles[0].values.end_keys = vec![send_key("option+space")];
    let there = danywhere_core::app_profiles::settings_now(&s, Some("com.microsoft.VSCode"));
    let wanted = desired(&there, true, true, &KeptWorkflows::new());
    assert!(!wanted.contains_key("end_key:send"));
    assert_eq!(
        keys(&wanted, "start_key:start").as_deref(),
        Some("option+space")
    );
}

fn binding(id: &str, keys: &str) -> ShortcutBinding {
    ShortcutBinding {
        id: id.to_string(),
        name: id.to_string(),
        description: String::new(),
        default_binding: keys.to_string(),
        current_binding: keys.to_string(),
    }
}

fn set(bindings: &[(&str, &str)]) -> Registered {
    bindings
        .iter()
        .map(|(id, keys)| (id.to_string(), binding(id, keys)))
        .collect()
}

#[test]
fn the_plan_changes_only_what_differs() {
    let registered = set(&[
        ("transcribe", "ctrl+space"),
        ("cycle_profile", "ctrl+shift+l"),
        ("end_key:send", "ctrl+enter"),
    ]);
    let wanted = set(&[
        ("transcribe", "option+space"),
        ("cycle_profile", "ctrl+shift+l"),
        ("paste_last_transcript", "ctrl+shift+v"),
    ]);
    let plan = plan(&registered, &wanted, &[]);
    let ids = |list: &[ShortcutBinding]| -> Vec<(String, String)> {
        list.iter()
            .map(|b| (b.id.clone(), b.current_binding.clone()))
            .collect()
    };
    assert_eq!(
        ids(&plan.unregister),
        vec![
            ("end_key:send".to_string(), "ctrl+enter".to_string()),
            ("transcribe".to_string(), "ctrl+space".to_string()),
        ]
    );
    assert_eq!(
        ids(&plan.register),
        vec![
            (
                "paste_last_transcript".to_string(),
                "ctrl+shift+v".to_string()
            ),
            ("transcribe".to_string(), "option+space".to_string()),
        ]
    );
}

#[test]
fn the_same_set_needs_nothing() {
    let registered = set(&[("transcribe", "ctrl+space")]);
    assert_eq!(plan(&registered, &registered.clone(), &[]), Plan::default());
}

#[test]
fn released_dictation_shortcuts_are_left_alone() {
    let registered = set(&[("transcribe", "ctrl+space")]);
    let wanted = set(&[("transcribe", "option+space")]);
    let frozen = ["transcribe".to_string()];
    assert_eq!(plan(&registered, &wanted, &frozen), Plan::default());
    assert_eq!(plan(&Registered::new(), &wanted, &frozen), Plan::default());
}

// ---- passes, and suspending while a shortcut is recorded ----

use crate::shortcut::backend::fake::{CallLog, RecordingBackend};
use crate::shortcut::backend::NoShortcuts;

/// Settings as a build before the whole app's shortcuts stored them,
/// read as at the start: Work for Terminal and Home for Mail, each with
/// a start shortcut of its own and keys of its own for every one of the
/// whole app's shortcuts (`app_keys`), and the profile follows the
/// application.
fn two_profiles_from_before() -> AppSettings {
    use danywhere_core::app_keys::{APP_BINDINGS, CYCLE_PROFILE_BINDING};
    let mut s = get_default_settings();
    ensure_profiles(&mut s);
    for (id, app, start) in [
        ("profile_1795300000001", "Terminal", "f13"),
        ("profile_1795300000002", "Mail", "f14"),
    ] {
        let mut profile = danywhere_core::profiles::profile_for_test(&s, id, id, |values| {
            values.start_keys[0].shortcut = start.to_string();
        });
        profile.apps = vec![app.to_string()];
        s.profiles.push(profile);
    }
    s.profile_auto_by_app = true;
    let mut stored = serde_json::to_value(&s).unwrap();
    for (index, base) in [(0, 15), (1, 25)] {
        let profile = &mut stored["profiles"][index];
        let mut own = Vec::new();
        for (n, id) in APP_BINDINGS.iter().enumerate() {
            let id = if *id == CYCLE_PROFILE_BINDING {
                "cycle_word_list"
            } else {
                id
            };
            let mut binding = s
                .bindings
                .get(id)
                .cloned()
                .unwrap_or_else(|| s.bindings[CYCLE_PROFILE_BINDING].clone());
            binding.id = id.to_string();
            binding.current_binding = format!("ctrl+alt+f{}", base + n);
            profile["values"]["bindings"][id] = serde_json::to_value(binding).unwrap();
            own.push(id);
        }
        profile["own_entries"]["bindings"] = serde_json::json!({ "own": own, "off": [] });
    }
    danywhere_core::settings::load(&danywhere_core::settings::testing::MemoryFile::holding(
        stored,
    ))
}

/// AC 2 of the whole app's shortcuts: with each engine, the application
/// in front changing back and forth takes none of them off, not for a
/// moment, while the profiles' own start shortcuts change.
#[test]
fn a_change_of_the_application_in_front_takes_none_of_the_whole_apps_shortcuts_off() {
    use danywhere_core::app_keys::is_app_binding;
    let s = two_profiles_from_before();
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        for implementation in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
        ] {
            let log = CallLog::default();
            let backend = RecordingBackend::new(implementation, &log);
            let mut following = Following::new();
            let wanted = |front: Option<&str>| Target {
                how: Default::default(),
                wanted: desired_through(
                    &danywhere_core::app_profiles::settings_now(&s, front),
                    false,
                    true,
                    platform,
                    implementation,
                ),
                frozen: Vec::new(),
                held: Vec::new(),
                label: format!("{front:?}"),
            };
            following.sync(&backend, || wanted(Some("Terminal")));
            let first = log.lines();
            let registered_first = first
                .iter()
                .filter(|line| {
                    line.contains(": register ")
                        && line.split_whitespace().nth(2).is_some_and(is_app_binding)
                })
                .count();
            assert!(registered_first > 0, "{platform:?} {implementation:?}");
            for front in [Some("Mail"), None, Some("Terminal"), Some("Mail")] {
                following.sync(&backend, || wanted(front));
            }
            let later = &log.lines()[first.len()..];
            let of_the_app: Vec<&String> = later
                .iter()
                .filter(|line| line.split_whitespace().nth(2).is_some_and(is_app_binding))
                .collect();
            assert_eq!(
                of_the_app,
                Vec::<&String>::new(),
                "{platform:?} {implementation:?}"
            );
            // The profiles' own start shortcuts did change.
            assert!(
                later
                    .iter()
                    .any(|line| line.contains("unregister start_key")),
                "{platform:?} {implementation:?}: {later:?}"
            );
        }
    }
}

/// The same for the Secure Input fallback on macOS (Carbon): what it
/// registers with either application in front holds the whole app's
/// shortcuts with the same keys.
#[test]
fn the_carbon_fallback_keeps_the_whole_apps_shortcuts_with_either_application_in_front() {
    use danywhere_core::app_keys::is_app_binding;
    let s = two_profiles_from_before();
    let of_the_app = |front: Option<&str>| -> Vec<(String, String)> {
        shadows(&s, front, false, true, &KeptWorkflows::new())
            .into_values()
            .filter(|binding| is_app_binding(&binding.id))
            .map(|binding| (binding.id, binding.current_binding))
            .collect()
    };
    let terminal = of_the_app(Some("Terminal"));
    assert!(!terminal.is_empty());
    assert_eq!(of_the_app(Some("Mail")), terminal);
    assert_eq!(of_the_app(None), terminal);
}

fn target(bindings: &[(&str, &str)]) -> Target {
    Target {
        how: Default::default(),
        wanted: set(bindings),
        frozen: Vec::new(),
        held: Vec::new(),
        label: "the active profile".to_string(),
    }
}

fn following(bindings: &[(&str, &str)]) -> Following {
    let mut following = Following::new();
    for (id, keys) in bindings {
        following.note_registered(&binding(id, keys));
    }
    following
}

fn registered_keys(following: &mut Following) -> Vec<(String, String)> {
    let all = following.take_all();
    for binding in &all {
        following.note_registered(binding);
    }
    all.into_iter().map(|b| (b.id, b.current_binding)).collect()
}

#[test]
fn a_pass_registers_and_unregisters_what_differs_and_remembers_it() {
    let log = CallLog::default();
    let backend = RecordingBackend::new(KeyboardImplementation::HandyKeys, &log);
    let mut following = following(&[("transcribe", "ctrl+space"), ("end_key:send", "ctrl+enter")]);
    let failures = following.sync(&backend, || {
        target(&[
            ("transcribe", "option+space"),
            ("cycle_profile", "ctrl+shift+l"),
        ])
    });
    assert_eq!(failures, Some(Vec::new()));
    assert_eq!(
        log.lines(),
        [
            "handy_keys: unregister end_key:send ctrl+enter",
            "handy_keys: unregister transcribe ctrl+space",
            "handy_keys: register cycle_profile ctrl+shift+l",
            "handy_keys: register transcribe option+space",
        ]
    );
    assert_eq!(
        registered_keys(&mut following),
        [
            ("cycle_profile".to_string(), "ctrl+shift+l".to_string()),
            ("transcribe".to_string(), "option+space".to_string()),
        ]
    );
}

/// Another profile comes to the front while this one's start key is down, and
/// has the same start key on other keys: both are registered until the first is
/// up, the new one held back as its profile says.
#[test]
fn another_profile_s_start_key_is_registered_beside_one_that_is_down() {
    let log = CallLog::default();
    let backend = RecordingBackend::new(KeyboardImplementation::HandyKeys, &log);
    let id = danywhere_core::start_keys::start_binding_id("start");
    let mut following = following(&[(&id, "ctrl+space")]);
    let next = |held: &[&str]| Target {
        how: [(id.clone(), How::HeldBack(300))].into(),
        held: held.iter().map(|keys| keys.to_string()).collect(),
        ..target(&[(&id, "ctrl+shift+space")])
    };
    let keys = |following: &mut Following| -> Vec<String> {
        let keys = registered_keys(following).into_iter();
        keys.map(|(_, keys)| keys).collect()
    };
    following.sync(&backend, || next(&["ctrl+space"]));
    let how: Vec<How> = following.how.values().copied().collect();
    assert_eq!(how, [How::HeldBack(300)]);
    assert_eq!(keys(&mut following), ["ctrl+space", "ctrl+shift+space"]);
    following.sync(&backend, || next(&[]));
    assert_eq!(
        registered_keys(&mut following),
        [(id.clone(), "ctrl+shift+space".to_string())]
    );
}

/// The hold keys of two profiles share one binding. This one's is down as the
/// other profile comes to the front, and the other's as this one's goes up: a
/// pass registers neither anew while it is down, since the library tells the
/// hold only of a key registered as held back from its press on.
#[test]
fn a_hold_key_that_is_down_is_not_registered_anew_as_the_profile_changes() {
    let id = danywhere_core::start_keys::hold_binding_id("hold");
    let (this, other) = ("ctrl+shift+f7", "ctrl+shift+f8");
    let beside = danywhere_core::workflow::decide::binding_in_state(&format!("key:{other}"));
    for (implementation, how, told) in [
        (
            KeyboardImplementation::HandyKeys,
            How::HeldBack(300),
            ", held back for 300 ms",
        ),
        (KeyboardImplementation::Tauri, How::AtOnce, ""),
    ] {
        let log = CallLog::default();
        let backend = RecordingBackend::new(implementation, &log);
        let mut following = Following::new();
        let mut pass = |keys: &str, held: &[&str]| {
            let before = log.lines().len();
            following.sync(&backend, || Target {
                how: [(id.clone(), how)].into(),
                held: held.iter().map(|keys| keys.to_string()).collect(),
                ..target(&[(&id, keys)])
            });
            log.lines().split_off(before)
        };
        let does = |what: &str, id: &str, keys: &str| {
            let library = crate::shortcut::backend::fake::name(implementation);
            let told = if what == "register" { told } else { "" };
            format!("{library}: {what} {id} {keys}{told}")
        };
        assert_eq!(pass(this, &[]), [does("register", &id, this)]);
        let in_front = pass(other, &[this]);
        assert_eq!(in_front, [does("register", &beside, other)], "{this} down");
        assert_eq!(pass(other, &[this, other]), [""; 0], "both down");
        let up = pass(other, &[other]);
        assert_eq!(up, [does("unregister", &id, this)], "{other} down");
        let at_rest = [
            does("unregister", &beside, other),
            does("register", &id, other),
        ];
        assert_eq!(pass(other, &[]), at_rest, "none down");
    }
}

/// Another profile comes to the front while a key held back holds a
/// recording, and has no such key, or another one under the same name: the key
/// stays registered as it is until it is up, since registered anew it would
/// lose what its press was.
#[test]
fn a_key_that_is_down_stays_held_back_in_a_profile_without_it() {
    for (name, there) in [
        ("workflow:w1", "workflow:w2"),
        ("workflow:w1", "workflow:w1"),
    ] {
        let log = CallLog::default();
        let backend = RecordingBackend::new(KeyboardImplementation::HandyKeys, &log);
        let mut following = Following::new();
        let mut seen = 0;
        let mut pass = |id: &str, keys: &str, held: &[&str]| {
            following.sync(&backend, || Target {
                how: Hows::from([(id.to_string(), How::HeldBack(200))]),
                held: held.iter().map(|keys| keys.to_string()).collect(),
                ..target(&[(id, keys)])
            });
            let lines = log.lines();
            let new = lines[seen..].to_vec();
            seen = lines.len();
            new
        };
        let registered = |id: &str, keys: &str| {
            format!("handy_keys: register {id} {keys}, held back for 200 ms")
        };
        let taken_off = |id: &str, keys: &str| format!("handy_keys: unregister {id} {keys}");
        assert_eq!(pass(name, "f9", &[]), [registered(name, "f9")]);
        assert_eq!(pass(name, "f9", &["f9"]), Vec::<String>::new());
        // In a profile that has it under another name.
        assert_eq!(pass("workflow:w3", "f9", &["f9"]), Vec::<String>::new());
        let while_down = pass(there, "space", &["f9"]);
        let of_f9 = while_down.iter().filter(|line| line.contains("f9"));
        assert_eq!(of_f9.count(), 0, "{while_down:?}");
        let once_up = pass(there, "space", &[]);
        assert!(once_up.contains(&taken_off(name, "f9")), "{once_up:?}");
        let all = [while_down, once_up].concat();
        let space = registered(there, "space");
        assert_eq!(
            all.iter().filter(|line| **line == space).count(),
            1,
            "{all:?}"
        );
    }
}

#[test]
fn a_refused_registration_is_reported_and_a_refused_unregistration_forgotten() {
    let log = CallLog::default();
    let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log)
        .refusing_register("cycle_profile")
        .refusing_unregister("end_key:send");
    let mut following = following(&[("end_key:send", "ctrl+enter")]);
    let failures = following.sync(&backend, || {
        target(&[
            ("transcribe", "ctrl+space"),
            ("cycle_profile", "ctrl+shift+l"),
        ])
    });
    assert_eq!(
        failures,
        Some(vec![(
            "cycle_profile".to_string(),
            "cycle_profile refused".to_string()
        )])
    );
    // Gone already after a backend switch, say: forgotten all the same.
    assert_eq!(
        registered_keys(&mut following),
        [("transcribe".to_string(), "ctrl+space".to_string())]
    );
    // The refused one is tried again on the next pass.
    let again = following.sync(&backend, || {
        target(&[
            ("transcribe", "ctrl+space"),
            ("cycle_profile", "ctrl+shift+l"),
        ])
    });
    assert!(again.is_some());
    assert_eq!(
        log.lines().last().map(String::as_str),
        Some("tauri: register cycle_profile ctrl+shift+l")
    );
}

#[test]
fn while_a_shortcut_is_recorded_nothing_is_registered_until_resumed() {
    let log = CallLog::default();
    let backend = RecordingBackend::new(KeyboardImplementation::HandyKeys, &log);
    let mut following = following(&[
        ("transcribe", "ctrl+space"),
        ("cycle_profile", "ctrl+shift+l"),
    ]);
    following.suspend(&backend);
    assert_eq!(
        log.lines(),
        [
            "handy_keys: unregister cycle_profile ctrl+shift+l",
            "handy_keys: unregister transcribe ctrl+space",
        ]
    );
    assert!(registered_keys(&mut following).is_empty());

    let mut asked = false;
    let suspended = following.sync(&backend, || {
        asked = true;
        target(&[("transcribe", "ctrl+space")])
    });
    assert_eq!(suspended, None);
    assert!(!asked, "while suspended, the target isn't even asked");
    assert_eq!(log.lines().len(), 2, "{:?}", log.lines());

    following.resume();
    let resumed = following.sync(&backend, || target(&[("transcribe", "ctrl+space")]));
    assert_eq!(resumed, Some(Vec::new()));
    assert_eq!(
        log.lines().last().map(String::as_str),
        Some("handy_keys: register transcribe ctrl+space")
    );
    assert_eq!(
        registered_keys(&mut following),
        [("transcribe".to_string(), "ctrl+space".to_string())]
    );
}

#[test]
fn with_no_backend_a_pass_changes_nothing() {
    let mut following = Following::new();
    let mut asked = false;
    let result = following.sync(&NoShortcuts, || {
        asked = true;
        target(&[("transcribe", "ctrl+space")])
    });
    assert_eq!(result, None);
    assert!(!asked);
    assert!(registered_keys(&mut following).is_empty());
}

#[test]
fn a_pass_without_differences_changes_nothing() {
    let log = CallLog::default();
    let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
    let mut following = following(&[("transcribe", "ctrl+space")]);
    let result = following.sync(&backend, || target(&[("transcribe", "ctrl+space")]));
    assert_eq!(result, None);
    assert!(log.lines().is_empty());
}

// ---- Start and hold shortcuts of one's own (2026-11-26) ----

/// A new installation's settings.
fn factory() -> AppSettings {
    let mut s = danywhere_core::settings::get_default_settings();
    ensure_profiles(&mut s);
    s
}

/// [`factory`] with the end and hold shortcuts of variant b, as an
/// installation from before 2026-12-16 holds them.
fn variant_b() -> AppSettings {
    let mut s = danywhere_core::end_keys::with_variant_b_keys(
        danywhere_core::settings::get_default_settings(),
    );
    ensure_profiles(&mut s);
    s
}

fn factory_keys() -> (&'static str, &'static str) {
    danywhere_core::start_keys::factory_combinations_on(
        danywhere_core::append_text::KeyPlatform::current(),
    )
}

#[test]
fn start_and_hold_shortcuts_are_taken_also_without_a_recording() {
    let (start, post) = factory_keys();
    let wanted = desired(&variant_b(), false, true, &KeptWorkflows::new());
    assert_eq!(keys(&wanted, "start_key:start").as_deref(), Some(start));
    assert_eq!(
        keys(&wanted, "hold_key:hold_no_space").as_deref(),
        Some(post)
    );
    // ⌃Space is taken once, as the start shortcut.
    assert!(!wanted.contains_key("hold_key:hold_space"));
    for legacy in danywhere_core::start_keys::LEGACY_START_BINDINGS {
        assert!(!wanted.contains_key(legacy), "{legacy}");
    }
}

#[test]
fn end_shortcuts_with_a_taken_start_or_hold_combination_are_not_taken_apart() {
    let (start, post) = factory_keys();
    let end = |id: &str, keys: &str| EndKey {
        id: id.to_string(),
        shortcut: keys.to_string(),
        ..send_key(keys)
    };
    let mut s = variant_b();
    s.end_keys = vec![
        end("on_start", start),
        end("on_post", post),
        end("send", "ctrl+enter"),
    ];
    let recording = desired(&s, true, true, &KeptWorkflows::new());
    assert!(!recording.contains_key("end_key:on_start"));
    assert!(!recording.contains_key("end_key:on_post"));
    assert_eq!(
        recording.contains_key("end_key:send"),
        END_KEYS_WHILE_RECORDING
    );
}

// ---- Where a start or hold shortcut isn't registered (2026-12-15) ----
//
// A browser held macOS Secure Input, and none of the user's end
// shortcuts ended the recording: three of the four are hold shortcuts
// too, which the system shortcuts don't take.

/// The user's lists: each end but one is a hold shortcut as well, and
/// none has Ctrl, Alt or ⌘.
fn ends_that_are_holds_too() -> AppSettings {
    let key = |id: &str, shortcut: &str| EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        ..Default::default()
    };
    let mut s = with_start_key(factory(), "ctrl+space");
    s.hold_keys = vec![
        key("with_ctrl", "ctrl+space"),
        key("space", "space"),
        key("shift_space", "shift+space"),
        key("return", "return"),
    ];
    s.end_keys = vec![
        key("space", "space"),
        key("shift_space", "shift+space"),
        key("return", "return"),
        key("shift_return", "shift+return"),
    ];
    s.instruction_keys.clear();
    s
}

/// The end shortcuts `wanted` registers themselves, by combination.
fn own_ends(wanted: &Registered) -> Vec<&str> {
    let mut found: Vec<&str> = wanted
        .values()
        .filter(|b| danywhere_core::end_keys::end_id_of(&b.id).is_some())
        .map(|b| b.current_binding.as_str())
        .collect();
    found.sort();
    found
}

const ALL_FOUR: [&str; 4] = ["return", "shift+return", "shift+space", "space"];

#[test]
fn under_secure_input_every_end_shortcut_is_taken_during_a_recording_only() {
    let s = ends_that_are_holds_too();
    assert_eq!(
        own_ends(&shadows(&s, None, true, true, &KeptWorkflows::new())),
        ALL_FOUR
    );
    assert!(own_ends(&shadows(&s, None, false, true, &KeptWorkflows::new())).is_empty());
}

#[test]
fn an_end_on_a_registered_hold_shortcut_stays_that_ones_press() {
    // handy-keys takes the hold shortcuts, so their press is the end's.
    let mut s = ends_that_are_holds_too();
    assert_eq!(
        own_ends(&desired_on(&s, true, true, false)),
        ["shift+return"]
    );
    // The system shortcuts take ⌃Space.
    s.end_keys.push(send_key("ctrl+space"));
    let wanted = shadows(&s, None, true, true, &KeptWorkflows::new());
    assert_eq!(own_ends(&wanted), ALL_FOUR);
    assert!(wanted.contains_key("start_key:start"));
}

#[test]
fn on_windows_an_end_on_a_hold_shortcut_left_unregistered_is_taken_itself() {
    // Windows leaves a hold shortcut without Ctrl, Alt or Win alone.
    let wanted = desired_through(
        &ends_that_are_holds_too(),
        true,
        true,
        KeyPlatform::Windows,
        KeyboardImplementation::HandyKeys,
    );
    assert_eq!(own_ends(&wanted), ALL_FOUR);
}

#[test]
fn under_secure_input_the_shortcuts_of_the_profile_in_front_are_taken() {
    let s = two_profiles();
    let there = shadows(
        &s,
        Some("com.microsoft.VSCode"),
        true,
        true,
        &KeptWorkflows::new(),
    );
    assert_eq!(
        keys(&there, "start_key:start").as_deref(),
        Some("option+space")
    );
    assert_eq!(keys(&there, "end_key:send").as_deref(), Some("ctrl+enter"));
    let here = shadows(
        &s,
        Some("com.apple.TextEdit"),
        true,
        true,
        &KeptWorkflows::new(),
    );
    assert_eq!(
        keys(&here, "start_key:start").as_deref(),
        Some("ctrl+space")
    );
    assert!(!here.contains_key("end_key:send"));
}

#[test]
fn under_secure_input_the_instruction_shortcut_is_taken_too() {
    let s = with_instruction_key(danywhere_core::settings::PostProcessMode::WithInstructionKey);
    let wanted = shadows(&s, None, true, true, &KeptWorkflows::new());
    assert_eq!(keys(&wanted, "instruction_key:tab").as_deref(), Some("tab"));
    assert!(
        !shadows(&s, None, false, true, &KeptWorkflows::new()).contains_key("instruction_key:tab")
    );
}

// ---- Instruction shortcuts (variant b, 2026-11-26) ----

/// A new installation's settings in `mode`, with a provider and its
/// model, ⇥ as the instruction key.
fn with_instruction_key(mode: danywhere_core::settings::PostProcessMode) -> AppSettings {
    let mut s = danywhere_core::end_keys::with_variant_b_keys(
        danywhere_core::settings::get_default_settings(),
    );
    s.post_process_mode = mode;
    s.post_process_provider_id = "anthropic".to_string();
    s.post_process_models
        .insert("anthropic".to_string(), "claude".to_string());
    s.instruction_keys = vec![EndKey {
        id: "tab".to_string(),
        shortcut: "tab".to_string(),
        ..Default::default()
    }];
    ensure_profiles(&mut s);
    s
}

#[test]
fn instruction_keys_only_during_a_recording_while_post_processing_can_run() {
    use danywhere_core::settings::PostProcessMode::*;
    for mode in [WithInstructionKey, Always] {
        let s = with_instruction_key(mode);
        assert_eq!(
            keys(&desired_on(&s, true, true, false), "instruction_key:tab").as_deref(),
            Some("tab"),
            "{mode:?}"
        );
        assert!(
            !desired_on(&s, false, true, false).contains_key("instruction_key:tab"),
            "{mode:?}: not without a recording"
        );
    }
    let never = with_instruction_key(Never);
    assert!(!desired_on(&never, true, true, false).contains_key("instruction_key:tab"));
    // DanyWhere: also before post-processing is set up (the setup,
    // `instruction_keys::taken`): its notice then offers the setup.
    let mut no_model = with_instruction_key(WithInstructionKey);
    no_model.post_process_models.clear();
    assert!(desired_on(&no_model, true, true, false).contains_key("instruction_key:tab"));
}

#[test]
fn never_an_instruction_key_on_linux() {
    let s = with_instruction_key(danywhere_core::settings::PostProcessMode::Always);
    assert!(!desired_on(&s, true, true, true).contains_key("instruction_key:tab"));
}

/// Linux (user, 2026-11-28): its instruction shortcut is the second
/// factory combination, a hold shortcut registered all along; a
/// recording registers nothing more there, so nothing is registered or
/// unregistered while one runs.
#[test]
fn on_linux_a_recording_registers_nothing_more_with_the_factory_instruction_key() {
    let linux = danywhere_core::append_text::KeyPlatform::Linux;
    let mut s = with_instruction_key(danywhere_core::settings::PostProcessMode::WithInstructionKey);
    s.start_keys = danywhere_core::start_keys::factory_start_keys_on(linux);
    s.hold_keys = danywhere_core::start_keys::factory_hold_keys_on(linux);
    s.instruction_keys = danywhere_core::instruction_keys::factory_instruction_keys_on(linux);
    assert!(!s.instruction_keys.is_empty());
    assert_eq!(
        desired_on(&s, true, true, true),
        desired_on(&s, false, true, true)
    );
}

// ---- An instruction shortcut while a hold shortcut is held ----------------
//
// Found in Dev (2026-11-26): ⌃⌥D held, ⇥ pressed: the press is ⌃⌥⇥, which
// `tab` alone doesn't match, so the ⇥ reached the application and the
// instruction was dictated as text.

/// [`with_instruction_key`] with the hold shortcuts `holds`.
fn holding(holds: &[&str]) -> AppSettings {
    let mut s = with_instruction_key(danywhere_core::settings::PostProcessMode::WithInstructionKey);
    s.hold_keys = holds
        .iter()
        .enumerate()
        .map(|(n, keys)| EndKey {
            id: format!("hold_{n}"),
            shortcut: keys.to_string(),
            ..Default::default()
        })
        .collect();
    s
}

/// The combinations registered for instruction shortcut `id` in
/// `wanted`, its own binding's included.
fn instruction_combinations(wanted: &Registered, id: &str) -> Vec<String> {
    wanted
        .values()
        .filter(|b| danywhere_core::instruction_keys::instruction_id_of(&b.id) == Some(id))
        .map(|b| b.current_binding.clone())
        .collect()
}

fn has_combination(found: &[String], keys: &str) -> bool {
    found
        .iter()
        .any(|combination| danywhere_core::key_sides::identical_press(combination, keys))
}

#[test]
fn while_a_hold_key_is_held_the_instruction_key_is_taken_with_its_modifiers_too() {
    let s = holding(&["ctrl+space", "ctrl+shift+space", "ctrl+option+d"]);
    let found = instruction_combinations(&desired_on(&s, true, true, false), "tab");
    assert_eq!(found.len(), 4, "{found:?}");
    for keys in ["tab", "ctrl+tab", "ctrl+shift+tab", "ctrl+option+tab"] {
        assert!(has_combination(&found, keys), "{keys}: {found:?}");
    }
}

#[test]
fn the_instruction_key_with_a_hold_keys_modifiers_only_while_its_own_is_taken() {
    let s = holding(&["ctrl+space", "ctrl+option+d"]);
    assert!(instruction_combinations(&desired_on(&s, false, true, false), "tab").is_empty());
    assert!(instruction_combinations(&desired_on(&s, true, true, true), "tab").is_empty());
    let mut never = s.clone();
    never.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
    assert!(instruction_combinations(&desired_on(&never, true, true, false), "tab").is_empty());
}

#[test]
fn the_instruction_key_with_a_hold_keys_modifiers_leaves_another_shortcuts_combination_alone() {
    // An end shortcut on ⌃⇥: ⇥ held with ⌃Space stays that end.
    let mut s = holding(&["ctrl+space", "ctrl+shift+space"]);
    s.end_keys.push(send_key("ctrl+tab"));
    let wanted = desired_on(&s, true, true, false);
    assert_eq!(keys(&wanted, "end_key:send").as_deref(), Some("ctrl+tab"));
    let found = instruction_combinations(&wanted, "tab");
    assert!(!has_combination(&found, "ctrl+tab"), "{found:?}");
    assert!(has_combination(&found, "ctrl+shift+tab"), "{found:?}");
    assert!(has_combination(&found, "tab"), "{found:?}");
}

#[test]
fn every_hold_shortcut_is_taken_whatever_the_mode() {
    let s = with_instruction_key(danywhere_core::settings::PostProcessMode::Never);
    let wanted = desired_on(&s, false, true, false);
    let (_, second) = factory_keys();
    assert_eq!(
        keys(&wanted, "hold_key:hold_no_space").as_deref(),
        Some(second)
    );
}

#[test]
fn the_table_holds_what_was_noted_until_it_is_taken() {
    let mut following = following(&[("transcribe", "ctrl+space")]);
    let taken = following.take_all();
    assert_eq!(taken, vec![binding("transcribe", "ctrl+space")]);
    assert!(following.take_all().is_empty());
}

// ---- stepping aside for a key of DanyWhere's (`own_keys`) ----

fn by_place() -> danywhere_core::key_combo::keys_here::KeysHere {
    danywhere_core::key_combo::keys_here::KeysHere::by_place(
        danywhere_core::append_text::KeyPlatform::current(),
    )
}

fn hears_enter(binding: &ShortcutBinding) -> bool {
    danywhere_core::own_keys::heard_by(
        &binding.current_binding,
        danywhere_core::append_text::AppendKey::Enter,
        &by_place(),
    )
}

/// B records: its end shortcut on Enter, a start shortcut on ⌃Space.
fn b_records() -> (CallLog, Following) {
    let log = CallLog::default();
    let following = following(&[("transcribe", "ctrl+space"), ("end_key:send", "enter")]);
    (log, following)
}

const B: [(&str, &str); 2] = [("transcribe", "ctrl+space"), ("end_key:send", "enter")];

#[test]
fn a_shortcut_that_didnt_come_back_is_registered_again_at_once() {
    let mut passes = 0;
    let still = once_more_if_failed(|| {
        passes += 1;
        if passes == 1 {
            vec![("end_key:send".to_string(), "busy".to_string())]
        } else {
            Vec::new()
        }
    });
    assert_eq!((passes, still), (2, Vec::new()));

    let mut passes = 0;
    once_more_if_failed(|| {
        passes += 1;
        Vec::new()
    });
    assert_eq!(passes, 1, "nothing failed, nothing again");

    let mut passes = 0;
    let still = once_more_if_failed(|| {
        passes += 1;
        vec![("end_key:send".to_string(), "busy".to_string())]
    });
    assert_eq!(passes, 2, "once more, not forever");
    assert_eq!(still.len(), 1);
}

#[test]
fn only_the_shortcuts_on_the_key_step_aside_and_no_pass_brings_them_back_meanwhile() {
    let (log, mut following) = b_records();
    let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
    assert_eq!(
        following.take_off(&backend, hears_enter),
        Ok(true),
        "a shortcut was in the way"
    );
    assert_eq!(
        log.all(),
        [
            "tauri: unregister end_key:send enter",
            "let go (tauri): after end_key:send",
        ],
        "let go of before the key goes"
    );
    // The observer's pass in the moment, say: Enter stays off.
    assert_eq!(following.sync(&backend, || target(&B)), None);
    assert_eq!(log.lines(), ["tauri: unregister end_key:send enter"]);

    following.put_back();
    assert_eq!(following.sync(&backend, || target(&B)), Some(Vec::new()));
    assert_eq!(
        log.lines(),
        [
            "tauri: unregister end_key:send enter",
            "tauri: register end_key:send enter",
        ]
    );
    assert_eq!(
        registered_keys(&mut following),
        [
            ("end_key:send".to_string(), "enter".to_string()),
            ("transcribe".to_string(), "ctrl+space".to_string()),
        ]
    );
}

#[test]
fn a_shortcut_whose_recording_ended_in_the_moment_stays_off() {
    let (log, mut following) = b_records();
    let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
    following.take_off(&backend, hears_enter).unwrap();
    following.put_back();
    // The recording ended: only the start shortcut is wanted.
    following.sync(&backend, || target(&B[..1]));
    assert_eq!(log.lines(), ["tauri: unregister end_key:send enter"]);
    assert_eq!(
        registered_keys(&mut following),
        [("transcribe".to_string(), "ctrl+space".to_string())]
    );
}

#[test]
fn a_shortcut_changed_in_the_moment_comes_back_as_it_is_now() {
    let (log, mut following) = b_records();
    let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
    following.take_off(&backend, hears_enter).unwrap();
    following.put_back();
    following.sync(&backend, || {
        target(&[("transcribe", "ctrl+space"), ("end_key:send", "ctrl+enter")])
    });
    assert_eq!(
        log.lines(),
        [
            "tauri: unregister end_key:send enter",
            "tauri: register end_key:send ctrl+enter",
        ]
    );
}

#[test]
fn whether_a_shortcut_lies_on_the_key_is_told_without_taking_it_off() {
    let (log, following) = b_records();
    assert!(following.lies_on(hears_enter), "B's end shortcut on Enter");
    assert!(
        log.all().is_empty(),
        "nothing unregistered: {:?}",
        log.all()
    );
    let nothing = self::following(&[("transcribe", "ctrl+space")]);
    assert!(!nothing.lies_on(hears_enter));
}

#[test]
fn while_a_pass_holds_the_shortcuts_whether_one_lies_on_a_key_isnt_told() {
    let pass = lock(&FOLLOWING);
    let on_another_thread =
        std::thread::spawn(|| lies_on(danywhere_core::append_text::AppendKey::Enter, &by_place()))
            .join()
            .expect("no panic");
    drop(pass);
    assert_eq!(on_another_thread, None, "without waiting for the pass");
}

#[test]
fn nothing_on_the_key_is_nothing_in_its_way() {
    let log = CallLog::default();
    let mut following = following(&[("transcribe", "ctrl+space")]);
    let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);
    assert_eq!(following.take_off(&backend, hears_enter), Ok(false));
    assert!(
        log.all().is_empty(),
        "nothing unregistered: {:?}",
        log.all()
    );
}

#[test]
fn a_shortcut_that_cant_be_taken_off_is_an_error_and_the_others_come_back() {
    let log = CallLog::default();
    let mut following = following(&[("end_key:send", "enter"), ("transcribe", "enter")]);
    let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log)
        .refusing_unregister("transcribe");
    assert_eq!(
        following.take_off(&backend, hears_enter),
        Err("transcribe: transcribe refused".to_string())
    );
    following.put_back();
    following.sync(&backend, || {
        target(&[("end_key:send", "enter"), ("transcribe", "enter")])
    });
    assert_eq!(
        log.lines(),
        [
            "tauri: unregister end_key:send enter",
            "tauri: unregister transcribe enter",
            "tauri: register end_key:send enter",
        ]
    );
}

/// The settings on `platform` as stored, with a hold shortcut on ⌃M whose
/// combination ends a recording too.
fn a_hold_key_that_ends_too(platform: KeyPlatform) -> AppSettings {
    let mut s = with_start_key(get_default_settings(), "ctrl+space");
    s.keyboard_implementation = KeyboardImplementation::HandyKeys;
    let mut hold = s.hold_keys[0].clone();
    (hold.id, hold.shortcut) = ("m".to_string(), "ctrl+m".to_string());
    s.hold_keys.push(hold);
    let mut end = s.end_keys[0].clone();
    (end.id, end.shortcut) = ("end_m".to_string(), "ctrl+m".to_string());
    s.end_keys.push(end);
    s.default_values = Some(danywhere_core::profiles::ProfileValues::from_settings(&s));
    ensure_profiles(&mut s);
    danywhere_core::workflow::stored::settle(&mut s, platform, None);
    s
}

/// The box of `keys` at rest taken down in `layer`'s workflow, as the page
/// "Workflow" does it; returns what undoes it.
fn take_down(
    s: &mut AppSettings,
    layer: &str,
    keys: &str,
    platform: KeyPlatform,
) -> danywhere_core::workflow::edit::Edit {
    use danywhere_core::workflow::{edit::Edit, stored, On, REST};
    let exit = KeptWorkflows::default()
        .of(s, platform, s.keyboard_implementation)
        .made
        .workflow
        .exits_from(REST)
        .find(|exit| exit.on == On::Press && exit.keys.as_deref() == Some(keys))
        .expect("a box at rest")
        .id
        .clone();
    let done = stored::edit_layer(s, layer, &Edit::RemoveExit { exit }, platform).unwrap();
    stored::settle(s, platform, None);
    done.undo.expect("something changed")
}

/// DanyWhere: a hold shortcut's box at rest taken down on the page
/// "Workflow": the pass right after the change lets go of its key, and the
/// one after the box came back registers it again. Changed while a recording
/// runs, the recording keeps its keys until its end, so it can still be
/// ended by them; from the next recording on the end shortcut on that
/// combination is registered by itself (none on Linux).
#[test]
fn a_box_taken_down_at_rest_takes_its_key_along_at_once() {
    use danywhere_core::workflow::{stored, Followed};
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let library = KeyboardImplementation::HandyKeys;
        let whole = a_hold_key_that_ends_too(platform);
        let mut without = whole.clone();
        let undo = take_down(&mut without, "default", "ctrl+m", platform);
        let mut back = without.clone();
        stored::edit_layer(&mut back, "default", &undo, platform).unwrap();
        stored::settle(&mut back, platform, None);

        let wanted = |s: &AppSettings, recording: bool, followed: Option<&Followed>| Target {
            how: Default::default(),
            wanted: desired_following(
                s,
                "default",
                recording,
                true,
                platform,
                KeptWorkflows::default().of(s, platform, library),
                followed,
                &Default::default(),
            ),
            frozen: Vec::new(),
            held: Vec::new(),
            label: "the active profile".to_string(),
        };
        let log = CallLog::default();
        let backend = RecordingBackend::new(library, &log);
        let mut following = Following::new();
        let mut pass = |target: Target| {
            let before = log.lines().len();
            following.sync(&backend, || target);
            log.lines()[before..]
                .iter()
                .filter(|line| line.contains("ctrl+m") || line.contains("_key:m"))
                .filter(|line| !line.contains("instruction"))
                .cloned()
                .collect::<Vec<String>>()
        };
        let at_rest = pass(wanted(&whole, false, None));
        assert_eq!(at_rest.len(), 1, "{platform:?}: {at_rest:?}");
        let gone = pass(wanted(&without, false, None));
        assert!(
            gone.len() == 1 && gone[0].contains("unregister hold_key:m"),
            "{platform:?}: right after the change {gone:?}"
        );
        let again = pass(wanted(&back, false, None));
        assert!(
            again.len() == 1 && again[0].contains(": register hold_key:m"),
            "{platform:?}: right after it came back {again:?}"
        );

        // A recording runs, and the box is taken down meanwhile.
        let followed = Followed {
            layer: "default".to_string(),
            kept: KeptWorkflows::default().of(&whole, platform, library),
        };
        pass(wanted(&whole, true, Some(&followed)));
        let meanwhile = pass(wanted(&without, true, Some(&followed)));
        assert_eq!(meanwhile, Vec::<String>::new(), "{platform:?}");
        let over = pass(wanted(&without, false, Some(&followed)));
        assert!(
            over.len() == 1 && over[0].contains("unregister hold_key:m"),
            "{platform:?}: once the recording is over {over:?}"
        );
        let next = pass(wanted(&without, true, None));
        if platform == KeyPlatform::Linux {
            assert_eq!(next, Vec::<String>::new());
        } else {
            assert!(
                next.len() == 1 && next[0].contains(": register end_key:end_m"),
                "{platform:?}: during the next recording {next:?}"
            );
        }
    }
}

/// DanyWhere: a box taken down in one profile's workflow takes its key off
/// while that profile's keys apply only.
#[test]
fn a_box_taken_down_in_one_profile_leaves_the_others_keys() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let mut s = a_hold_key_that_ends_too(platform);
        let mut work = danywhere_core::profiles::profile_for_test(&s, "work", "Work", |_| {});
        work.apps = vec!["com.microsoft.VSCode".to_string()];
        s.profiles.push(work);
        danywhere_core::workflow::stored::settle(&mut s, platform, None);
        take_down(&mut s, "work", "ctrl+m", platform);
        let of = |front: &str| {
            let now = danywhere_core::app_profiles::settings_now(&s, Some(front));
            let kept = KeptWorkflows::default().of(&now, platform, s.keyboard_implementation);
            desired_with(
                &now,
                false,
                true,
                platform,
                s.keyboard_implementation,
                &kept,
            )
        };
        assert_eq!(
            keys(&of("com.apple.TextEdit"), "hold_key:m").as_deref(),
            Some("ctrl+m"),
            "{platform:?}: the defaults keep it"
        );
        assert_eq!(
            keys(&of("com.microsoft.VSCode"), "hold_key:m"),
            None,
            "{platform:?}: gone where it was taken down"
        );
    }
}

/// DanyWhere: a start shortcut moved in the key lists while a locked
/// recording runs: the recording keeps the workflow it began with, and so
/// do the shortcuts registered during it, so its old combination still
/// reaches the run (which knows only it); a change of the profile whose
/// keys apply is followed at once (A239), and at rest the new keys count.
#[test]
fn during_a_recording_the_shortcuts_mean_the_workflow_the_run_kept() {
    use danywhere_core::workflow::Followed;
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let implementation = KeyboardImplementation::HandyKeys;
        let mut before = get_default_settings();
        before.keyboard_implementation = implementation;
        let make = |settings: &AppSettings| {
            std::sync::Arc::new(danywhere_core::workflow::make(
                &danywhere_core::profiles::ProfileValues::from_settings(settings),
                settings.hold_threshold_ms,
                platform,
                implementation,
            ))
        };
        let began = make(&before);
        let start = before.start_keys[0].clone();
        let binding = danywhere_core::start_keys::start_binding_id(&start.id);
        let mut after = before.clone();
        after.start_keys[0].shortcut = "f10".to_string();
        let fresh = make(&after);
        let kept_by_run = Followed {
            layer: "default".to_string(),
            kept: began.clone(),
        };
        let during = desired_following(
            &after,
            "default",
            true,
            true,
            platform,
            fresh.clone(),
            Some(&kept_by_run),
            &Default::default(),
        );
        assert_eq!(
            keys(&during, &binding).as_deref(),
            Some(start.shortcut.as_str()),
            "{platform:?}: the run's start key stays registered"
        );
        let switched = desired_following(
            &after,
            "profile_1795300000001",
            true,
            true,
            platform,
            fresh.clone(),
            Some(&kept_by_run),
            &Default::default(),
        );
        assert_eq!(
            keys(&switched, &binding).as_deref(),
            Some("f10"),
            "{platform:?}: another profile's keys are followed"
        );
        let at_rest = desired_following(
            &after,
            "default",
            false,
            true,
            platform,
            fresh,
            Some(&kept_by_run),
            &Default::default(),
        );
        assert_eq!(
            keys(&at_rest, &binding).as_deref(),
            Some("f10"),
            "{platform:?}"
        );
    }
}

/// The default settings with handy-keys, the workflow `kept` made of them
/// on `platform` and kept by a recording of the defaults' keys, and the
/// settings since, with the first start key moved to F10.
fn start_moved_during_a_recording(
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
) -> (AppSettings, AppSettings, danywhere_core::workflow::Followed) {
    let mut before = get_default_settings();
    before.keyboard_implementation = implementation;
    let began = std::sync::Arc::new(danywhere_core::workflow::make(
        &danywhere_core::profiles::ProfileValues::from_settings(&before),
        before.hold_threshold_ms,
        platform,
        implementation,
    ));
    let mut after = before.clone();
    after.start_keys[0].shortcut = "f10".to_string();
    let followed = danywhere_core::workflow::Followed {
        layer: "default".to_string(),
        kept: began,
    };
    (before, after, followed)
}

#[test]
fn during_a_recording_a_press_means_the_keys_of_the_workflow_the_run_kept() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let (before, after, followed) =
            start_moved_during_a_recording(platform, KeyboardImplementation::HandyKeys);
        let workflows = KeptWorkflows::new();
        workflows.follow(Some(followed.clone()));
        let (keys, kept) = keys_meant(&after, "default", platform, &workflows);
        assert!(
            std::sync::Arc::ptr_eq(&kept, &followed.kept),
            "{platform:?}: the run's workflow"
        );
        assert_eq!(
            keys.start_keys[0].shortcut, before.start_keys[0].shortcut,
            "{platform:?}: its keys"
        );
        // Another profile's keys apply: followed at once (A239).
        let (keys, kept) = keys_meant(&after, "profile_1795300000001", platform, &workflows);
        assert!(
            !std::sync::Arc::ptr_eq(&kept, &followed.kept),
            "{platform:?}"
        );
        assert_eq!(keys.start_keys[0].shortcut, "f10", "{platform:?}");
        // At rest: the keys of now.
        workflows.follow(None);
        let (keys, _) = keys_meant(&after, "default", platform, &workflows);
        assert_eq!(keys.start_keys[0].shortcut, "f10", "{platform:?}");
    }
}

#[test]
fn during_a_recording_the_secure_input_fallback_means_the_workflow_the_run_kept() {
    let (before, after, followed) =
        start_moved_during_a_recording(KeyPlatform::Macos, KeyboardImplementation::Tauri);
    let binding = danywhere_core::start_keys::start_binding_id(&before.start_keys[0].id);
    let workflows = KeptWorkflows::new();
    workflows.follow(Some(followed));
    let during = shadows_in(&after, "default", true, true, &workflows);
    assert_eq!(
        keys(&during, &binding).as_deref(),
        Some(before.start_keys[0].shortcut.as_str())
    );
    workflows.follow(None);
    let at_rest = shadows_in(&after, "default", false, true, &workflows);
    assert_eq!(keys(&at_rest, &binding).as_deref(), Some("f10"));
}

#[test]
fn during_a_recording_nobody_changed_the_secure_input_fallback_registers_what_it_did_before() {
    // Lists in which handy-keys' workflow asks for an instruction key with
    // a hold key's modifiers that Tauri's doesn't (Return with ⇧ held,
    // where a hold shortcut lies on ⇧Return).
    let mut settings = get_default_settings();
    let entry = |id: &str, shortcut: &str| {
        let mut entry = settings.end_keys[0].clone();
        entry.id = id.to_string();
        entry.shortcut = shortcut.to_string();
        entry
    };
    let start = danywhere_core::start_keys::StartKey {
        id: "start_0".to_string(),
        shortcut: "ctrl+option+return".to_string(),
    };
    let holds = vec![
        entry("hold_0", "option+space"),
        entry("hold_1", "fn+f7"),
        entry("hold_2", "shift+return"),
    ];
    let ends = vec![entry("end_0", "return"), entry("end_1", "ctrl+space")];
    let instructions = vec![entry("instruction_0", "return")];
    settings.start_keys = vec![start];
    settings.hold_keys = holds;
    settings.end_keys = ends;
    settings.instruction_keys = instructions;
    settings.post_process_mode = danywhere_core::settings::PostProcessMode::Always;
    settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
    let workflows = KeptWorkflows::new();
    // As the app keeps it: made with the settings' library.
    let began = workflows.of(
        &settings,
        KeyPlatform::Macos,
        settings.keyboard_implementation,
    );
    let before = shadows_in(&settings, "default", true, true, &workflows);
    workflows.follow(Some(danywhere_core::workflow::Followed {
        layer: "default".to_string(),
        kept: began,
    }));
    let during = shadows_in(&settings, "default", true, true, &workflows);
    assert_eq!(during, before);
    assert_eq!(
        keys(&during, "instruction_key:instruction_0#held:shift"),
        None
    );
}

/// The settings on macOS with handy-keys: ⌃Space and ⌥D start, ⌃X holds,
/// ⌃Space and ⌃↩ end, in the defaults and in the profile "Work" that
/// follows them; and `layer`'s workflow changed on the page: ⌥D's box at
/// rest taken away, the end on ⌃↩ moved to ⌃F10, and a start box added at
/// rest on ⌃F11.
fn a_changed_workflow_in(layer: &str) -> AppSettings {
    use danywhere_core::workflow::edit::{Edit, Target};
    use danywhere_core::workflow::{stored, Action, On, Step, REST};
    let platform = KeyPlatform::Macos;
    let mut s = with_start_key(get_default_settings(), "ctrl+space");
    s.keyboard_implementation = KeyboardImplementation::HandyKeys;
    let mut second = s.start_keys[0].clone();
    (second.id, second.shortcut) = ("gone".to_string(), "alt+d".to_string());
    s.start_keys.push(second);
    let entry = |id: &str, shortcut: &str| EndKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
        ..s.end_keys[0].clone()
    };
    let (hold, ends) = (
        entry("x", "ctrl+x"),
        vec![entry("press", "ctrl+space"), entry("enter", "ctrl+return")],
    );
    (s.hold_keys, s.end_keys) = (vec![hold], ends);
    s.default_values = Some(danywhere_core::profiles::ProfileValues::from_settings(&s));
    ensure_profiles(&mut s);
    let mut work = danywhere_core::profiles::profile_for_test(&s, "work", "Work", |_| {});
    work.apps = vec!["com.microsoft.VSCode".to_string()];
    s.profiles.push(work);
    stored::settle(&mut s, platform, None);

    let front = (layer == "work").then_some("com.microsoft.VSCode");
    let now = danywhere_core::app_profiles::settings_now(&s, front);
    let kept = KeptWorkflows::default().of(&now, platform, s.keyboard_implementation);
    let on = |keys: &str| {
        let exits = kept.made.workflow.exits.iter();
        exits
            .filter(|exit| exit.on == On::Press && exit.keys.as_deref() == Some(keys))
            .cloned()
            .collect::<Vec<_>>()
    };
    let gone = on("alt+d").into_iter().find(|exit| exit.from == REST);
    let ends = on("ctrl+return");
    let end = ends
        .iter()
        .find(|exit| rests(&kept.made.workflow.exits, exit.to))
        .unwrap()
        .clone();
    let mut edits = vec![Edit::RemoveExit {
        exit: gone.unwrap().id,
    }];
    // Its release too, without which the end wouldn't run.
    edits.push(Edit::RenameKey {
        from: "ctrl+return".to_string(),
        to: "ctrl+f10".to_string(),
    });
    let add = |from: Target, to: Target, steps: Vec<Step>, like: Option<String>| Edit::AddExit {
        from,
        on: On::Press,
        keys: Some("ctrl+f11".to_string()),
        ms: None,
        to,
        steps,
        like,
    };
    let start = vec![Step::of(Action::StartRecording)];
    edits.push(add(Target::Circle(REST), Target::New(1), start, None));
    edits.push(add(
        Target::New(1),
        Target::Circle(REST),
        end.steps.clone(),
        Some(end.id.clone()),
    ));
    stored::edit_layer(&mut s, layer, &Edit::Several { edits }, platform).unwrap();
    stored::settle(&mut s, platform, None);
    s
}

/// DanyWhere: while another app holds the keys (Secure Input), the
/// fallback registers what the changed workflow registers otherwise, at
/// rest and during a recording, one it follows too; a box taken away stays
/// away.
#[test]
fn under_secure_input_a_changed_workflow_registers_its_own_keys() {
    use danywhere_core::workflow::Followed;
    let service = true;
    for (layer, front) in [
        ("default", None),
        ("work", Some("com.microsoft.VSCode")),
        // The defaults' changed workflow in the profile that follows it.
        ("default", Some("com.microsoft.VSCode")),
    ] {
        let s = a_changed_workflow_in(layer);
        let now = danywhere_core::app_profiles::settings_now(&s, front);
        let workflows = KeptWorkflows::new();
        let kept = workflows.of(&now, KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
        let otherwise = |recording| {
            desired_with(
                &now,
                recording,
                service,
                KeyPlatform::Macos,
                KeyboardImplementation::HandyKeys,
                &kept,
            )
        };
        for (recording, follows) in [(false, false), (true, false), (true, true)] {
            workflows.follow(follows.then(|| Followed {
                layer: "default".to_string(),
                kept: kept.clone(),
            }));
            let what = format!("{layer}, {front:?}, recording {recording}, follows {follows}");
            let fallback = shadows_in(&now, "default", recording, service, &workflows);
            assert_eq!(fallback, otherwise(recording), "{what}");
            let combinations: Vec<String> = fallback.values().map(keys_of).collect();
            let has = |keys: &str| combinations.iter().any(|other| other == keys);
            assert!(!has("alt+d"), "{what}: the box taken away");
            assert!(!has("ctrl+return"), "{what}: the end's old key");
            assert!(has("ctrl+f11"), "{what}: the box added");
            assert_eq!(has("ctrl+f10"), recording, "{what}: the end's new key");
        }
    }
}

/// DanyWhere: what the app says of the lock comes from the same workflow:
/// with an end that doesn't get through, the way out is a start shortcut
/// the workflow still has at rest, never one taken away, and the end is
/// named by the key the workflow gives it.
#[test]
fn the_lock_is_told_by_the_changed_workflow_s_keys() {
    use danywhere_core::workflow::edit::Edit;
    use danywhere_core::workflow::{stored, On, REST};
    let mut s = a_changed_workflow_in("default");
    let lock = |s: &AppSettings, stopped: &[&str]| {
        let now = danywhere_core::app_profiles::settings_now(s, None);
        let stopped: Vec<String> = stopped.iter().map(|id| id.to_string()).collect();
        locked_keys(&now, "default", true, &KeptWorkflows::new()).lock(&stopped, None)
    };
    let first = lock(&s, &["end_key:enter", "cancel"]);
    assert_eq!(first.ends, ["ctrl+f10"]);
    assert_eq!(first.others, [s.bindings["cancel"].current_binding.clone()]);
    assert_eq!(first.end_with.as_deref(), Some("ctrl+space"));
    // The first start's box goes too: the one added is left, not ⌥D.
    let workflow = s.default_values.as_ref().unwrap().workflow.clone();
    let workflow = danywhere_core::workflow::Workflow::from_json(&workflow.unwrap()).unwrap();
    let exit = workflow
        .exits_from(REST)
        .find(|exit| exit.on == On::Press && exit.keys.as_deref() == Some("ctrl+space"))
        .unwrap()
        .id
        .clone();
    let platform = KeyPlatform::Macos;
    stored::edit_layer(&mut s, "default", &Edit::RemoveExit { exit }, platform).unwrap();
    stored::settle(&mut s, platform, None);
    let next = lock(&s, &["end_key:enter"]);
    assert_eq!(next.end_with.as_deref(), Some("ctrl+f11"));
}

/// DanyWhere: ⌃F9 leads from rest to a circle whose key back is the left
/// ⌃F9. While another app holds the keys (Secure Input) both are one key, so
/// the fallback keeps the registration that got the press until the key is
/// up, and registers the circle's own then.
#[test]
fn the_secure_input_fallback_keeps_a_key_that_is_down_as_it_registered_it() {
    use danywhere_core::transcription_coordinator::Standing;
    use danywhere_core::workflow::edit::{Edit, Target};
    use danywhere_core::workflow::{stored, Exit, On, REST};
    let platform = KeyPlatform::Macos;
    let mut settings = a_changed_workflow_in("default");
    let add = |from: Target, keys: &str, to: Target| Edit::AddExit {
        from,
        on: On::Press,
        keys: Some(keys.to_string()),
        ms: None,
        to,
        steps: Vec::new(),
        like: None,
    };
    let edits = vec![
        add(Target::Circle(REST), "ctrl+f9", Target::New(1)),
        add(Target::New(1), "ctrl_left+f9", Target::Circle(REST)),
    ];
    stored::edit_layer(&mut settings, "default", &Edit::Several { edits }, platform).unwrap();
    stored::settle(&mut settings, platform, None);
    let workflows = KeptWorkflows::new();
    let on_f9 = |set: Registered| -> Vec<ShortcutBinding> {
        let f9 = set.into_values();
        f9.filter(|one| one.current_binding.ends_with("f9"))
            .collect()
    };
    let shadows = |registered: &[ShortcutBinding]| {
        let shadows = shadows_beside(registered, &settings, "default", false, true, &workflows);
        on_f9(shadows)
    };
    let at_rest = shadows(&[]);
    assert_eq!(at_rest.len(), 1);
    assert_eq!(at_rest[0].current_binding, "ctrl+f9");
    let kept = workflows.of(&settings, platform, KeyboardImplementation::Tauri);
    let other = |exit: &&Exit| exit.keys.as_deref() == Some("ctrl_left+f9");
    let there = kept.made.workflow.exits.iter().find(other).unwrap().from;
    let stand = |held: &[&str]| {
        workflows.stand(Standing::in_circle(kept.clone(), there, held));
    };
    stand(&["ctrl+f9"]);
    assert_eq!(shadows(&at_rest), at_rest);
    stand(&[]);
    let own = shadows(&at_rest);
    assert_eq!(own.len(), 1);
    assert_eq!(own[0].current_binding, "ctrl_left+f9");
    assert_ne!(own[0].id, at_rest[0].id);
}

/// A pass needs the app itself, so its text is read: each one, and so each change
/// of the application in front, tells who hears the recording which profile it
/// would end in (`TranscriptionManager::profile_in_front`).
#[test]
fn every_pass_tells_who_hears_the_recording_which_profile_is_in_front() {
    let source = include_str!("../profile_sync.rs");
    let (_, pass) = source.split_once("\nfn carry_out(").expect("the pass");
    let (pass, _) = pass.split_once("\n}\n").expect("its end");
    let (_, told) = (pass.split_once("settings_now(&settings, front.as_deref())"))
        .expect("the profile by the application in front");
    assert!(told.contains(".profile_in_front("));
}
