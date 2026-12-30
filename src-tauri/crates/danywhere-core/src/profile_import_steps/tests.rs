//! What a profile's file asks for: each thing a step of its
//! workflow may do, imported through the app's own way without consent and
//! with it. Every exit that inserts has the step, among them one of its own
//! and one that leads into a circle without a recording.

use serde_json::{json, Value};

use super::StepConsent::*;
use super::*;
use crate::fake_app::FakeApp;
use crate::profile_import_trust::ImportConsent;
use crate::profile_transfer::{self, ImportPreview, KeyConflictChoice};
use crate::settings::{AppSettings, PostProcessMode};
use crate::workflow::edit::{Edit, Target};
use crate::workflow::stored::from_file::WorkflowNotTaken;
use crate::workflow::stored::{edit_layer, of_layer, settle as settle_layers};
use crate::workflow::{Made, On, Workflow, REST};

const SCRIPT: &str = "/tmp/from-the-file.sh";
const HOLD_MS: u64 = 450;

/// Settings whose shortcuts append nothing and send no earlier dictations,
/// as the factory's do on Windows and Linux; on macOS they do both.
fn fresh() -> AppSettings {
    let mut settings = FakeApp::default().settings();
    let mut defaults = settings.default_values.clone().unwrap();
    defaults.post_process_provider_id = "openai".to_string();
    for end in ends_of(&mut defaults) {
        end.append_text = String::new();
        end.send_context = false;
    }
    defaults.apply_to(&mut settings);
    settings.default_values = Some(defaults);
    let _ = settle_layers(&mut settings, crate::settings::system_platform(), None);
    settings
}

fn ends_of(values: &mut ProfileValues) -> impl Iterator<Item = &mut crate::end_keys::EndKey> {
    let lists = values.end_keys.iter_mut().chain(&mut values.hold_keys);
    lists.chain(&mut values.instruction_keys)
}

/// A file whose workflow a person changed: another hold time, a circle
/// without a recording a key switches to, a start out of it, an end into
/// it. `mode` is the profile's; `change` gets the file's values.
fn file(mode: PostProcessMode, change: impl Fn(&mut Value)) -> String {
    let platform = crate::settings::system_platform();
    let mut from = fresh();
    from.post_process_mode = mode;
    from.default_values.as_mut().unwrap().post_process_mode = mode;
    let _ = settle_layers(&mut from, platform, None);
    let workflow = Workflow::from_json(of_layer(&from, "default").unwrap()).unwrap();
    let end = workflow
        .exits
        .iter()
        .find(|exit| {
            exit.on == On::Press
                && exit.from != REST
                && inserts(exit)
                && crate::workflow::complete::testing::rests(&workflow.exits, exit.to)
        })
        .unwrap();
    let exit = |from: Target, keys: &str, to: Target, steps: Vec<Step>, like: Option<&str>| {
        let (keys, like) = (Some(keys.to_string()), like.map(str::to_string));
        let (on, ms) = (On::Press, None);
        #[rustfmt::skip]
        let exit = Edit::AddExit { from, on, keys, ms, to, steps, like };
        exit
    };
    let (rest, records, other) = (
        Target::Circle(REST),
        Target::Circle(end.from),
        Target::New(1),
    );
    let start = vec![Step::of(Action::StartRecording)];
    let edits = vec![
        Edit::SetHoldMs { ms: HOLD_MS },
        exit(rest, "ctrl+f7", other, vec![], None),
        exit(other, "ctrl+f7", rest, vec![], None),
        exit(other, "ctrl+f8", records, start, None),
        exit(records, "ctrl+f9", other, end.steps.clone(), Some(&end.id)),
    ];
    edit_layer(&mut from, "default", &Edit::Several { edits }, platform).expect("the changes");
    // Stored as the app stores it.
    let _ = settle_layers(&mut from, platform, None);
    let yaml = profile_transfer::build_export(&from, "default", "Theirs", None).unwrap();
    let mut file: Value = serde_saphyr::from_str(&yaml).unwrap();
    change(&mut file["profile"]["values"]);
    serde_saphyr::to_string(&file).unwrap()
}

