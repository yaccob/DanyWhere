//! A profile exported and imported does what the original does: through the
//! app's own way (`import_stored`), on the same computer, on one with other
//! defaults and between the systems.
//!
//! What differs on purpose:
//! - the name and id, the applications another profile here has, and that a
//!   value the profile followed the defaults in there is its own where they
//!   say something else here; what was its own stays its own;
//! - the API keys: only the provider's travels, with a password;
//! - the workflow of a profile that followed the defaults there: it follows
//!   the ones here;
//! - the hold time of a workflow nobody changed: it is this computer's;
//! - what the person doesn't allow (`profile_import_steps`), here all of it;
//! - keys of one of the whole app's shortcuts here, left out and named.

use serde_json::{json, Value};

use super::*;
use crate::append_text::KeyPlatform;
use crate::fake_app::FakeApp;
use crate::profile_layers::{remove_entry, set_entry, set_value, Scope};
use crate::settings::PostProcessMode;
use crate::workflow::edit::{Edit, Target};
use crate::workflow::stored::{edit_layer, holds_own, lossless, of_layer, runs};
use crate::workflow::{Action, Exit, On, Workflow, REST};

pub(super) const ID: &str = "profile_1795300000001";

fn system() -> KeyPlatform {
    crate::settings::system_platform()
}

fn scope() -> Scope {
    Scope::Profile { id: ID.to_string() }
}

/// The parts of a profile a test combines, one bit each.
const HOLD: u32 = 1;
const OWN_END: u32 = 2;
const MODE: u32 = 4;
const SWITCHED_OFF: u32 = 8;
const DIAGRAM: u32 = 16;
const NAMES: u32 = 32;
const ALL: u32 = 64;

/// A computer as DanyWhere starts there for the first time, with a library
/// of two prompts, the second one inactive.
pub(super) fn computer(platform: KeyPlatform) -> AppSettings {
    let facts = crate::settings::SystemFacts {
        platform: Some(platform),
        ..Default::default()
    };
    let mut settings = crate::settings::loaded_for(&facts, json!({}));
    settings.post_process_prompts = vec![
        prompt("p1", "Diktat", "Clean it up."),
        prompt("p2", "Mail", "Make an email of it."),
    ];
    let order = vec![
        crate::prompt_library::PromptOrderEntry::new("p1", true),
        crate::prompt_library::PromptOrderEntry::new("p2", false),
    ];
    settings.post_process_prompt_order = order.clone();
    settings
        .default_values
        .as_mut()
        .unwrap()
        .post_process_prompt_order = order;
    settled(settings, platform)
}

/// One whose defaults say something else: the hold time, the language, the
/// workflow changed in the diagram, another prompt under the id `p2`.
fn other_computer(platform: KeyPlatform) -> AppSettings {
    let mut settings = computer(platform);
    settings.post_process_prompts[1] = prompt("p2", "Liste", "Make a list of it.");
    settings.hold_threshold_ms = 700;
    set_value(
        &mut settings,
        &Scope::Defaults,
        "selected_language",
        json!("fr"),
    )
    .unwrap();
    let settings = settled(settings, platform);
    changed(
        settings,
        "default",
        vec![Edit::SetHoldMs { ms: 900 }],
        platform,
    )
}

pub(super) fn prompt(id: &str, name: &str, text: &str) -> LLMPrompt {
    LLMPrompt {
        id: id.to_string(),
        name: name.to_string(),
        prompt: text.to_string(),
    }
}

pub(super) fn settled(mut settings: AppSettings, platform: KeyPlatform) -> AppSettings {
    let _ = crate::workflow::stored::settle(&mut settings, platform, None);
    settings
}

pub(super) fn changed(
    mut settings: AppSettings,
    layer: &str,
    edits: Vec<Edit>,
    platform: KeyPlatform,
) -> AppSettings {
    edit_layer(&mut settings, layer, &Edit::Several { edits }, platform).expect("the change");
    settled(settings, platform)
}

