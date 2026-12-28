//! The speech model chosen in the settings, wherever they hold it: in the
//! values in use (the flat field), in the defaults and in every profile.
//!
//! A model's id can change while its file stays: a file put into the models
//! folder is a model named after the file, and once the catalog offers that
//! very file it is the catalog's model under the catalog's id. The choice
//! then has to follow the file in every place at once, so that the profiles
//! stay coupled to the defaults as they were.

use std::collections::BTreeSet;

use crate::settings::AppSettings;

/// Every model id the settings hold as a chosen speech model; never the
/// empty one, which stands for no choice. The models alone, whichever place
/// they are chosen for (`model_choice`).
pub fn ids(settings: &AppSettings) -> BTreeSet<String> {
    let defaults = settings.default_values.iter().map(|v| &v.selected_model);
    let profiles = settings.profiles.iter().map(|p| &p.values.selected_model);
    std::iter::once(&settings.selected_model)
        .chain(defaults)
        .chain(profiles)
        .filter(|id| !id.is_empty())
        .map(|id| crate::model_choice::model_of(id).to_string())
        .collect()
}

/// Puts `to` wherever the settings hold `from` as the chosen speech model,
/// also where they note it as the person's choice. `from` is a file's name,
/// which no server got, so `to` is chosen for this computer
/// (`model_choice::on_this_computer`).
/// Which values are a profile's own stays as it is: equal ids stay equal.
/// Returns whether anything changed.
pub fn rename(settings: &mut AppSettings, from: &str, to: &str) -> bool {
    if from.is_empty() || from == to {
        return false;
    }
    let to = &crate::model_choice::on_this_computer(to);
    let defaults = settings
        .default_values
        .iter_mut()
        .map(|v| &mut v.selected_model);
    let profiles = settings
        .profiles
        .iter_mut()
        .map(|p| &mut p.values.selected_model);
    let mut changed = false;
    for id in std::iter::once(&mut settings.selected_model)
        .chain(defaults)
        .chain(profiles)
    {
        if id == from {
            *id = to.to_string();
            changed = true;
        }
    }
    crate::server_model_choice::renamed(settings, from, to) || changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{Profile, ProfileValues};

    const FILE: &str = "nemotron-3.5-asr-streaming-0.6b-Q8_0";
    const CATALOG: &str = "handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf";
    const OTHER: &str = "handy-computer/parakeet-ultra-gguf/parakeet-ultra-Q8_0.gguf";

    /// Settings whose defaults choose `default_model`, with one profile per
    /// `(id, model)`; a profile whose model differs holds it as its own.
    fn settings_with(default_model: &str, profiles: &[(&str, &str)]) -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.selected_model = default_model.to_string();
        let defaults = ProfileValues::from_settings(&settings);
        for (id, model) in profiles {
            let mut values = defaults.clone();
            values.selected_model = model.to_string();
            let mut profile = Profile::new(*id, *id, values);
            if *model != default_model {
                profile.own.insert("selected_model".to_string());
            }
            settings.profiles.push(profile);
        }
        settings.default_values = Some(defaults);
        settings
    }

    fn model_of<'a>(settings: &'a AppSettings, profile: &str) -> &'a str {
        &settings
            .profiles
            .iter()
            .find(|p| p.id == profile)
            .expect("the profile exists")
            .values
            .selected_model
    }

    #[test]
    fn lists_the_models_chosen_in_use_in_the_defaults_and_in_profiles() {
        let settings = settings_with(OTHER, &[("work", FILE), ("private", OTHER), ("none", "")]);
        assert_eq!(
            ids(&settings),
            [FILE, OTHER].into_iter().map(String::from).collect()
        );
    }

    /// The file's new name in the settings: it was this computer's, and
    /// stays so.
    fn here() -> String {
        crate::model_choice::on_this_computer(CATALOG)
    }

    #[test]
    fn a_rename_reaches_the_defaults_and_every_profile_that_follows_them() {
        let mut settings = settings_with(FILE, &[("private", FILE), ("work", OTHER)]);

        assert!(rename(&mut settings, FILE, CATALOG));

        assert_eq!(settings.selected_model, here());
        assert_eq!(
            settings.default_values.as_ref().unwrap().selected_model,
            here()
        );
        assert_eq!(model_of(&settings, "private"), here());
        assert_eq!(model_of(&settings, "work"), OTHER);
        // Nothing else moved, so writing the settings routes no change.
        let renamed = settings.clone();
        assert!(!crate::profile_layers::route_flat(&mut settings));
        assert_eq!(
            serde_json::to_value(&settings).unwrap(),
            serde_json::to_value(&renamed).unwrap()
        );
    }

    #[test]
    fn a_rename_reaches_a_profile_that_chose_the_model_as_its_own() {
        let mut settings = settings_with(OTHER, &[("work", FILE)]);

        assert!(rename(&mut settings, FILE, CATALOG));

        assert_eq!(settings.selected_model, OTHER);
        assert_eq!(model_of(&settings, "work"), here());
        let work = settings.profiles.iter().find(|p| p.id == "work").unwrap();
        assert!(work.own.contains("selected_model"));
    }

    #[test]
    fn nothing_changes_without_the_old_id() {
        let mut settings = settings_with(OTHER, &[("work", OTHER)]);
        let before = serde_json::to_value(&settings).unwrap();

        assert!(!rename(&mut settings, FILE, CATALOG));
        assert!(!rename(&mut settings, "", CATALOG));
        assert!(!rename(&mut settings, OTHER, OTHER));

        assert_eq!(serde_json::to_value(&settings).unwrap(), before);
    }
}