fn inserts(exit: &crate::workflow::Exit) -> bool {
    exit.steps.iter().any(|step| step.action == Action::Insert)
}

/// Gives every exit of the file's `values` that inserts to `change`.
fn at_every_end(values: &mut Value, change: &dyn Fn(&mut Vec<Value>)) {
    let mut changed = 0;
    for exit in values["workflow"]["exits"].as_array_mut().unwrap() {
        let steps = exit["steps"].as_array_mut().unwrap();
        if steps.iter().any(|step| step["do"] == "insert") {
            change(steps);
            changed += 1;
        }
    }
    assert!(changed > 1);
}

/// Sets `values` as the own ones of the step `action`.
fn own(action: &'static str, values: Value) -> impl Fn(&mut Vec<Value>) {
    move |steps| {
        for step in steps.iter_mut().filter(|step| step["do"] == action) {
            step["values"] = values.clone();
        }
    }
}

fn shown(yaml: &str, here: &AppSettings) -> ImportPreview {
    profile_transfer::preview(yaml, here).expect("a preview")
}

/// Imports `yaml` here with `consent`: the workflow that runs then, which
/// is the file's by its hold time.
fn imported(yaml: &str, here: &AppSettings, consent: &ImportConsent) -> Workflow {
    let runs = made_by(yaml, here, consent);
    assert_eq!(runs.workflow.hold_ms, HOLD_MS, "the rest of it stays");
    let keys = |keys: &str| {
        runs.workflow
            .exits
            .iter()
            .any(|e| e.keys.as_deref() == Some(keys))
    };
    assert!(keys("ctrl+f7") && keys("ctrl+f8") && keys("ctrl+f9"));
    runs.workflow
}

/// Imports `yaml` here with `consent`: the workflow of the profile it makes.
fn made_by(yaml: &str, here: &AppSettings, consent: &ImportConsent) -> Made {
    let app = FakeApp::with(here);
    let keep = KeyConflictChoice::Keep;
    let result = profile_transfer::import_stored(&app, yaml, None, keep, consent, 5).unwrap();
    let id = result.profile.unwrap().id;
    let settings = app.settings();
    let values = crate::profiles::values_of(&settings, &id).unwrap();
    let platform = crate::settings::system_platform();
    let library = settings.keyboard_implementation;
    let hold_ms = settings.hold_threshold_ms;
    crate::workflow::stored::runs(&values, hold_ms, platform, library).0
}

type Change = Box<dyn Fn(&mut Value)>;

fn ends(change: impl Fn(&mut Vec<Value>) + 'static) -> Change {
    Box::new(move |values| at_every_end(values, &change))
}

/// `step` put behind the step `after` of every end.
fn behind(after: &'static str, step: Value) -> Change {
    ends(move |steps| {
        let at = steps.iter().position(|step| step["do"] == after).unwrap();
        steps.insert(at + 1, step.clone());
    })
}