/// The exit of `workflow` that ends a recording by a press.
fn press_end(workflow: &Workflow) -> Exit {
    workflow
        .exits
        .iter()
        .find(|exit| {
            exit.on == On::Press
                && exit.from != REST
                && crate::workflow::complete::testing::rests(&workflow.exits, exit.to)
                && exit.steps.first().map(|step| &step.action) == Some(&Action::StopRecording)
        })
        .cloned()
        .expect("an end")
}

fn workflow_in(settings: &AppSettings, id: &str) -> Workflow {
    Workflow::from_json(of_layer(settings, id).expect("a workflow")).expect("reads")
}

/// `settings` with a profile that has `parts` of its own.
pub(super) fn with_profile(
    settings: AppSettings,
    parts: u32,
    platform: KeyPlatform,
) -> AppSettings {
    let mut settings = settings;
    let profile = crate::profiles::profile_for_test(&settings, ID, "Work", |_| {});
    settings.profiles.push(profile);
    if parts & OWN_END != 0 {
        let end = crate::end_keys::EndKey {
            id: "end_1795300000009".to_string(),
            name: "Senden".to_string(),
            shortcut: "ctrl+f12".to_string(),
            append_text: "{Enter}".to_string(),
            post_processes: true,
            // Not one of the profile's active prompts.
            prompt_id: "p2".to_string(),
            ..Default::default()
        };
        let entry = serde_json::to_value(&end).unwrap();
        set_entry(&mut settings, &scope(), "end_keys", &end.id, entry).expect("its end");
    }
    if parts & MODE != 0 {
        let mode = serde_json::to_value(PostProcessMode::Always).unwrap();
        set_value(&mut settings, &scope(), "post_process_mode", mode).expect("its mode");
    }
    if parts & SWITCHED_OFF != 0 {
        let gone = settings.instruction_keys[0].id.clone();
        remove_entry(&mut settings, &scope(), "instruction_keys", &gone).expect("switched off");
    }
    if parts & NAMES != 0 {
        for (field, value) in [
            ("word_list_llm_check", json!(true)),
            ("custom_words", json!(["Sharplight"])),
            ("profile_words", json!(["DanyWhere"])),
        ] {
            set_value(&mut settings, &scope(), field, value).expect(field);
        }
    }
    let mut settings = settled(settings, platform);
    if parts & HOLD != 0 {
        settings = changed(settings, ID, vec![Edit::SetHoldMs { ms: 450 }], platform);
    }
    if parts & DIAGRAM != 0 {
        let workflow = workflow_in(&settings, ID);
        let end = press_end(&workflow);
        let edits = vec![
            Edit::AddExit {
                from: Target::Circle(REST),
                on: On::Press,
                keys: Some("ctrl+f10".to_string()),
                ms: None,
                to: Target::Circle(end.from),
                steps: vec![crate::workflow::Step::of(Action::StartRecording)],
                like: None,
            },
            Edit::AddExit {
                from: Target::Circle(end.from),
                on: On::Press,
                keys: Some("ctrl+f10".to_string()),
                ms: None,
                to: Target::Circle(REST),
                steps: end.steps.clone(),
                like: Some(end.id.clone()),
            },
            Edit::SetCircleName {
                circle: Target::Circle(end.from),
                name: Some("Sprechen".to_string()),
            },
        ];
        settings = changed(settings, ID, edits, platform);
    }
    settings
}

