//! The factory settings the window gets (`factory_for_window`), against
//! what a first start stores on each system. The page "Workflow" shows which
//! of the workflow's defaults differ from the factory's and writes the
//! factory's value back ("From the Factory"), so each of the 43 values of a
//! layer has to be there, be the one a new installation starts with, and
//! come back as it was in the defaults and in a profile.
//!
//! `factory_values_cases.json` holds, per system, what of the answer that
//! page reads, and for each value another one (`other`); the page's tests
//! answer the command with it
//! (`src/components/settings/workflow/WorkflowDefaultsFactory.test.tsx`).

use serde_json::{json, Value};

use super::super::*;
use crate::profile_layers::{set_value, Scope};
use crate::profiles::profile_for_test;
use crate::workflow::step_values::PARAMETERS;

const PROFILE: &str = "profile_1795300000001";

/// The systems a first start may run on, each with what of it the
/// factory's values depend on.
fn systems() -> Vec<(&'static str, SystemFacts)> {
    let on = |platform| SystemFacts {
        platform: Some(platform),
        ..SystemFacts::default()
    };
    vec![
        ("macos", on(KeyPlatform::Macos)),
        ("windows", on(KeyPlatform::Windows)),
        ("linux", on(KeyPlatform::Linux)),
        (
            "linux with the layer shell",
            SystemFacts {
                overlay_layer_shell: true,
                ..on(KeyPlatform::Linux)
            },
        ),
        (
            "macos in Taiwan, with models of its own",
            SystemFacts {
                locale: Some("zh-TW".to_string()),
                languages: vec!["zh-Hant-TW".to_string()],
                apple_intelligence: true,
                local_model: Some("gemma-4-12b".to_string()),
                ..on(KeyPlatform::Macos)
            },
        ),
    ]
}

/// What a first start where `facts` hold stores: no file is there yet.
fn first_start(facts: &SystemFacts) -> AppSettings {
    loaded_with(facts, None).0
}

fn json_of(settings: &AppSettings) -> Value {
    serde_json::to_value(settings).unwrap()
}

/// The names of the values in `factory`'s defaults that aren't `layer`'s,
/// as the page compares them: a missing value counts as none.
fn differing(factory: &Value, layer: &Value) -> Vec<&'static str> {
    PARAMETERS
        .iter()
        .map(|parameter| parameter.name)
        .filter(|name| factory["default_values"][*name] != layer[*name])
        .collect()
}

