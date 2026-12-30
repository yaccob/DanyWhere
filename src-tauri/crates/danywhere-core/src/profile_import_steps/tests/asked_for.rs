//! What a file from anybody may do beside the steps of a changed workflow:
//! through its shortcuts' lists, a switch, another model of the same
//! provider and texts that don't show what they are.

use super::*;

/// A file whose workflow is the lists' own, with `change` made to its
/// values.
pub(super) fn plain(mode: PostProcessMode, change: impl Fn(&mut Value)) -> String {
    let mut from = fresh();
    from.post_process_mode = mode;
    from.default_values.as_mut().unwrap().post_process_mode = mode;
    let _ = settle_layers(&mut from, crate::settings::system_platform(), None);
    let yaml = profile_transfer::build_export(&from, "default", "Theirs", None).unwrap();
    let mut file: Value = serde_saphyr::from_str(&yaml).unwrap();
    let values = &mut file["profile"]["values"];
    values.as_object_mut().unwrap().remove("workflow");
    change(values);
    serde_saphyr::to_string(&file).unwrap()
}

/// The values of the profile `yaml` makes here with `consent`.
fn values_with(yaml: &str, here: &AppSettings, consent: &ImportConsent) -> ProfileValues {
    let app = FakeApp::with(here);
    let keep = KeyConflictChoice::Keep;
    let result = profile_transfer::import_stored(&app, yaml, None, keep, consent, 5).unwrap();
    crate::profiles::values_of(&app.settings(), &result.profile.unwrap().id).unwrap()
}

const LISTS: [&str; 3] = ["end_keys", "hold_keys", "instruction_keys"];

pub(super) fn in_every_list(values: &mut Value, field: &str, value: Value) {
    let mut set = 0;
    for list in LISTS {
        for end in values[list].as_array_mut().unwrap() {
            end[field] = value.clone();
            set += 1;
        }
    }
    assert!(set > 0);
}

#[test]
fn what_a_shortcut_appends_needs_consent_without_a_changed_workflow_too() {
    let here = fresh();
    let yaml = plain(PostProcessMode::WithInstructionKey, |values| {
        in_every_list(values, "append_text", "rm -rf ~{enter}".into());
    });
    let asked = shown(&yaml, &here).needs_consent;
    let text = StepConsent::TypeText {
        text: "rm -rf ~".to_string(),
    };
    assert!(asked.steps.contains(&text), "{:?}", asked.steps);
    let key = |step: &StepConsent| matches!(step, StepConsent::SendKey { .. });
    assert_eq!(asked.steps.iter().filter(|s| key(s)).count(), 1);

    let without = values_with(&yaml, &here, &ImportConsent::default());
    let half = ImportConsent {
        steps: vec![text],
        ..Default::default()
    };
    let half = values_with(&yaml, &here, &half);
    for mut values in [without, half] {
        assert!(ends_of(&mut values).all(|end| end.append_text.is_empty()));
    }
    let mut all = values_with(&yaml, &here, &asked);
    assert!(ends_of(&mut all).all(|end| end.append_text == "rm -rf ~{enter}"));
}

#[test]
fn a_shortcut_sends_earlier_dictations_only_with_consent() {
    let here = fresh();
    let yaml = plain(PostProcessMode::WithInstructionKey, |values| {
        in_every_list(values, "send_context", true.into());
    });
    let asked = shown(&yaml, &here).needs_consent;
    assert_eq!(asked.steps, [StepConsent::EarlierDictations]);
    let mut without = values_with(&yaml, &here, &ImportConsent::default());
    assert!(ends_of(&mut without).all(|end| !end.send_context));
    let mut with = values_with(&yaml, &here, &asked);
    assert!(ends_of(&mut with).all(|end| end.send_context));
}

#[test]
fn the_names_check_of_a_profile_that_never_post_processes_needs_consent() {
    let here = fresh();
    let yaml = plain(PostProcessMode::Never, |values| {
        values["word_list_llm_check"] = true.into();
        values["profile_words"] = serde_json::json!(["Sharplight"]);
    });
    let preview = shown(&yaml, &here);
    assert_eq!(preview.post_process, None);
    let sends = |step: &StepConsent| matches!(step, StepConsent::SendsTo { .. });
    assert!(preview.needs_consent.steps.iter().any(sends));
    assert!(!values_with(&yaml, &here, &ImportConsent::default()).word_list_llm_check);
    assert!(values_with(&yaml, &here, &preview.needs_consent).word_list_llm_check);
}

#[test]
fn another_model_of_the_profiles_provider_needs_consent() {
    let here = fresh();
    let models = serde_json::json!({ "post_process_models": { "openai": "elsewhere/model" } });
    for action in ["post_process", "post_process_with_instruction"] {
        let yaml = file(PostProcessMode::Always, |values| {
            for exit in values["workflow"]["exits"].as_array_mut().unwrap() {
                own(action, models.clone())(exit["steps"].as_array_mut().unwrap());
            }
        });
        if !yaml.contains("elsewhere/model") {
            continue;
        }
        let asked = shown(&yaml, &here).needs_consent;
        let sends = StepConsent::SendsTo {
            provider_id: "openai".to_string(),
            model: "elsewhere/model".to_string(),
        };
        assert_eq!(asked.steps, [sends], "{action}");
        let holds = |workflow: Workflow| workflow.to_json().to_string().contains("elsewhere");
        assert!(!holds(imported(&yaml, &here, &ImportConsent::default())));
        assert!(holds(imported(&yaml, &here, &asked)));
    }
}