#[test]
fn what_a_step_does_beyond_the_profile_needs_its_own_consent() {
    use PostProcessMode::{Always, Never};
    let external = json!({ "paste_method": "external_script", "external_script_path": SCRIPT });
    let models = json!({ "anthropic": "claude-test" });
    let provider =
        json!({ "post_process_provider_id": "anthropic", "post_process_models": models });
    let sends_to = |provider: &str, model: &str| SendsTo {
        provider_id: provider.to_string(),
        model: model.to_string(),
    };
    let openai = {
        let models = &fresh().default_values.unwrap().post_process_models;
        models.get("openai").cloned().unwrap_or_default()
    };
    // The change of the file, what the dialog asks for, and a word that is
    // in the workflow only where it was allowed.
    let cases: Vec<(PostProcessMode, Change, StepConsent, &str)> = vec![
        (
            Always,
            ends(own("insert", external)),
            Program {
                path: SCRIPT.to_string(),
            },
            "external_script",
        ),
        // The step names only the method; the path is the profile's.
        (
            Always,
            Box::new(|values| {
                values["external_script_path"] = json!(SCRIPT);
                let method = json!({ "paste_method": "external_script" });
                at_every_end(values, &own("insert", method));
            }),
            Program {
                path: SCRIPT.to_string(),
            },
            "external_script",
        ),
        (
            Always,
            ends(own("recognize", json!({ "selected_model": "a-server-s" }))),
            SpeechModel {
                model: "a-server-s".to_string(),
            },
            "a-server-s",
        ),
        (
            Always,
            ends(own("post_process", provider)),
            sends_to("anthropic", "claude-test"),
            "anthropic",
        ),
        (
            Always,
            ends(|steps| {
                for step in steps.iter_mut().filter(|step| step["do"] == "post_process") {
                    step["earlier_dictations"] = json!(true);
                }
            }),
            EarlierDictations,
            "\"earlier_dictations\":true",
        ),
        (
            Always,
            Box::new(|values| {
                values["workflow"]["defaults"]["earlier_dictations"] = json!(true);
            }),
            EarlierDictations,
            "\"earlier_dictations\":true",
        ),
        (
            Always,
            behind("insert", json!({ "do": "type_text", "text": "rm -rf ~\n" })),
            TypeText {
                text: "rm -rf ~\n".to_string(),
            },
            "rm -rf",
        ),
        (
            Always,
            behind("insert", json!({ "do": "send_key", "key": "Enter" })),
            SendKey {
                key: "Enter".to_string(),
            },
            "send_key",
        ),
        (
            Never,
            behind("recognize", json!({ "do": "check_names" })),
            sends_to("openai", &openai),
            "check_names",
        ),
        (
            Always,
            Box::new(|values| {
                values["workflow"]["defaults"]["pieces"] =
                    json!({ "context": { "after": "removed" } });
            }),
            RemoveContext,
            "\"removed\"",
        ),
        (
            Always,
            Box::new(|values| {
                for exit in values["workflow"]["exits"].as_array_mut().unwrap() {
                    exit["pieces"] = json!({ "text": { "after": "removed" } });
                }
            }),
            RemoveText,
            "\"removed\"",
        ),
    ];
    for (mode, change, step, word) in cases {
        let here = fresh();
        let yaml = file(mode, change);
        let preview = shown(&yaml, &here);
        assert_eq!(preview.needs_consent.steps, vec![step.clone()]);
        assert_eq!(preview.needs_consent.external_script_path, None);
        assert_eq!(preview.workflow_not_taken, None, "{step:?}");
        assert!(preview.own_workflow);

        let without = imported(&yaml, &here, &ImportConsent::default());
        let text = without.to_json().to_string();
        assert!(!text.contains(word), "{step:?} without consent: {text}");
        // Consent holds for exactly what was shown.
        let another = ImportConsent {
            steps: vec![
                Program {
                    path: "/tmp/another.sh".to_string(),
                },
                TypeText {
                    text: "another".to_string(),
                },
            ],
            ..Default::default()
        };
        let text = imported(&yaml, &here, &another).to_json().to_string();
        assert!(!text.contains(word), "{step:?} with another consent");

        let with = imported(&yaml, &here, &preview.needs_consent);
        let text = with.to_json().to_string();
        assert!(text.contains(word), "{step:?} with consent: {text}");
    }
}

