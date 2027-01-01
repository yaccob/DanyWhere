//! DanyWhere: the speech models the steps of a workflow name, each as it was
//! chosen (`model_choice`). A step's model counts like a profile's own: its
//! files aren't deleted for a server (`server_offer::removable`), and where
//! one is for this computer, no recording that may end with it goes out
//! while it is spoken ([`an_end_stays_here`]). Which one counts once it has
//! ended says `workflow::stored::model_at_end`.

use serde_json::Value;

use crate::model_choice::only_here;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::AppSettings;
use crate::workflow::{stored::of_layer, Step, Stored};

/// The speech models `steps` name.
pub(crate) fn named_by(steps: &[Step]) -> impl Iterator<Item = &str> {
    let named = steps.iter().map(|step| step.values.get("selected_model"));
    named.filter_map(|model| model?.as_str())
}

/// The speech models the steps of `workflow` name, as it is stored. One of a
/// newer form doesn't run here and names none.
pub(crate) fn named_in(workflow: &Value) -> Vec<String> {
    let Stored::Known(workflow) = Stored::read(workflow) else {
        return Vec::new();
    };
    let exits = workflow.exits.iter();
    let named = exits.flat_map(|exit| named_by(&exit.steps));
    named.map(str::to_string).collect()
}

/// The speech models the steps of every layer's workflow name.
pub fn of_every_layer(settings: &AppSettings) -> Vec<String> {
    let layers = std::iter::once(DEFAULT_PROFILE_ID)
        .chain(settings.profiles.iter().map(|profile| profile.id.as_str()));
    layers
        .filter_map(|id| of_layer(settings, id))
        .flat_map(named_in)
        .collect()
}

/// Whether nothing of a dictation with `settings` may go to a server while it
/// is spoken: its own model runs on this computer alone, or one of its ends
/// may. The one answer for the live words and for the pieces that go out
/// before the end.
pub fn stays_while_spoken(settings: &AppSettings) -> bool {
    only_here(&settings.selected_model) || an_end_stays_here(settings)
}

/// Whether a dictation with `settings` may end with a step whose speech
/// model runs on this computer alone. Which end it takes is known only once
/// it is spoken, so until then nothing of it may go to a server, whatever
/// its profile's model is.
pub fn an_end_stays_here(settings: &AppSettings) -> bool {
    let named = settings.workflow.as_ref().map(named_in);
    named.is_some_and(|named| named.iter().any(|model| only_here(model)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model_choice::on_this_computer;
    use crate::server_offer::{removable, Downloaded};

    const ULTRA: &str = "parakeet-ultra";
    const TURBO: &str = "whisper-large-v3-turbo";
    const WORK: &str = "profile_1795300000001";

    fn id(model: &str) -> String {
        let id = crate::catalog::app_model_id(model);
        id.expect("in the catalog").to_string()
    }

    /// `workflow` with `model` at each step that recognizes speech.
    fn naming(mut workflow: Value, model: &str) -> Value {
        let mut named = 0;
        for exit in workflow["exits"].as_array_mut().unwrap() {
            let steps = exit["steps"].as_array_mut().into_iter().flatten();
            for step in steps.filter(|step| step["do"] == "recognize") {
                step["values"] = serde_json::json!({ "selected_model": model });
                named += 1;
            }
        }
        assert!(named > 0, "no step recognizes speech");
        workflow
    }

    /// The server's line everywhere, and `model` at the steps of the layer
    /// `at`'s workflow.
    fn stored(at: &str, model: &str) -> AppSettings {
        let mut settings = crate::settings::load(&crate::settings::testing::MemoryFile::default());
        settings.selected_model = id(ULTRA);
        let values = settings.default_values.as_mut().expect("the defaults");
        values.selected_model = id(ULTRA);
        let workflow = values.workflow.clone().expect("their workflow");
        let changed = naming(workflow, model);
        if at == DEFAULT_PROFILE_ID {
            values.workflow = Some(changed.clone());
            settings.workflow = Some(changed);
        } else {
            let mut work = crate::profiles::profile_for_test(&settings, at, "Work", |_| {});
            work.values.workflow = Some(changed);
            work.own.insert("workflow".to_string());
            settings.profiles.push(work);
        }
        settings
    }

    #[test]
    fn the_offers_box_deletes_no_model_a_step_chose_for_this_computer() {
        let downloaded = [ULTRA, TURBO].map(|model| Downloaded {
            id: id(model),
            custom: false,
        });
        for layer in [DEFAULT_PROFILE_ID, WORK] {
            for keep_defaults in [false, true] {
                let settings = stored(layer, &on_this_computer(&id(TURBO)));
                let gone = removable(
                    &settings,
                    &downloaded,
                    &of_every_layer(&settings),
                    keep_defaults,
                );
                assert!(!gone.contains(&id(TURBO)), "{layer}: {gone:?}");
                assert_eq!(gone.contains(&id(ULTRA)), !keep_defaults, "{layer}");
            }
        }
    }

    #[test]
    fn a_recording_may_end_here_where_a_step_of_its_own_workflow_says_so() {
        for (at, model, stays) in [
            (DEFAULT_PROFILE_ID, on_this_computer(&id(TURBO)), true),
            (DEFAULT_PROFILE_ID, "a-file-of-mine".to_string(), true),
            (DEFAULT_PROFILE_ID, id(TURBO), false),
            // Another profile's workflow says nothing of this dictation.
            (WORK, on_this_computer(&id(TURBO)), false),
        ] {
            assert_eq!(an_end_stays_here(&stored(at, &model)), stays, "{model}");
        }
        let newer = serde_json::json!({ "format": 99, "exits": [] });
        assert!(named_in(&newer).is_empty());
        let mut none = stored(DEFAULT_PROFILE_ID, TURBO);
        none.workflow = None;
        assert!(!an_end_stays_here(&none));
    }
}
