//! What a file would send only once the defaults change is asked for too,
//! and what was refused stays away then: everything the file names as the
//! profile's own stays with it whatever the defaults say later.

use super::asked_for::{in_every_list, plain};
use super::sequences::{does, EARLIER};
use super::stays_refused::{with_defaults, with_import};
use super::*;

const THEIRS: &str = "anthropic";

/// `yaml` with `held` as what it names as the profile's own.
fn naming(yaml: &str, held: Value) -> String {
    let mut file: Value = serde_saphyr::from_str(yaml).unwrap();
    file["profile"]["held_own"] = held;
    serde_saphyr::to_string(&file).unwrap()
}

/// Defaults that send nothing.
fn silent() -> AppSettings {
    with_defaults(fresh(), &|defaults| {
        defaults.post_process_mode = PostProcessMode::Never;
        defaults.word_list_llm_check = false;
    })
}

fn sends_to(provider: &str, model: Option<&String>) -> StepConsent {
    SendsTo {
        provider_id: provider.to_string(),
        model: model.cloned().unwrap_or_default(),
    }
}

/// The defaults post-process and check the names from now on.
fn sending(here: AppSettings, mode: PostProcessMode) -> AppSettings {
    with_defaults(here, &|defaults| {
        defaults.post_process_mode = mode;
        defaults.word_list_llm_check = true;
    })
}

#[test]
fn a_provider_of_its_own_is_asked_for_where_only_the_defaults_keep_it_silent() {
    use PostProcessMode::{Always, Never};
    let here = silent();
    let models = &here.default_values.as_ref().unwrap().post_process_models;
    let yaml = plain(Never, |values| {
        values["post_process_provider_id"] = THEIRS.into();
    });
    let asked = shown(&yaml, &here).needs_consent;
    assert_eq!(asked.steps, [sends_to(THEIRS, models.get(THEIRS))]);
    for (consent, allowed) in [(ImportConsent::default(), false), (asked, true)] {
        for mode in [Always, Never] {
            let (settings, id) = with_import(&yaml, &here, &consent);
            let to_theirs = |settings: &AppSettings| {
                let mut all = does(settings, &id).into_iter();
                all.any(|what| what.contains(&format!("sends {THEIRS}")))
            };
            assert!(!to_theirs(&settings));
            assert_eq!(to_theirs(&sending(settings, mode)), allowed, "{mode:?}");
        }
    }
}

#[test]
fn a_refused_model_is_not_used_when_the_defaults_come_to_its_provider() {
    let here = silent();
    let yaml = plain(PostProcessMode::Never, |values| {
        values["post_process_provider_id"] = THEIRS.into();
        values["post_process_models"][THEIRS] = "of-the-file".into();
    });
    let asked = shown(&yaml, &here).needs_consent;
    assert_eq!(
        asked.steps,
        [sends_to(THEIRS, Some(&"of-the-file".to_string()))]
    );
    for (consent, allowed) in [(ImportConsent::default(), false), (asked, true)] {
        let (settings, id) = with_import(&yaml, &here, &consent);
        let settings = with_defaults(settings, &|defaults| {
            defaults.post_process_mode = PostProcessMode::Always;
            defaults.post_process_provider_id = THEIRS.to_string();
        });
        let mut all = does(&settings, &id).into_iter();
        assert_eq!(all.any(|what| what.contains("of-the-file")), allowed);
    }
}