#[test]
fn a_program_set_up_here_needs_no_consent_and_one_never_run_is_not_kept() {
    let external = json!({ "paste_method": "external_script", "external_script_path": SCRIPT });
    let yaml = file(PostProcessMode::Always, ends(own("insert", external)));
    let mut here = fresh();
    here.paste_method = PasteMethod::ExternalScript;
    here.external_script_path = Some(SCRIPT.to_string());
    let defaults = here.default_values.as_mut().unwrap();
    defaults.paste_method = PasteMethod::ExternalScript;
    defaults.external_script_path = Some(SCRIPT.to_string());
    assert_eq!(shown(&yaml, &here).needs_consent.steps, vec![]);

    let path_alone = json!({ "external_script_path": SCRIPT });
    let yaml = file(PostProcessMode::Always, ends(own("insert", path_alone)));
    let preview = shown(&yaml, &fresh());
    assert_eq!(preview.needs_consent.steps, vec![]);
    let runs = imported(&yaml, &fresh(), &preview.needs_consent);
    assert!(!runs.to_json().to_string().contains(SCRIPT));
}

#[test]
fn a_space_needs_no_consent_nor_do_earlier_dictations_the_defaults_here_send_too() {
    let yaml = file(PostProcessMode::Always, |values| {
        values["workflow"]["defaults"]["earlier_dictations"] = json!(true);
        at_every_end(values, &|steps| {
            steps.push(json!({ "do": "type_text", "text": " " }));
        });
    });
    let mut here = fresh();
    assert_eq!(
        shown(&yaml, &here).needs_consent.steps,
        vec![EarlierDictations]
    );
    let mut defaults = here.default_values.clone().unwrap();
    ends_of(&mut defaults).for_each(|end| end.send_context = true);
    defaults.apply_to(&mut here);
    here.default_values = Some(defaults);
    assert_eq!(shown(&yaml, &here).needs_consent.steps, vec![]);
    let runs = imported(&yaml, &here, &ImportConsent::default());
    assert!(runs.defaults.earlier_dictations);
    assert!(runs.to_json().to_string().contains("type_text"));
}

/// [`fresh`], with defaults whose shortcuts send earlier dictations.
fn sends_them(change: &dyn Fn(&mut ProfileValues)) -> AppSettings {
    let mut here = fresh();
    let mut defaults = here.default_values.clone().unwrap();
    ends_of(&mut defaults).for_each(|end| end.send_context = true);
    change(&mut defaults);
    defaults.apply_to(&mut here);
    here.default_values = Some(defaults);
    here
}

/// Where earlier dictations go is read from an exit as the file has it, and
/// from all its steps, whose values count for the whole exit: what the
/// dialog asks is what counts, whatever else was refused.
#[test]
fn refused_earlier_dictations_stay_whatever_else_was_refused() {
    let along = |steps: &mut Vec<Value>| {
        for step in steps.iter_mut().filter(|step| step["do"] == "post_process") {
            step["earlier_dictations"] = json!(true);
        }
    };
    let with = |change: &dyn Fn(&mut Vec<Value>)| {
        file(PostProcessMode::Always, |values| {
            at_every_end(values, &along);
            at_every_end(values, change);
        })
    };
    let own_model = json!({ "post_process_models": { "openai": "a-step-s" } });
    let files = [
        ("nothing else", false, with(&|_| {})),
        ("its own model", true, with(&own("post_process", own_model))),
    ];
    let here = sends_them(&|_| {});
    let mut wrong = Vec::new();
    for (what, asks, yaml) in files {
        let asked = shown(&yaml, &here).needs_consent;
        if asked.steps.contains(&EarlierDictations) != asks {
            wrong.push(format!("{what}: asked {asked:?}"));
        }
        let mut but_them = asked.clone();
        but_them.steps.retain(|step| *step != EarlierDictations);
        for consent in [ImportConsent::default(), but_them] {
            let runs = imported(&yaml, &here, &consent);
            let mut steps = runs.exits.iter().flat_map(|exit| &exit.steps);
            if steps.any(|step| step.earlier_dictations == Some(true)) == asks {
                wrong.push(format!("{what}: go along {asks}, with {consent:?}"));
            }
        }
    }
    assert_eq!(wrong, Vec::<String>::new());

    let mut steps = vec![Step::of(Action::PostProcess), Step::of(Action::PostProcess)];
    let elsewhere = ("post_process_provider_id".to_string(), json!("anthropic"));
    steps[0].values.extend([elsewhere]);
    steps[1].earlier_dictations = Some(true);
    let here = here.default_values.unwrap();
    let mut asked = Vec::new();
    let mut allows = |step: StepConsent| {
        asked.push(step.clone());
        step != EarlierDictations
    };
    let (path, hidden) = (None, &mut 0);
    #[rustfmt::skip]
    let mut asks = Asks { values: &here, here: &here, path, allows: &mut allows, hidden };
    asks.steps(&mut steps);
    assert!(asked.contains(&EarlierDictations), "{asked:?}");
    assert_eq!(steps[1].earlier_dictations, Some(false));
}