/// What layer `id` does: its values, the workflow that runs for it and the
/// texts of its prompts, as whoever dictates meets them.
pub(super) fn behavior(settings: &AppSettings, id: &str, platform: KeyPlatform) -> Value {
    let values = profiles::values_of(settings, id).expect("the layer");
    let values = crate::workflow::stored::followed(settings, values);
    let library = settings.keyboard_implementation;
    let (made, _) = runs(&values, settings.hold_threshold_ms, platform, library);
    let text = |id: &str| {
        settings
            .post_process_prompts
            .iter()
            .find(|prompt| prompt.id == id)
            .map(|prompt| prompt.prompt.clone())
    };
    let mut workflow = made.workflow;
    workflow.extra.clear();
    for step in workflow
        .exits
        .iter_mut()
        .flat_map(|exit| exit.steps.iter_mut())
    {
        step.prompt_id = step
            .prompt_id
            .as_deref()
            .map(|id| format!("{:?}", text(id)));
    }
    let active: Vec<_> = values
        .post_process_prompt_order
        .iter()
        .filter(|entry| entry.active)
        .map(|entry| text(&entry.id))
        .collect();
    let mut values = serde_json::to_value(&values).unwrap();
    let fields = values.as_object_mut().unwrap();
    for not_compared in [
        "workflow",
        "post_process_api_keys",
        "post_process_prompt_order",
    ] {
        fields.remove(not_compared);
    }
    for list in crate::workflow::stored::LISTS {
        for entry in values[list].as_array_mut().unwrap() {
            if let Some(id) = entry.get("prompt_id").and_then(Value::as_str) {
                entry["prompt_id"] = json!(text(id));
            }
        }
    }
    json!({ "values": values, "workflow": workflow, "prompts": active })
}

/// The names of what differs between two [`behavior`]s, so that a failure
/// can be read.
pub(super) fn differences(a: &Value, b: &Value, at: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys().filter(|key| !x.contains_key(*key))) {
                let (x, y) = (&a[key.as_str()], &b[key.as_str()]);
                differences(x, y, &format!("{at}.{key}"), out);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (x, y)) in x.iter().zip(y).enumerate() {
                differences(x, y, &format!("{at}[{i}]"), out);
            }
        }
        _ if a == b => {}
        (Value::Array(x), Value::Array(y)) => {
            out.push(format!("{at}: {} entries, now {}", x.len(), y.len()));
        }
        _ => out.push(format!("{at}: {a}, now {b}")),
    }
}

/// Imports `yaml` into `app` as the window's command does, with all the
/// dialog asks for allowed; the id.
fn import(app: &FakeApp, yaml: &str) -> String {
    let shown = preview(yaml, &app.settings()).expect("a preview");
    assert_eq!(shown.workflow_not_taken, None);
    let (keep, consent) = (KeyConflictChoice::Keep, &shown.needs_consent);
    import_stored(app, yaml, None, keep, consent, 1_795_300_000_777)
        .expect("imported")
        .profile
        .expect("a profile")
        .id
}

/// What profile [`ID`] of `from` does, as it has to on `onto`: with a
/// changed workflow of its own the same; with one of its lists' the hold
/// time there; where it follows the defaults, the defaults' workflow there.
fn expected(from: &AppSettings, onto: &AppSettings, platform: KeyPlatform) -> Value {
    let mut expected = behavior(from, ID, platform);
    if !holds_own(from, ID) {
        expected["workflow"] = behavior(onto, "default", platform)["workflow"].clone();
    } else if lossless(of_layer(from, ID).unwrap()) {
        expected["workflow"]["hold_ms"] = json!(onto.hold_threshold_ms);
    }
    expected
}

/// Every combination of parts, exported from one computer and imported on
/// `onto`: the names of those that do something else, with what.
fn combinations(onto: &dyn Fn(&AppSettings) -> AppSettings) {
    let mut wrong = Vec::new();
    for parts in 0..ALL {
        let from = FakeApp::with(&with_profile(computer(system()), parts, system())).settings();
        let yaml = build_export(&from, ID, "Standard", None).expect("a file");
        let app = FakeApp::with(&onto(&from));
        let before = app.settings();
        let id = import(&app, &yaml);
        let after = app.settings();
        let mut found = Vec::new();
        differences(
            &expected(&from, &before, system()),
            &behavior(&after, &id, system()),
            "",
            &mut found,
        );
        if holds_own(&from, ID) != holds_own(&after, &id) {
            found.push(format!("its own workflow: {}", holds_own(&after, &id)));
        }
        if !found.is_empty() {
            found.truncate(4);
            wrong.push(format!("parts {parts:06b}: {}", found.join("; ")));
        }
    }
    let text = wrong.join("\n");
    assert!(wrong.is_empty(), "{} of {ALL}:\n{text}", wrong.len());
}

