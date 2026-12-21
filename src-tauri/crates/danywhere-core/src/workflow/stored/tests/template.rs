//! A template applied to the defaults or a profile (`apply_template`): the
//! layer's lists are the template's, its workflow runs with ⌃⇧I besides,
//! its own defaults and the layer's other values stay, and taking it back
//! (`undo_template`) gives the settings exactly as they were.

use super::*;
use crate::workflow::templates::{Template, INSTRUCTION_FROM_REST};
use crate::workflow::{On, REST};

const WORK: &str = "profile_1795300000001";
const FOLLOWS: &str = "profile_1795300000003";

/// A new installation's settings on `platform`, settled. The lists are
/// checked with this build's system, so the tests apply templates there.
fn factory_on(platform: KeyPlatform) -> AppSettings {
    let mut settings = crate::settings::loaded_for(&facts(platform), json!({}));
    settle(&mut settings, platform, None);
    settings
}

/// The systems a template is applied on here: this build's.
const HERE: [fn() -> KeyPlatform; 1] = [crate::settings::system_platform];

/// `settings` after `change` as `settings::update` leaves them: settled.
fn changed(
    settings: &AppSettings,
    platform: KeyPlatform,
    change: impl FnOnce(&mut AppSettings) -> Result<(), String>,
) -> Result<AppSettings, String> {
    let mut next = settings.clone();
    change(&mut next)?;
    settle(&mut next, platform, None);
    Ok(next)
}

fn json_of(settings: &AppSettings) -> Value {
    serde_json::to_value(settings).unwrap()
}

/// The lists of layer `id` as JSON, in the order of `LISTS`.
fn lists_of(settings: &AppSettings, id: &str) -> Vec<Value> {
    let values = serde_json::to_value(layer(settings, id)).unwrap();
    LISTS.iter().map(|list| values[*list].clone()).collect()
}

fn template_lists(template: Template, platform: KeyPlatform) -> Vec<Value> {
    let lists = template.lists(platform);
    vec![
        serde_json::to_value(lists.start_keys).unwrap(),
        serde_json::to_value(lists.hold_keys).unwrap(),
        serde_json::to_value(lists.end_keys).unwrap(),
        serde_json::to_value(lists.instruction_keys).unwrap(),
    ]
}

/// Whether layer `id`'s workflow starts a spoken instruction on ⌃⇧I.
fn has_instruction_from_rest(settings: &AppSettings, id: &str) -> bool {
    workflow_of(&layer(settings, id)).exits.iter().any(|exit| {
        exit.from == REST
            && exit.on == On::Press
            && exit.keys.as_deref() == Some(INSTRUCTION_FROM_REST)
            && exit.steps.first().map(|step| &step.action) == Some(&Action::StartInstruction)
    })
}

fn source_of(settings: &AppSettings, id: &str, platform: KeyPlatform) -> Source {
    runs(
        &layer(settings, id),
        settings.hold_threshold_ms,
        platform,
        settings.keyboard_implementation,
    )
    .1
}

#[test]
fn every_template_applied_to_the_defaults_runs() {
    for platform in HERE.map(|here| here()) {
        for template in Template::ALL {
            let factory = factory_on(platform);
            let applied = changed(&factory, platform, |s| {
                apply_template(s, DEFAULT_PROFILE_ID, template, platform)
                    .map(|_| ())
                    .map_err(|refused| refused.code)
            })
            .unwrap_or_else(|code| panic!("{template:?} {platform:?}: {code}"));
            assert_eq!(
                lists_of(&applied, DEFAULT_PROFILE_ID),
                template_lists(template, platform),
                "{template:?} {platform:?}"
            );
            assert!(
                has_instruction_from_rest(&applied, DEFAULT_PROFILE_ID),
                "{template:?} {platform:?}"
            );
            assert_eq!(
                source_of(&applied, DEFAULT_PROFILE_ID, platform),
                Source::Stored,
                "{template:?} {platform:?}"
            );
        }
    }
}

#[test]
fn taking_a_template_back_gives_the_settings_as_they_were() {
    for platform in HERE.map(|here| here()) {
        for template in Template::ALL {
            let before = factory_on(platform);
            let mut undo = None;
            let applied = changed(&before, platform, |s| {
                undo = Some(
                    apply_template(s, DEFAULT_PROFILE_ID, template, platform)
                        .map_err(|refused| refused.code)?,
                );
                Ok(())
            })
            .unwrap();
            assert_ne!(json_of(&applied), json_of(&before), "{template:?}");
            let undo = undo.unwrap();
            let back = changed(&applied, platform, |s| {
                undo_template(s, &undo).map_err(|refused| refused.code)
            })
            .unwrap();
            assert_eq!(
                json_of(&back),
                json_of(&before),
                "{template:?} {platform:?}"
            );
        }
    }
}