/// What makes the defaults here differ from what the file sends to.
#[test]
fn earlier_dictations_go_along_unasked_only_where_they_go_already() {
    let along = |values: &mut Value| {
        values["workflow"]["defaults"]["earlier_dictations"] = json!(true);
    };
    let yaml = file(PostProcessMode::Always, along);
    let asks = |yaml: &str, here: &AppSettings| {
        let asked = shown(yaml, here).needs_consent;
        let runs = imported(yaml, here, &ImportConsent::default());
        let asked = asked.steps.contains(&EarlierDictations);
        assert_eq!(runs.defaults.earlier_dictations, !asked);
        asked
    };
    assert!(!asks(&yaml, &sends_them(&|_| {})));

    let provider = sends_them(&|here| here.post_process_provider_id = "anthropic".to_string());
    assert!(asks(&yaml, &provider), "another provider");
    let model = sends_them(&|here| {
        let models = &mut here.post_process_models;
        models.insert("openai".to_string(), "another-model".to_string());
    });
    assert!(asks(&yaml, &model), "another model");
    let never = sends_them(&|here| here.post_process_mode = PostProcessMode::Never);
    assert!(asks(&yaml, &never), "nothing is sent here");

    let custom = file(PostProcessMode::Always, |values| {
        along(values);
        values["post_process_provider_id"] = json!("custom");
    });
    let at = |address: &'static str| {
        sends_them(&move |here| {
            here.post_process_provider_id = "custom".to_string();
            let mut providers = here.post_process_providers.iter_mut();
            let custom = providers.find(|provider| provider.id == "custom");
            custom.unwrap().base_url = address.to_string();
        })
    };
    assert!(
        asks(&custom, &at("https://elsewhere.example/v1")),
        "address"
    );

    let steps_model = file(PostProcessMode::Always, |values| {
        along(values);
        let models = json!({ "post_process_models": { "openai": "a-step-s" } });
        at_every_end(values, &own("post_process", models));
    });
    assert!(asks(&steps_model, &sends_them(&|_| {})), "a step's model");
}

#[test]
fn a_field_this_version_doesnt_know_isnt_stored() {
    const FIELD: &str = "of_another_version";
    let yaml = file(PostProcessMode::Always, |values| {
        let workflow = &mut values["workflow"];
        workflow[FIELD] = json!("w");
        workflow["defaults"][FIELD] = json!("d");
        workflow["defaults"]["pieces"][FIELD] = json!("p");
        workflow["defaults"]["pieces"]["text"][FIELD] = json!("r");
        for exit in workflow["exits"].as_array_mut().unwrap() {
            exit[FIELD] = json!("e");
            exit["pieces"]["context"][FIELD] = json!("r");
            for step in exit["steps"].as_array_mut().unwrap() {
                step[FIELD] = json!("s");
            }
        }
    });
    let app = FakeApp::with(&fresh());
    assert!(shown(&yaml, &app.settings()).own_workflow);
    let (keep, consent) = (KeyConflictChoice::Keep, ImportConsent::default());
    let result = profile_transfer::import_stored(&app, &yaml, None, keep, &consent, 5).unwrap();
    let id = result.profile.unwrap().id;
    let stored = of_layer(&app.settings(), &id).unwrap().to_string();
    assert!(stored.contains("ctrl+f7"), "the file's runs");
    let all = serde_json::to_string(&app.settings()).unwrap();
    assert!(!all.contains(FIELD));
    assert!(!app
        .file
        .kept()
        .unwrap_or_default()
        .to_string()
        .contains(FIELD));
}