#[test]
fn on_the_same_computer_an_imported_profile_does_what_the_original_does() {
    combinations(&|from| from.clone());
}

#[test]
fn on_a_computer_with_other_defaults_an_imported_profile_does_what_the_original_does() {
    combinations(&|_| other_computer(system()));
}

#[test]
fn between_the_systems_a_changed_workflow_stays_what_it_is() {
    use KeyPlatform::{Linux, Macos, Windows};
    for there in [Macos, Windows, Linux] {
        for here in [Macos, Windows, Linux] {
            for parts in [HOLD, DIAGRAM, HOLD | OWN_END | MODE | DIAGRAM | NAMES] {
                let from = with_profile(computer(there), parts, there);
                let yaml = build_export(&from, ID, "Standard", None).expect("a file");
                let mut onto = other_computer(here);
                let (profile, _) = read_import(&yaml, None).unwrap();
                let defaults = profiles::default_values(&onto);
                let consent = profile_import_trust::needs_consent(
                    &profile.values,
                    &defaults,
                    &profile.held_own.clone().unwrap_or_default(),
                );
                let brought =
                    bring_in(&mut onto, &yaml, profile, None, &consent, 7, here).expect("in");
                let name = format!("{there:?} to {here:?}, parts {parts:06b}");
                assert_eq!(brought.workflow, Taken::Own, "{name}");
                let onto = settled(onto, here);
                let id = brought.result.profile.unwrap().id;
                let mut found = Vec::new();
                let theirs = &behavior(&from, ID, there)["workflow"];
                let ours = &behavior(&onto, &id, here)["workflow"];
                differences(theirs, ours, "", &mut found);
                assert!(found.is_empty(), "{name}: {found:?}");
            }
        }
    }
}

#[test]
fn a_prompt_only_a_step_names_comes_along_and_joins_the_library_inactive() {
    let from = with_profile(computer(system()), OWN_END | MODE | DIAGRAM, system());
    let yaml = build_export(&from, ID, "Standard", None).unwrap();
    let app = FakeApp::with(&other_computer(system()));
    let id = import(&app, &yaml);
    let after = app.settings();
    let texts: Vec<&str> = after
        .post_process_prompts
        .iter()
        .map(|prompt| prompt.prompt.as_str())
        .collect();
    assert_eq!(
        texts,
        ["Clean it up.", "Make a list of it.", "Make an email of it."]
    );
    let mail = &after.post_process_prompts[2];
    let values = profiles::values_of(&after, &id).unwrap();
    let mut order = values.post_process_prompt_order.iter();
    let entry = order
        .find(|entry| entry.id == mail.id)
        .expect("in the order");
    assert!(!entry.active);
    let steps = workflow_in(&after, &id).exits;
    let mut steps = steps.iter().flat_map(|exit| &exit.steps);
    assert!(steps.any(|step| step.prompt_id.as_ref() == Some(&mail.id)));
}

#[test]
fn an_own_workflow_the_same_as_the_defaults_here_stays_its_own() {
    let from = with_profile(computer(system()), HOLD, system());
    let yaml = build_export(&from, ID, "Standard", None).unwrap();
    let onto = computer(system());
    let onto = changed(onto, "default", vec![Edit::SetHoldMs { ms: 450 }], system());
    let app = FakeApp::with(&onto);
    let id = import(&app, &yaml);
    crate::settings::update(&app.file, |settings| {
        *settings = changed(
            settings.clone(),
            "default",
            vec![Edit::SetHoldMs { ms: 900 }],
            system(),
        );
        Ok(())
    })
    .unwrap();
    assert_eq!(workflow_in(&app.settings(), &id).hold_ms, 450);
}