#[test]
fn a_template_in_a_profile_is_its_own_whole_workflow_and_leaves_the_defaults() {
    let platform = crate::settings::system_platform();
    let before = three_profiles();
    let mut undo = None;
    let applied = changed(&before, platform, |s| {
        undo = Some(
            apply_template(s, FOLLOWS, Template::SeparateKeys, platform)
                .map_err(|refused| refused.code)?,
        );
        Ok(())
    })
    .unwrap();
    let profile = applied.profiles.iter().find(|p| p.id == FOLLOWS).unwrap();
    assert!(profile.own.contains(FIELD));
    assert_eq!(
        lists_of(&applied, FOLLOWS),
        template_lists(Template::SeparateKeys, platform)
    );
    assert!(has_instruction_from_rest(&applied, FOLLOWS));
    assert_eq!(source_of(&applied, FOLLOWS, platform), Source::Stored);
    // The defaults and the other profiles are as they were.
    assert_eq!(
        serde_json::to_value(&applied.default_values).unwrap(),
        serde_json::to_value(&before.default_values).unwrap()
    );
    for other in applied.profiles.iter().filter(|p| p.id != FOLLOWS) {
        let was = before.profiles.iter().find(|p| p.id == other.id).unwrap();
        assert_eq!(
            serde_json::to_value(other).unwrap(),
            serde_json::to_value(was).unwrap()
        );
    }
    let back = changed(&applied, platform, |s| {
        undo_template(s, undo.as_ref().unwrap()).map_err(|refused| refused.code)
    })
    .unwrap();
    assert_eq!(json_of(&back), json_of(&before));
}

#[test]
fn a_profile_with_entries_of_its_own_gets_them_back() {
    let platform = crate::settings::system_platform();
    let before = three_profiles();
    let mut undo = None;
    let applied = changed(&before, platform, |s| {
        undo = Some(
            apply_template(s, WORK, Template::OneKeyAsSpoken, platform)
                .map_err(|refused| refused.code)?,
        );
        Ok(())
    })
    .unwrap();
    assert_eq!(
        lists_of(&applied, WORK),
        template_lists(Template::OneKeyAsSpoken, platform)
    );
    let back = changed(&applied, platform, |s| {
        undo_template(s, undo.as_ref().unwrap()).map_err(|refused| refused.code)
    })
    .unwrap();
    assert_eq!(json_of(&back), json_of(&before));
}

#[test]
fn the_workflow_s_own_defaults_and_the_layer_s_other_values_stay() {
    let platform = crate::settings::system_platform();
    let mut settings = three_profiles();
    edit_layer(
        &mut settings,
        DEFAULT_PROFILE_ID,
        &Edit::Several {
            edits: vec![
                Edit::SetHoldMs { ms: 700 },
                Edit::SetEarlierDictations { value: true },
            ],
        },
        platform,
    )
    .unwrap();
    settle(&mut settings, platform, None);
    let before_values = layer(&settings, DEFAULT_PROFILE_ID);
    let applied = changed(&settings, platform, |s| {
        apply_template(s, DEFAULT_PROFILE_ID, Template::SeparateKeys, platform)
            .map(|_| ())
            .map_err(|refused| refused.code)
    })
    .unwrap();
    let workflow = workflow_of(&layer(&applied, DEFAULT_PROFILE_ID));
    assert_eq!(workflow.hold_ms, 700);
    assert!(workflow.defaults.earlier_dictations);
    // Every value but the four lists, the mode and the workflow is as it
    // was.
    let strip = |values: ProfileValues| {
        let mut json = serde_json::to_value(values).unwrap();
        for field in LISTS.iter().copied().chain([FIELD, "post_process_mode"]) {
            json.as_object_mut().unwrap().remove(field);
        }
        json
    };
    assert_eq!(
        strip(layer(&applied, DEFAULT_PROFILE_ID)),
        strip(before_values)
    );
}

#[test]
fn a_template_applied_twice_is_taken_back_step_by_step() {
    let platform = crate::settings::system_platform();
    let first = factory_on(platform);
    let mut undos = Vec::new();
    let second = changed(&first, platform, |s| {
        undos.push(
            apply_template(s, DEFAULT_PROFILE_ID, Template::OneKeyAsSpoken, platform)
                .map_err(|r| r.code)?,
        );
        Ok(())
    })
    .unwrap();
    let third = changed(&second, platform, |s| {
        undos.push(
            apply_template(s, DEFAULT_PROFILE_ID, Template::SeparateKeys, platform)
                .map_err(|r| r.code)?,
        );
        Ok(())
    })
    .unwrap();
    let back_to_second = changed(&third, platform, |s| {
        undo_template(s, &undos[1]).map_err(|r| r.code)
    })
    .unwrap();
    assert_eq!(json_of(&back_to_second), json_of(&second));
    let back_to_first = changed(&back_to_second, platform, |s| {
        undo_template(s, &undos[0]).map_err(|r| r.code)
    })
    .unwrap();
    assert_eq!(json_of(&back_to_first), json_of(&first));
}