#[test]
fn a_provider_or_model_the_file_names_as_its_own_is_asked_for_though_it_is_the_one_here() {
    let here = silent();
    let models = &here.default_values.as_ref().unwrap().post_process_models;
    let ours = sends_to("openai", models.get("openai"));
    let yaml = plain(PostProcessMode::Never, |_| {});
    for (held, asks) in [
        (json!({}), false),
        (json!({ "values": ["selected_language"] }), false),
        (json!({ "values": ["post_process_provider_id"] }), true),
        (
            json!({ "entries": { "post_process_models": { "own": ["openai"] } } }),
            true,
        ),
        // One of a provider it doesn't use.
        (
            json!({ "entries": { "post_process_models": { "own": [THEIRS] } } }),
            false,
        ),
        // It never sends, whatever the defaults do.
        (
            json!({ "values": [
                "post_process_provider_id", "post_process_mode", "word_list_llm_check"
            ] }),
            false,
        ),
    ] {
        let yaml = naming(&yaml, held.clone());
        let asked = shown(&yaml, &here).needs_consent;
        let expected: &[StepConsent] = if asks {
            std::slice::from_ref(&ours)
        } else {
            &[]
        };
        assert_eq!(asked.steps, expected, "{held}");
        if !asks {
            continue;
        }
        // Refused, it goes wherever the defaults go.
        for (consent, allowed) in [(ImportConsent::default(), false), (asked, true)] {
            let (settings, id) = with_import(&yaml, &here, &consent);
            let settings = with_defaults(settings, &|defaults| {
                defaults.post_process_mode = PostProcessMode::Always;
                defaults.post_process_provider_id = THEIRS.to_string();
                let model = "another".to_string();
                defaults
                    .post_process_models
                    .insert("openai".to_string(), model);
            });
            let values = crate::profiles::values_of(&settings, &id).unwrap();
            let own_model = values.post_process_models.get("openai").map(String::as_str);
            let its_own =
                values.post_process_provider_id == "openai" || own_model != Some("another");
            assert_eq!(its_own, allowed, "{held}");
        }
    }
}

#[test]
fn a_model_that_cannot_be_shown_is_never_taken_for_later_either() {
    let here = silent();
    let yaml = plain(PostProcessMode::Never, |values| {
        values["post_process_models"]["openai"] = "good\u{202E}lave".into();
    });
    let preview = shown(&yaml, &here);
    assert_eq!(preview.needs_consent.steps, []);
    assert!(preview.hidden_steps > 0);
    let (settings, id) = with_import(&yaml, &here, &preview.needs_consent);
    let values = crate::profiles::values_of(&settings, &id).unwrap();
    let ours = crate::profiles::default_values(&here);
    assert_eq!(values.post_process_models, ours.post_process_models);
}

/// A shortcut the profile holds as its own goes on sending earlier
/// dictations when the defaults, which send theirs today, stop.
#[test]
fn earlier_dictations_of_a_shortcut_of_its_own_are_asked_for_though_the_defaults_send_theirs() {
    let here = with_defaults(sends_them(&|_| {}), &|_| {});
    let yaml = plain(PostProcessMode::WithInstructionKey, |values| {
        in_every_list(values, "send_context", true.into());
        let defaults = serde_json::to_value(crate::profiles::default_values(&here)).unwrap();
        for list in ["end_keys", "hold_keys", "instruction_keys"] {
            values[list] = defaults[list].clone();
        }
        for field in ["post_process_provider_id", "post_process_models"] {
            values[field] = defaults[field].clone();
        }
    });
    let ids = |list: &str| -> Vec<String> {
        let defaults = serde_json::to_value(crate::profiles::default_values(&here)).unwrap();
        let entries = defaults[list].as_array().unwrap().iter();
        entries
            .map(|e| e["id"].as_str().unwrap().to_string())
            .collect()
    };
    let held = json!({ "entries": {
        "end_keys": { "own": ids("end_keys") },
        "hold_keys": { "own": ids("hold_keys") },
        "instruction_keys": { "own": ids("instruction_keys") },
    } });
    assert_eq!(
        shown(&naming(&yaml, json!({})), &here).needs_consent.steps,
        []
    );
    let yaml = naming(&yaml, held);
    let asked = shown(&yaml, &here).needs_consent;
    assert_eq!(asked.steps, [EarlierDictations]);
    for (consent, allowed) in [(ImportConsent::default(), false), (asked, true)] {
        let (settings, id) = with_import(&yaml, &here, &consent);
        let settings = with_defaults(settings, &|defaults| {
            ends_of(defaults).for_each(|end| end.send_context = false);
        });
        let sent = does(&settings, &id).into_iter();
        assert_eq!(
            sent.filter(|what| what.starts_with(EARLIER)).count() > 0,
            allowed
        );
    }
}