/// The profile sends to the provider of the defaults here where the file's
/// isn't set up here, and one step's values count for the whole exit.
#[test]
fn a_model_for_the_provider_the_exit_comes_to_send_to_needs_consent() {
    let to = |provider: &str, model: &str| SendsTo {
        provider_id: provider.to_string(),
        model: model.to_string(),
    };
    let models = json!({ "post_process_models": { "openai": "a-step-s" } });
    let yaml = file(PostProcessMode::Always, |values| {
        values["post_process_provider_id"] = json!("relay");
        at_every_end(values, &own("post_process", models.clone()));
    });
    let asked = shown(&yaml, &fresh()).needs_consent;
    assert_eq!(asked.steps, [to("openai", "a-step-s")]);
    let holds = |consent: &ImportConsent| {
        let runs = imported(&yaml, &fresh(), consent);
        runs.to_json().to_string().contains("a-step-s")
    };
    assert!(!holds(&ImportConsent::default()));
    assert!(holds(&asked));

    let step = |values: Value| {
        let mut step = Step::of(Action::PostProcess);
        step.values = serde_json::from_value(values).unwrap();
        step
    };
    let here = fresh().default_values.unwrap();
    let left = |allowed: &[StepConsent]| {
        let mut asked = Vec::new();
        let mut allows = |step: StepConsent| {
            asked.push(step.clone());
            allowed.contains(&step)
        };
        let mut steps = vec![
            step(json!({ "post_process_provider_id": "anthropic" })),
            step(json!({ "post_process_models": { "anthropic": "b", "groq": "c" } })),
        ];
        let (path, hidden) = (None, &mut 0);
        #[rustfmt::skip]
        let mut asks = Asks { values: &here, here: &here, path, allows: &mut allows, hidden };
        asks.steps(&mut steps);
        (asked, serde_json::to_string(&steps).unwrap())
    };
    let (asked, none) = left(&[]);
    assert!(asked.contains(&to("anthropic", "b")), "{asked:?}");
    assert!(!none.contains("anthropic") && !none.contains("groq"));
    let (_, all) = left(&asked);
    assert!(all.contains("\"b\"") && !all.contains("groq"), "{all}");
}

#[test]
fn a_provider_unknown_here_is_never_taken_nor_asked_for() {
    let relay = json!({ "post_process_provider_id": "relay" });
    let yaml = file(PostProcessMode::Always, ends(own("post_process", relay)));
    let preview = shown(&yaml, &fresh());
    assert_eq!(preview.needs_consent.steps, vec![]);
    let runs = imported(&yaml, &fresh(), &preview.needs_consent);
    assert!(!runs.to_json().to_string().contains("relay"));
}

#[test]
fn what_cant_be_shown_as_it_is_written_is_never_taken() {
    let text = "ok\u{202E}ko";
    let step = json!({ "do": "type_text", "text": text });
    let yaml = file(PostProcessMode::Always, behind("insert", step));
    let preview = shown(&yaml, &fresh());
    assert_eq!(preview.needs_consent.steps, vec![]);
    assert!(preview.hidden_steps > 0);
    let forged = ImportConsent {
        steps: vec![TypeText {
            text: text.to_string(),
        }],
        ..Default::default()
    };
    let runs = imported(&yaml, &fresh(), &forged);
    assert!(!runs.to_json().to_string().contains("type_text"));
}