#[test]
fn a_first_start_differs_from_the_factory_in_nothing_on_every_system() {
    let mut found = Vec::new();
    for (system, facts) in systems() {
        let factory = json_of(&factory_for_window_on(&facts));
        let missing = PARAMETERS
            .iter()
            .filter(|parameter| factory["default_values"].get(parameter.name).is_none())
            .count();
        let stored = json_of(&first_start(&facts));
        let differ = differing(&factory, &stored["default_values"]);
        if missing > 0 || !differ.is_empty() {
            found.push(format!(
                "{system}: {missing} of {} missing, {} differ: {}",
                PARAMETERS.len(),
                differ.len(),
                differ.join(", ")
            ));
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn a_first_start_has_the_workflow_s_own_defaults_from_the_factory() {
    for (system, facts) in systems() {
        let page = crate::workflow::page::editing(
            &first_start(&facts),
            &Scope::Defaults,
            facts.platform(),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(&page.defaults).unwrap(),
            serde_json::to_value(&page.factory).unwrap(),
            "{system}"
        );
        assert_eq!(
            u64::from(page.hold_ms),
            factory_for_window_on(&facts).hold_threshold_ms,
            "{system}"
        );
    }
}

/// Everything else the window reads of the answer, a single setting's reset
/// among it, is the factory setting itself, and the workflow stays away
/// from the window.
#[test]
fn the_window_s_factory_settings_are_the_factory_s_beside_the_defaults() {
    for (system, facts) in systems() {
        let mut factory = factory_for_window_on(&facts);
        if let Some(defaults) = &factory.default_values {
            assert_eq!(defaults.workflow, None, "{system}");
        }
        factory.default_values = None;
        assert_eq!(
            json_of(&factory),
            json_of(&get_default_settings_for(&facts)),
            "{system}"
        );
    }
}

fn cases() -> Value {
    serde_json::from_str(include_str!("../factory_values_cases.json")).expect("the cases")
}

#[test]
fn the_page_s_tests_answer_with_what_the_window_gets() {
    let cases = cases();
    for (system, facts) in systems().into_iter().take(3) {
        let factory = json_of(&factory_for_window_on(&facts));
        let defaults: serde_json::Map<String, Value> = PARAMETERS
            .iter()
            .map(|parameter| {
                let name = parameter.name;
                (name.to_string(), factory["default_values"][name].clone())
            })
            .collect();
        let expected = json!({
            "hold_threshold_ms": factory["hold_threshold_ms"],
            "default_values": defaults,
        });
        assert_eq!(
            cases["factory"][system], expected,
            "factory_values_cases.json for {system} should hold\n{expected:#}"
        );
    }
}

/// The defaults and the profile [`with_profile`] adds.
fn scopes() -> [Scope; 2] {
    let id = PROFILE.to_string();
    [Scope::Defaults, Scope::Profile { id }]
}

/// `settings` with a profile that follows the defaults in everything.
fn with_profile(mut settings: AppSettings) -> AppSettings {
    let profile = profile_for_test(&settings, PROFILE, "Work", |_| {});
    settings.profiles.push(profile);
    settings
}

/// "From the Factory" on every value, in the defaults and in a profile:
/// changed one after the other and set back in the same order, each is
/// the factory's again.
#[test]
fn every_value_goes_back_to_the_factory_s_in_the_defaults_and_in_a_profile() {
    let cases = cases();
    for (system, facts) in systems() {
        let factory = json_of(&factory_for_window_on(&facts));
        for scope in scopes() {
            let at = format!("{system}, {scope:?}");
            let mut settings = with_profile(first_start(&facts));
            let layer = |settings: &AppSettings| {
                let stored = json_of(settings);
                match &scope {
                    Scope::Defaults => stored["default_values"].clone(),
                    Scope::Profile { .. } => stored["profiles"][0]["values"].clone(),
                }
            };
            for parameter in PARAMETERS {
                let name = parameter.name;
                let other = cases["other"][name].clone();
                set_value(&mut settings, &scope, name, other)
                    .unwrap_or_else(|error| panic!("{at}: {name} changed: {error}"));
            }
            assert_eq!(
                differing(&factory, &layer(&settings)).len(),
                PARAMETERS.len(),
                "{at}: every value is another one first"
            );
            let mut refused = Vec::new();
            for parameter in PARAMETERS {
                let name = parameter.name;
                let value = factory["default_values"][name].clone();
                if let Err(error) = set_value(&mut settings, &scope, name, value) {
                    refused.push(format!("{name}: {error}"));
                }
            }
            assert!(
                refused.is_empty(),
                "{at}: {} of {} refused: {}",
                refused.len(),
                PARAMETERS.len(),
                refused.join("; ")
            );
            assert_eq!(
                differing(&factory, &layer(&settings)),
                Vec::<&str>::new(),
                "{at}"
            );
        }
    }
}

/// The same for what the page changes through the workflow: whether earlier
/// dictations go along, the pieces and the hold time.
#[test]
fn the_workflow_s_own_defaults_go_back_too_in_the_defaults_and_in_a_profile() {
    use crate::workflow::page::{edit, editing, WorkflowEditing};
    for (system, facts) in systems() {
        let hold_ms = factory_for_window_on(&facts).hold_threshold_ms;
        for scope in scopes() {
            let at = format!("{system}, {scope:?}");
            let mut settings = with_profile(first_start(&facts));
            let page = |settings: &AppSettings| {
                editing(settings, &scope, facts.platform()).expect("the layer is there")
            };
            let own = |page: &WorkflowEditing| {
                json!([
                    page.defaults.earlier_dictations,
                    page.defaults.pieces,
                    page.hold_ms
                ])
            };
            let factory = page(&settings).factory;
            let from_factory = json!([factory.earlier_dictations, factory.pieces, hold_ms]);
            assert_eq!(own(&page(&settings)), from_factory, "{at}: at first");
            let other = json!({
                "text": { "along": false, "after": "removed" },
                "context": { "along": false, "after": "disabled" },
            });
            for (earlier, pieces, ms, expected) in [
                (true, &other, 700, json!([true, other, 700])),
                (
                    factory.earlier_dictations,
                    &json!(factory.pieces),
                    hold_ms,
                    from_factory.clone(),
                ),
            ] {
                for change in [
                    json!({ "op": "set_earlier_dictations", "value": earlier }),
                    json!({ "op": "set_default_pieces", "pieces": pieces }),
                    json!({ "op": "set_hold_ms", "ms": ms }),
                ] {
                    edit(&mut settings, &scope, &change, facts.platform())
                        .unwrap_or_else(|error| panic!("{at}: {change}: {error}"));
                }
                assert_eq!(own(&page(&settings)), expected, "{at}");
            }
        }
    }
}

/// After onboarding completes and the store is saved and loaded again,
/// fresh settings still match `factory_for_window` in every value
/// (including `spoken_languages`, which the backfill fills when empty).
#[test]
fn fresh_onboarded_settings_match_the_factory_after_reload() {
    let mut cases = systems();
    cases.push((
        "macos in Germany",
        SystemFacts {
            locale: Some("de-DE".to_string()),
            languages: vec!["de-DE".to_string(), "en-US".to_string()],
            platform: Some(KeyPlatform::Macos),
            ..SystemFacts::default()
        },
    ));
    for (system, facts) in cases {
        let mut settings = first_start(&facts);
        settings.onboarding_completed = true;
        let saved = stored_value(&settings);
        let reloaded = loaded_with(&facts, Some(saved)).0;
        let factory = json_of(&factory_for_window_on(&facts));
        let stored = json_of(&reloaded);
        assert_eq!(
            differing(&factory, &stored["default_values"]),
            Vec::<&str>::new(),
            "{system}: spoken_languages factory={:?} stored={:?}",
            factory["default_values"]["spoken_languages"],
            stored["default_values"]["spoken_languages"]
        );
    }
}

/// "From the Factory" on `spoken_languages` restores the system's guessed
/// languages and survives a save and reload when onboarding is completed.
#[test]
fn from_the_factory_restores_spoken_languages_and_survives_reload() {
    let cases = [
        (
            "default system",
            SystemFacts {
                platform: Some(KeyPlatform::Macos),
                ..SystemFacts::default()
            },
            json!(["en"]),
        ),
        (
            "macos in Germany",
            SystemFacts {
                locale: Some("de-DE".to_string()),
                languages: vec!["de-DE".to_string(), "en-US".to_string()],
                platform: Some(KeyPlatform::Macos),
                ..SystemFacts::default()
            },
            json!(["de", "en"]),
        ),
        (
            "macos in Taiwan",
            SystemFacts {
                locale: Some("zh-TW".to_string()),
                languages: vec!["zh-Hant-TW".to_string()],
                platform: Some(KeyPlatform::Macos),
                ..SystemFacts::default()
            },
            json!(["zh", "en"]),
        ),
    ];
    for (system, facts, expected) in cases {
        let factory = json_of(&factory_for_window_on(&facts));
        assert_eq!(
            factory["default_values"]["spoken_languages"], expected,
            "{system}: factory spoken_languages"
        );
        for scope in scopes() {
            let mut settings = with_profile(first_start(&facts));
            settings.onboarding_completed = true;
            set_value(&mut settings, &scope, "spoken_languages", json!(["fr"])).unwrap();
            let value = factory["default_values"]["spoken_languages"].clone();
            set_value(&mut settings, &scope, "spoken_languages", value).unwrap();
            let saved = stored_value(&settings);
            let reloaded = json_of(&loaded_with(&facts, Some(saved)).0);
            let layer = match &scope {
                Scope::Defaults => &reloaded["default_values"],
                Scope::Profile { .. } => &reloaded["profiles"][0]["values"],
            };
            assert_eq!(
                layer["spoken_languages"], expected,
                "{system}, {scope:?}: after reload"
            );
            assert_eq!(
                differing(&factory, layer),
                Vec::<&str>::new(),
                "{system}, {scope:?}"
            );
        }
    }
}