#[test]
fn a_file_from_before_the_note_brings_its_changed_workflow_and_an_older_app_reads_the_new_one() {
    let from = with_profile(computer(system()), HOLD, system());
    let yaml = build_export(&from, ID, "Standard", None).unwrap();
    // An older app reads a profile without the note.
    let older: ProfileExportFile<Profile> = profile_export::from_yaml(&yaml).unwrap();
    assert!(older.profile.values.workflow.is_some());
    let old: String = yaml
        .lines()
        .filter(|line| !line.contains("own_workflow"))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_ne!(old, yaml);
    let app = FakeApp::with(&computer(system()));
    let id = import(&app, &old);
    assert_eq!(workflow_in(&app.settings(), &id).hold_ms, 450);
}

#[test]
fn the_preview_names_the_workflow_and_the_keys_and_who_has_them_here() {
    let from = with_profile(computer(system()), DIAGRAM, system());
    let yaml = build_export(&from, ID, "Standard", None).unwrap();
    let mut onto = computer(system());
    let shown = preview(&yaml, &onto).unwrap();
    assert!(shown.own_workflow);
    assert_eq!(shown.workflow_not_taken, None);
    let ctrl_f10 = |shown: &ImportPreview| {
        let mut keys = shown.keys.iter().filter(|key| key.keys == "ctrl+f10");
        let key = keys.next().cloned().expect("named");
        assert!(keys.next().is_none(), "once");
        key
    };
    assert_eq!(ctrl_f10(&shown).taken_by, None);
    assert!(ctrl_f10(&shown).works_here);
    let cancel = &from.default_values.as_ref().unwrap().bindings["cancel"];
    let cancel = &cancel.current_binding;
    assert!(shown.keys.iter().any(|key| &key.keys == cancel));

    // The keys are a whole app's here: the workflow can't come in, the
    // lists make the profile's, and nothing of the file's is kept.
    let paste = onto.bindings.get_mut("paste_last_transcript").unwrap();
    paste.current_binding = "ctrl+f10".to_string();
    let app = FakeApp::with(&onto);
    let shown = preview(&yaml, &app.settings()).unwrap();
    let paste = "paste_last_transcript".to_string();
    assert_eq!(ctrl_f10(&shown).taken_by, Some(paste.clone()));
    assert!(!shown.own_workflow);
    let why = WorkflowNotTaken::KeyTaken {
        keys: "ctrl+f10".to_string(),
        binding: paste,
    };
    assert_eq!(shown.workflow_not_taken, Some(why));
    let consent = ImportConsent::default();
    let keep = KeyConflictChoice::Keep;
    let result = import_stored(&app, &yaml, None, keep, &consent, 9).unwrap();
    let id = result.profile.unwrap().id;
    let runs = workflow_in(&app.settings(), &id);
    assert!(!runs
        .exits
        .iter()
        .any(|exit| exit.keys.as_deref() == Some("ctrl+f10")));
    let kept = app.file.kept().unwrap_or_default()["layers"][id.as_str()].to_string();
    assert!(!kept.contains("ctrl+f10"), "{kept}");

    // An application another profile here has is named before.
    let mut from = with_profile(computer(system()), 0, system());
    from.profiles[0].apps = vec!["a.b".to_string(), "c.d".to_string()];
    let yaml = build_export(&from, ID, "Standard", None).unwrap();
    from.profiles[0].apps.pop();
    let shown = preview(&yaml, &from).unwrap();
    assert_eq!(
        (shown.apps, shown.dropped_apps),
        (vec!["c.d".to_string()], vec!["a.b".to_string()])
    );

    // One without changes brings none.
    let from = with_profile(computer(system()), 0, system());
    let yaml = build_export(&from, ID, "Standard", None).unwrap();
    let shown = preview(&yaml, &computer(system())).unwrap();
    assert!(!shown.own_workflow && shown.workflow_not_taken.is_none());
    assert!(shown.keys.len() > 1, "{:?}", shown.keys);
}