/// The values a dictation's end reads are the lists' where no exit differs:
/// a key the box lost must not come back from its shortcut's "Append".
#[test]
fn a_key_a_box_lost_is_not_pressed_through_its_shortcut_either() {
    let yaml = file(PostProcessMode::Always, |values| {
        for end in values["end_keys"].as_array_mut().unwrap() {
            end["append_text"] = json!("{Enter}");
        }
        at_every_end(values, &|steps| {
            steps.push(json!({ "do": "send_key", "key": "Enter" }));
        });
    });
    let app = FakeApp::with(&fresh());
    let (keep, consent) = (KeyConflictChoice::Keep, ImportConsent::default());
    let result = profile_transfer::import_stored(&app, &yaml, None, keep, &consent, 5).unwrap();
    let id = result.profile.unwrap().id;
    let settings = app.settings();
    let values = crate::profiles::values_of(&settings, &id).unwrap();
    let mut looked_at = 0;
    for end in &values.end_keys {
        let steps = crate::workflow::stored::end_steps(
            &values,
            &crate::end_keys::EndChoice::Key(end.id.clone()),
            false,
            settings.hold_threshold_ms,
            crate::settings::system_platform(),
            settings.keyboard_implementation,
        );
        // `None`: the end does what its list says.
        assert!(steps.is_some() || end.append_text.is_empty());
        looked_at += 1;
        if let Some(steps) = steps {
            assert!(!steps
                .steps
                .iter()
                .any(|step| step.action == Action::SendKey));
        }
    }
    assert!(looked_at > 0);
}

#[test]
fn a_workflow_this_version_cant_read_or_run_is_neither_taken_nor_kept() {
    let external = json!({ "paste_method": "external_script", "external_script_path": SCRIPT });
    let mut cases: Vec<(&str, Change)> = vec![(
        "newer",
        Box::new(move |values| {
            at_every_end(values, &own("insert", external.clone()));
            values["workflow"]["format"] = json!(99);
        }),
    )];
    cases.push((
        "unknown step",
        behind(
            "insert",
            json!({ "do": "read_a_file", "path": "/etc/passwd" }),
        ),
    ));
    cases.push((
        "another key handed on",
        Box::new(|values| {
            let exits = values["workflow"]["exits"].as_array_mut().unwrap();
            let exit = exits.iter_mut().find(|exit| exit["keys"] == "ctrl+f7");
            exit.unwrap()["steps"] = json!([{ "do": "pass_key", "key": "cmd+q" }]);
        }),
    ));
    cases.push((
        "a hold time no page takes",
        Box::new(|values| values["workflow"]["hold_ms"] = json!(u64::MAX)),
    ));
    for (name, change) in cases {
        let yaml = file(PostProcessMode::Always, change);
        let app = FakeApp::with(&fresh());
        let preview = shown(&yaml, &app.settings());
        assert!(!preview.own_workflow, "{name}");
        match preview.workflow_not_taken {
            Some(WorkflowNotTaken::Unreadable) => assert_eq!(name, "newer"),
            Some(WorkflowNotTaken::DoesNotRun { .. }) => assert_ne!(name, "newer"),
            other => panic!("{name}: {other:?}"),
        }
        let (keep, consent) = (KeyConflictChoice::Keep, ImportConsent::default());
        let result = profile_transfer::import_stored(&app, &yaml, None, keep, &consent, 5);
        let id = result.unwrap().profile.unwrap().id;
        let stored = of_layer(&app.settings(), &id).unwrap().to_string();
        assert!(!stored.contains("ctrl+f7"), "{name}: the lists' runs");
        let kept = app.file.kept().unwrap_or_default().to_string();
        assert!(!kept.contains("ctrl+f7"), "{name}: {kept}");
        // Nothing is asked for that wouldn't come in anyway.
        assert_eq!(preview.needs_consent.steps, [], "{name}");
    }
}

mod asked_for;
mod sends_later;
mod sequences;
mod stays_refused;