/// Right behind the recognition a box could send the text, so a workflow with
/// such a box isn't taken; behind History no dictation ends by it, so it is
/// taken and that box doesn't run.
#[test]
fn a_profile_that_never_post_processes_gets_no_step_that_does_unasked() {
    use PostProcessMode::{Never, WithInstructionKey};
    let here = fresh();
    let with_step_before = |mode: PostProcessMode, before: &'static str| {
        let yaml = file(mode, |values| {
            at_every_end(values, &|steps| {
                let at = steps.iter().position(|step| step["do"] == before);
                steps.insert(at.unwrap(), json!({ "do": "post_process" }));
            });
        });
        let made = made_by(&yaml, &here, &ImportConsent::default());
        let (running, _) = crate::workflow::stored::what_runs(made);
        let mut steps = running.workflow.exits.iter().flat_map(|exit| &exit.steps);
        let sends = steps.any(|step| step.action == Action::PostProcess);
        (shown(&yaml, &here).own_workflow, sends)
    };
    let taken_and_sends = [
        with_step_before(WithInstructionKey, "history"),
        with_step_before(Never, "history"),
        with_step_before(Never, "insert"),
    ];
    assert_eq!(
        taken_and_sends,
        [(true, true), (false, false), (true, false)]
    );
}

#[test]
fn a_text_that_shows_nothing_of_itself_is_never_taken() {
    let here = fresh();
    for unseen in [
        "\u{E0041}\u{E0042}",
        "\u{3164}",
        "\u{2800}",
        "\u{2028}",
        "\u{E0101}",
    ] {
        let text = format!("ok{unseen}");
        let yaml = file(PostProcessMode::WithInstructionKey, |values| {
            behind(
                "insert",
                serde_json::json!({ "do": "type_text", "text": text }),
            )(values)
        });
        let preview = shown(&yaml, &here);
        assert_eq!(preview.needs_consent.steps, [], "{unseen:?}");
        assert!(preview.hidden_steps > 0, "{unseen:?}");
    }
}

#[test]
fn what_the_dialog_shows_of_a_file_is_short_and_shows_what_it_is() {
    let here = fresh();
    let yaml = plain(PostProcessMode::WithInstructionKey, |values| {
        values["post_process_models"]["openai"] = "\u{202E}x".repeat(5000).into();
    });
    let yaml = yaml.replace("Theirs", &"\u{202E}T".repeat(5000));
    let preview = shown(&yaml, &here);
    let model = preview.post_process.unwrap().model;
    for text in [preview.name, model] {
        assert!(text.chars().count() <= 201, "{}", text.chars().count());
        assert!(!text.contains('\u{202E}'));
    }
}

#[test]
fn the_preview_names_the_files_prompts_and_its_speech_model() {
    let here = fresh();
    let yaml = plain(PostProcessMode::Always, |values| {
        values["selected_model"] = "server:elsewhere".into();
    });
    let preview = shown(&yaml, &here);
    assert_eq!(preview.speech_model.as_deref(), Some("server:elsewhere"));
    let mut file: Value = serde_saphyr::from_str(&yaml).unwrap();
    file["profile"]["prompts"] = json!([{ "id": "p", "name": "Theirs", "prompt": "Shorten." }]);
    let preview = shown(&serde_saphyr::to_string(&file).unwrap(), &here);
    assert_eq!(preview.prompts, ["Theirs"]);
}

#[test]
fn the_preview_names_whose_shortcuts_its_keys_are_already() {
    let mut here = fresh();
    let mut mail = crate::profiles::profile_for_test(&here, "mail", "Mail", |_| {});
    let start = crate::profiles::default_values(&here).start_keys[0].clone();
    mail.values.start_keys[0].shortcut = "ctrl+alt+f6".to_string();
    here.profiles.push(mail);
    let yaml = plain(PostProcessMode::WithInstructionKey, |values| {
        let mut second = values["start_keys"][0].clone();
        second["id"] = "second".into();
        second["shortcut"] = "ctrl+alt+f6".into();
        values["start_keys"].as_array_mut().unwrap().push(second);
    });
    let preview = shown(&yaml, &here);
    let used = |keys: &str| {
        let key = preview.keys.iter().find(|key| key.keys == keys);
        key.map(|key| key.used_by.clone()).unwrap_or_default()
    };
    let defaults = crate::profiles::default_profile_name(&here);
    assert_eq!(used("ctrl+alt+f6"), ["Mail"]);
    // Mail ends with it, as the defaults do.
    assert_eq!(used(&start.shortcut), [defaults.as_str(), "Mail"]);
}
