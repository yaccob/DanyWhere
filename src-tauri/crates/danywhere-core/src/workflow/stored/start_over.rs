//! The starting picture of a layer's workflow on the page "Workflow".

use serde_json::Value;

use super::check_names;
use super::{layer_values, lossless, made_from_nothing_here, put_layer, Making, Refused};
use super::{FIELD, LISTS};
use crate::append_text::KeyPlatform;
use crate::profiles::{ProfileValues, DEFAULT_PROFILE_ID};
use crate::settings::AppSettings;

/// The starting picture of layer `id` (plan 3): in a profile, the
/// defaults' (its own lists, mode, check of the names and workflow coupled
/// to them again); in the defaults, the factory's lists and mode,
/// `factory` (the page asks first), and the workflow they make, checking
/// the names as the factory's does.
pub fn start_over(
    settings: &mut AppSettings,
    id: &str,
    factory: &ProfileValues,
    platform: KeyPlatform,
) -> Result<(), Refused> {
    let refused = |reason: String| Refused::new(format!("start-over:{reason}"));
    if id == DEFAULT_PROFILE_ID {
        let factory_fields = serde_json::to_value(factory).map_err(|e| refused(e.to_string()))?;
        // Together: each list set alone would be checked against the
        // others as they are now, which the factory's may not fit.
        let changes: Vec<(&str, Value)> = LISTS
            .iter()
            .copied()
            .chain(["post_process_mode"])
            .map(|field| (field, factory_fields[field].clone()))
            .collect();
        crate::profile_layers::set_default_values(settings, &changes).map_err(refused)?;
        // The factory's ends check the names as its switch says.
        check_names::set_switch(settings, id, factory.word_list_llm_check);
    } else {
        let fields: Vec<String> = LISTS
            .iter()
            .copied()
            .chain(["post_process_mode", check_names::CHECK_SWITCH, FIELD])
            .map(str::to_string)
            .collect();
        // A workflow changed on the page, which the lists don't say, goes
        // too, kept to restore: noted as made from no values here, the
        // profile follows the defaults' and `settle` keeps it as earlier
        // rather than bring it back from `workflows.json`.
        let changed = settings
            .profiles
            .iter()
            .find(|p| p.id == id && p.own.contains(FIELD))
            .and_then(|p| p.values.workflow.clone())
            .filter(|stored| !lossless(stored));
        crate::profile_layers::reset_values(settings, id, &fields).map_err(refused)?;
        if let Some(profile) = settings.profiles.iter_mut().find(|p| p.id == id) {
            profile.values.workflow = changed.map(made_from_nothing_here);
        }
    }
    let making = Making::of(settings, platform);
    let values = layer_values(settings, id)?;
    let sha256 = making.checksum(&values);
    if id == DEFAULT_PROFILE_ID {
        let made = making.made(&values, &sha256);
        put_layer(settings, id, made, false);
    }
    // Settled by `settings::update`, as after [`store_edited`].
    Ok(())
}
