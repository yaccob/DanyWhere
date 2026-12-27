//! DanyWhere: the speech model a Sharplight server writes a person's
//! dictation languages with, chosen by the app itself once the server lets
//! the person in (the user's 232; the onboarding's sketch, sidecar
//! qa/2026-12-11_1340_onboarding-mit-server-skizze.md).
//!
//! The onboarding chose it only while its screens were open and the server
//! already let the person in, so a tester who finished it while waiting to
//! be unlocked was left without a model, also after a restart (sidecar
//! qa/2026-12-11_1606_auftrag-onboarding-fehler-beheben.md, findings 1 and
//! 2). The app asks [`model_to_choose`] whenever the link to the server
//! changes, so the choice follows the unlock whatever is open.
//!
//! The rule is the onboarding's `serverModelFor`
//! (`src/components/onboarding/serverWay.ts`): by the server's map of which
//! model writes which language ([`SpeechModelMap`], as far as the server
//! lists its models), for each language its own entry's models, else those
//! of the map's default that speak it by the catalog; the first model, in
//! the order of the first language and then the others, that writes every
//! language chosen.

use crate::settings::AppSettings;
use crate::speech_model_map::{ModelChoice, SpeechModelMap};

/// The server's model for some languages, by its catalog id, or none and
/// the languages that keep it from being one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerPick {
    /// The catalog id of the model that writes every language.
    pub model: Option<String>,
    /// The languages the closest model lacks; empty with a model.
    pub missing: Vec<String>,
}

/// The model the server writes `languages` with, by `map` as far as the
/// server lists its models (`SpeechModelMap::offered`). Without languages:
/// the first model of the map's default that the server lists.
pub fn writer_for(languages: &[String], map: &SpeechModelMap) -> ServerPick {
    // The catalog id of the listed model `name` that writes text.
    let writer = |name: &String| -> Option<&str> {
        map.models
            .iter()
            .find(|model| &model.name == name && model.whole)
            .map(|model| model.catalog_id.as_str())
    };
    if languages.is_empty() {
        return ServerPick {
            model: map
                .default
                .whole
                .iter()
                .find_map(writer)
                .map(str::to_string),
            missing: Vec::new(),
        };
    }
    // The models that write each language, the one to take first first.
    let writers: Vec<Vec<&str>> = languages
        .iter()
        .map(|language| {
            let own = own_entry(map, language);
            own.map_or(&map.default.whole, |choice| &choice.whole)
                .iter()
                .filter_map(writer)
                .filter(|catalog_id| own.is_some() || speaks(catalog_id, language))
                .collect()
        })
        .collect();
    let mut candidates: Vec<&str> = Vec::new();
    for catalog_id in writers.iter().flatten() {
        if !candidates.contains(catalog_id) {
            candidates.push(catalog_id);
        }
    }
    let writes = |catalog_id: &str| -> Vec<&String> {
        languages
            .iter()
            .zip(&writers)
            .filter(|(_, by)| by.contains(&catalog_id))
            .map(|(language, _)| language)
            .collect()
    };
    if let Some(fits) = candidates
        .iter()
        .find(|catalog_id| writes(catalog_id).len() == languages.len())
    {
        return ServerPick {
            model: Some(fits.to_string()),
            missing: Vec::new(),
        };
    }
    // The first that writes the most of them.
    let mut closest: Option<&str> = None;
    for catalog_id in &candidates {
        if closest.is_none_or(|best| writes(catalog_id).len() > writes(best).len()) {
            closest = Some(catalog_id);
        }
    }
    let written = closest.map(writes).unwrap_or_default();
    ServerPick {
        model: None,
        missing: languages
            .iter()
            .filter(|language| !written.contains(language))
            .cloned()
            .collect(),
    }
}

/// The map's own entry for `language`, by its code or its identity.
fn own_entry<'a>(map: &'a SpeechModelMap, language: &str) -> Option<&'a ModelChoice> {
    map.languages.get(language).or_else(|| {
        map.languages
            .get(&crate::catalog::language_identity(language))
    })
}

/// Whether the catalog's model `catalog_id` speaks `language`.
fn speaks(catalog_id: &str, language: &str) -> bool {
    crate::catalog::app_model_id(catalog_id).is_some_and(|app_id| {
        crate::catalog::model_languages(app_id)
            .contains(&crate::catalog::language_identity(language))
    })
}

/// Whether the server writes `language` with the catalog's model
/// `catalog_id`, as far as a choice of his goes: the language's own entry
/// names it, or the catalog says it speaks the language.
fn can_write(map: &SpeechModelMap, catalog_id: &str, language: &str) -> bool {
    let named = own_entry(map, language).is_some_and(|choice| {
        choice.whole.iter().any(|name| {
            map.models
                .iter()
                .any(|model| &model.name == name && model.catalog_id == catalog_id)
        })
    });
    named || speaks(catalog_id, language)
}

/// Whether the server behind `map` writes every language of the person's
/// with the chosen model (`selected_model`): it lists the model as one that
/// writes text, and each language's own entry names it or the catalog says
/// it speaks the language.
fn server_writes_choice(settings: &AppSettings, map: &SpeechModelMap) -> bool {
    let Some(catalog_id) = crate::catalog::catalog_id(&settings.selected_model) else {
        return false;
    };
    let written = map
        .models
        .iter()
        .any(|model| model.catalog_id == catalog_id && model.whole);
    written
        && settings
            .spoken_languages
            .iter()
            .all(|language| can_write(map, catalog_id, language))
}

/// The layer `selected_model` comes from now, by the key the note of the
/// person's choices (`speech_models_chosen_by_person`) keeps it under: the
/// profile in use where it holds a model of its own, else the defaults
/// (`profiles::DEFAULT_PROFILE_ID`), as `profile_layers::route_flat` sends
/// a change of it.
fn layer_in_use(settings: &AppSettings) -> &str {
    match crate::profiles::active_profile(settings) {
        Some(profile) if profile.own.contains("selected_model") => profile.id.as_str(),
        _ => crate::profiles::DEFAULT_PROFILE_ID,
    }
}

/// The key `scope` is noted under in `speech_models_chosen_by_person`.
fn layer_of(scope: &crate::profile_layers::Scope) -> &str {
    match scope {
        crate::profile_layers::Scope::Defaults => crate::profiles::DEFAULT_PROFILE_ID,
        crate::profile_layers::Scope::Profile { id } => id.as_str(),
    }
}

/// Whether the model in use is the one the person chose themselves in the
/// layer it comes from (`speech_models_chosen_by_person`) and the server
/// behind `map` writes text with it, whichever languages it lacks. A store
/// from before there was a note of it has none, and today's rule applies
/// to it.
fn person_s_offered_choice(settings: &AppSettings, map: &SpeechModelMap) -> bool {
    let chosen = settings
        .speech_models_chosen_by_person
        .get(layer_in_use(settings))
        .map(String::as_str)
        .unwrap_or_default();
    if chosen.is_empty() || chosen != settings.selected_model {
        return false;
    }
    crate::catalog::catalog_id(chosen).is_some_and(|catalog_id| {
        map.models
            .iter()
            .any(|model| model.catalog_id == catalog_id && model.whole)
    })
}

/// The model the app chooses for the dictation now, by the id the app
/// knows it under (`catalog::app_model_id`), or `None` to leave the choice
/// as it is. Only while the settings use a Sharplight server
/// (`sharplight_in_use`) and its link is open (`map`: what it lists now),
/// and only where the choice can't go now: no model is chosen, or the
/// chosen one has no files here (`selected_has_files`) and the server
/// doesn't write with it, or doesn't speak one of his languages
/// (`spoken_languages`). A choice of his that can run stays: a model with
/// files here whatever the languages say, and another model the server
/// writes his languages with (the coordinator's condition of 16:12). A
/// model of the server's the person chose themselves
/// (`speech_models_chosen_by_person`, in the layer the model comes from) stays as long as the server offers
/// it, also where it lacks one of the languages; a choice of the app's own,
/// or one of a store from before that note, doesn't.
///
/// While the switch is due (`server_model_switch_due`: a sign-in just
/// ended well, or the first link after the update to 0.9.8), a model with
/// files here no longer keeps the choice: the person signed in to dictate
/// on the server (298 b, point 1), nor does a choice of the person's made
/// before it ([`signed_in`] forgets those). One the person made since, in
/// the layer the model comes from, stays: the switch is still due where it
/// was made for a profile or the defaults while another was in use. A model
/// the server writes his languages with still stays.
pub fn model_to_choose(
    settings: &AppSettings,
    map: Option<&SpeechModelMap>,
    selected_has_files: bool,
) -> Option<String> {
    crate::sharplight_server::sharplight_in_use(settings)?;
    let map = map?;
    let selected = settings.selected_model.as_str();
    if !selected.is_empty() {
        if selected_has_files && (!settings.server_model_switch_due || noted_as_chosen(settings)) {
            return None;
        }
        if !settings.server_model_switch_due && person_s_offered_choice(settings, map) {
            return None;
        }
        if server_writes_choice(settings, map) {
            return None;
        }
    }
    let pick = writer_for(&settings.spoken_languages, map);
    let app_id = crate::catalog::app_model_id(pick.model.as_deref()?)?;
    (app_id != selected).then(|| app_id.to_string())
}

/// Whether the switch the settings hold as due (`server_model_switch_due`)
/// has come about: a Sharplight server is in use, its link is open (`map`),
/// and the chosen model is one it writes every language of the person's
/// with.
pub fn switch_settled(settings: &AppSettings, map: Option<&SpeechModelMap>) -> bool {
    crate::sharplight_server::sharplight_in_use(settings).is_some()
        && map.is_some_and(|map| server_writes_choice(settings, map))
}

/// A sign-in to a Sharplight server has ended well: the next open link
/// puts the person on its model, over a model with files here
/// (`downloaded`: the ids of all of them), also over one the person chose
/// until now, in whichever layer. Their notes go, so that a note of such a
/// model is of a choice made since, which [`model_to_choose`] leaves alone.
pub fn signed_in(settings: &mut AppSettings, downloaded: &[String]) {
    settings.server_model_switch_due = true;
    settings
        .speech_models_chosen_by_person
        .retain(|_, model| !downloaded.contains(model));
}

/// The person set `field` of `scope` to `value` by hand (the command
/// `set_profile_value`, which the page Models writes its choice with). A
/// speech model set so is the person's choice in that layer
/// (`speech_models_chosen_by_person`), beside the choices of the other
/// layers; a choice emptied is none. Where it is the one in use now, it
/// also ends a switch still due, as a choice from the tray does
/// ([`chosen_by_person`]).
pub fn set_by_person(
    settings: &mut AppSettings,
    scope: &crate::profile_layers::Scope,
    field: &str,
    value: serde_json::Value,
) -> Result<(), String> {
    let model = (field == "selected_model")
        .then(|| value.as_str().map(str::to_string))
        .flatten();
    crate::profile_layers::set_value(settings, scope, field, value)?;
    let Some(model) = model else {
        return Ok(());
    };
    let layer = layer_of(scope).to_string();
    if model.is_empty() {
        settings.speech_models_chosen_by_person.remove(&layer);
    } else if settings.selected_model == model && layer_in_use(settings) == layer {
        chosen_by_person(settings);
    } else {
        settings.speech_models_chosen_by_person.insert(layer, model);
    }
    Ok(())
}

/// Whether the model in use is noted as the person's choice in the layer
/// it comes from, so that [`chosen_by_person`] would note nothing new.
pub fn noted_as_chosen(settings: &AppSettings) -> bool {
    settings
        .speech_models_chosen_by_person
        .get(layer_in_use(settings))
        .is_some_and(|chosen| *chosen == settings.selected_model)
}

/// The person chose the speech model in use (`selected_model`) themselves:
/// it is theirs in the layer it comes from, and a switch still due is off.
pub fn chosen_by_person(settings: &mut AppSettings) {
    let layer = layer_in_use(settings).to_string();
    if settings.selected_model.is_empty() {
        settings.speech_models_chosen_by_person.remove(&layer);
    } else {
        settings
            .speech_models_chosen_by_person
            .insert(layer, settings.selected_model.clone());
    }
    settings.server_model_switch_due = false;
    // The offer's box deletes the models only for a switch to the server.
    settings.remove_models_on_server = false;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sharplight_server::ServerKind;

    const TODAY: &str = r#"{
      "format": 1,
      "models": {
        "parakeet-ultra": {"catalog_id": "parakeet-ultra", "whole": true},
        "nemotron-3.5-asr-streaming-0.6b": {"catalog_id": "nemotron-3.5-asr-streaming-0.6b", "live": true},
        "qwen3-asr-1.7b": {"catalog_id": "Qwen3-ASR-1.7B", "whole": true, "takes_prompt": true}
      },
      "default": {"whole": ["parakeet-ultra"], "live": ["nemotron-3.5-asr-streaming-0.6b"]},
      "languages": {"ja": {"whole": ["qwen3-asr-1.7b"], "live": ["nemotron-3.5-asr-streaming-0.6b"]}}
    }"#;

    /// The room `test` as it lists its models on 2026-12-11.
    const ROOM: [&str; 4] = [
        "parakeet-ultra",
        "nemotron-3.5-asr-streaming-0.6b",
        "gemma-4-12b",
        "qwen3-asr-1.7b",
    ];

    fn listed(names: &[&str]) -> SpeechModelMap {
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        SpeechModelMap::parse(TODAY.as_bytes())
            .expect("the map")
            .offered(&names)
    }

    fn languages(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|code| code.to_string()).collect()
    }

    fn app_id(catalog_id: &str) -> String {
        crate::catalog::app_model_id(catalog_id)
            .expect("a model of the catalog")
            .to_string()
    }

    /// Settings on the server's way: a Sharplight server in use, the
    /// languages `codes`, the model `selected`.
    fn on_the_server(codes: &[&str], selected: &str) -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.server_kind = ServerKind::Sharplight;
        settings.server_enabled = true;
        settings.sharplight_address = "https://api.danywhere.net/v1".to_string();
        settings.spoken_languages = languages(codes);
        settings.selected_model = selected.to_string();
        // The switch came about before, as in a store of 0.9.7 that was
        // read once by this version and dictates on the server.
        settings.server_model_switch_due = false;
        settings
    }

    /// The same, with the switch due (a sign-in just ended well, or the
    /// first start of this version).
    fn due(codes: &[&str], selected: &str) -> AppSettings {
        let mut settings = on_the_server(codes, selected);
        settings.server_model_switch_due = true;
        settings
    }

    #[test]
    fn german_is_written_by_parakeet_ultra() {
        let pick = writer_for(&languages(&["de"]), &listed(&ROOM));
        assert_eq!(pick.model.as_deref(), Some("parakeet-ultra"));
        assert!(pick.missing.is_empty());
        let pick = writer_for(&languages(&["de", "en"]), &listed(&ROOM));
        assert_eq!(pick.model.as_deref(), Some("parakeet-ultra"));
    }

    #[test]
    fn japanese_is_written_by_its_own_entry_s_model() {
        let pick = writer_for(&languages(&["ja"]), &listed(&ROOM));
        assert_eq!(pick.model.as_deref(), Some("Qwen3-ASR-1.7B"));
    }

    #[test]
    fn a_model_the_server_does_not_list_is_not_taken() {
        // Without Qwen in the room, Japanese has no writer: its own entry
        // names Qwen alone.
        let pick = writer_for(
            &languages(&["ja"]),
            &listed(&["parakeet-ultra", "nemotron-3.5-asr-streaming-0.6b"]),
        );
        assert_eq!(pick.model, None);
        assert_eq!(pick.missing, languages(&["ja"]));
    }

    #[test]
    fn languages_no_one_model_writes_name_what_the_closest_lacks() {
        let pick = writer_for(&languages(&["de", "ja"]), &listed(&ROOM));
        assert_eq!(pick.model, None);
        assert_eq!(pick.missing.len(), 1, "{pick:?}");
    }

    #[test]
    fn without_languages_the_default_s_first_listed_model_writes() {
        let pick = writer_for(&[], &listed(&ROOM));
        assert_eq!(pick.model.as_deref(), Some("parakeet-ultra"));
    }

    #[test]
    fn a_tester_let_in_without_a_model_gets_the_server_s_model() {
        // Finding 1: the onboarding ended before the unlock, nothing chosen.
        let settings = on_the_server(&["de"], "");
        assert_eq!(
            model_to_choose(&settings, Some(&listed(&ROOM)), false),
            Some(app_id("parakeet-ultra"))
        );
        // Finding 2: Japanese, by the app's id of Qwen.
        let settings = on_the_server(&["ja"], "");
        assert_eq!(
            model_to_choose(&settings, Some(&listed(&ROOM)), false),
            Some(app_id("Qwen3-ASR-1.7B"))
        );
    }

    #[test]
    fn a_model_without_files_the_server_does_not_write_with_is_replaced() {
        // Chosen for German, then the server stopped listing it, or the
        // person's languages say Japanese now.
        let settings = on_the_server(&["ja"], &app_id("parakeet-ultra"));
        let without_parakeet = listed(&["qwen3-asr-1.7b"]);
        assert_eq!(
            model_to_choose(&settings, Some(&without_parakeet), false),
            Some(app_id("Qwen3-ASR-1.7B"))
        );
    }

    #[test]
    fn a_chosen_model_that_can_run_stays() {
        // The server writes German with it.
        let settings = on_the_server(&["de"], &app_id("parakeet-ultra"));
        assert_eq!(
            model_to_choose(&settings, Some(&listed(&ROOM)), false),
            None
        );
        // Its files are here: a model of this computer stays, whatever the
        // languages say.
        for codes in [&["de"][..], &["ja"][..]] {
            let settings = on_the_server(codes, &app_id("whisper-large-v3-turbo"));
            assert_eq!(
                model_to_choose(&settings, Some(&listed(&ROOM)), true),
                None,
                "{codes:?}"
            );
        }
    }

    #[test]
    fn another_server_model_he_chose_stays_while_it_speaks_his_languages() {
        // The rule would take Parakeet Ultra for German; Qwen, chosen by
        // him and listed, speaks German too.
        let settings = on_the_server(&["de"], &app_id("Qwen3-ASR-1.7B"));
        assert_eq!(
            model_to_choose(&settings, Some(&listed(&ROOM)), false),
            None
        );
    }

    #[test]
    fn a_server_model_that_does_not_speak_a_new_language_is_replaced() {
        // Chosen for German, then he dictates Japanese.
        let settings = on_the_server(&["ja"], &app_id("parakeet-ultra"));
        assert_eq!(
            model_to_choose(&settings, Some(&listed(&ROOM)), false),
            Some(app_id("Qwen3-ASR-1.7B"))
        );
        // Without a writer for the new language the choice stays.
        assert_eq!(
            model_to_choose(&settings, Some(&listed(&["parakeet-ultra"])), false),
            None
        );
    }

    #[test]
    fn nothing_is_chosen_off_the_server_s_way_or_before_the_link_opens() {
        let settings = on_the_server(&["de"], "");
        assert_eq!(model_to_choose(&settings, None, false), None);
        let mut other_kind = settings.clone();
        other_kind.server_kind = ServerKind::Danywhere;
        assert_eq!(
            model_to_choose(&other_kind, Some(&listed(&ROOM)), false),
            None
        );
        let mut off = settings.clone();
        off.server_enabled = false;
        assert_eq!(model_to_choose(&off, Some(&listed(&ROOM)), false), None);
        // A server that writes none of the languages.
        let japanese = on_the_server(&["ja"], "");
        assert_eq!(
            model_to_choose(&japanese, Some(&listed(&["parakeet-ultra"])), false),
            None
        );
    }

    #[test]
    fn a_due_switch_replaces_a_local_model_with_files() {
        // 298 b, point 1: a tester of 0.9.7 with Whisper downloaded signs in;
        // the files here no longer keep the choice.
        let settings = due(&["de"], &app_id("whisper-large-v3-turbo"));
        assert_eq!(
            model_to_choose(&settings, Some(&listed(&ROOM)), true),
            Some(app_id("parakeet-ultra"))
        );
        let settings = due(&["ja"], &app_id("whisper-large-v3-turbo"));
        assert_eq!(
            model_to_choose(&settings, Some(&listed(&ROOM)), true),
            Some(app_id("Qwen3-ASR-1.7B"))
        );
        // Not due: the local model stays, as before.
        let settings = on_the_server(&["de"], &app_id("whisper-large-v3-turbo"));
        assert_eq!(model_to_choose(&settings, Some(&listed(&ROOM)), true), None);
    }

    #[test]
    fn a_due_switch_keeps_a_server_model_he_chose() {
        // Qwen, chosen by him for German and listed, stays also while due.
        let settings = due(&["de"], &app_id("Qwen3-ASR-1.7B"));
        assert_eq!(
            model_to_choose(&settings, Some(&listed(&ROOM)), false),
            None
        );
        assert_eq!(model_to_choose(&settings, Some(&listed(&ROOM)), true), None);
    }

    #[test]
    fn a_due_switch_waits_for_the_link_and_for_a_writer() {
        let settings = due(&["de"], &app_id("whisper-large-v3-turbo"));
        assert_eq!(model_to_choose(&settings, None, true), None);
        let mut off = settings.clone();
        off.server_enabled = false;
        assert_eq!(model_to_choose(&off, Some(&listed(&ROOM)), true), None);
        let japanese = due(&["ja"], &app_id("whisper-large-v3-turbo"));
        assert_eq!(
            model_to_choose(&japanese, Some(&listed(&["parakeet-ultra"])), true),
            None
        );
    }

    #[test]
    fn the_switch_settles_once_a_model_the_server_writes_is_chosen() {
        let map = listed(&ROOM);
        assert!(switch_settled(
            &due(&["de"], &app_id("parakeet-ultra")),
            Some(&map)
        ));
        assert!(switch_settled(
            &due(&["de"], &app_id("Qwen3-ASR-1.7B")),
            Some(&map)
        ));
        assert!(switch_settled(
            &due(&["ja"], &app_id("Qwen3-ASR-1.7B")),
            Some(&map)
        ));
        // A model the server doesn't write, a language it doesn't write
        // with the chosen model, nothing chosen, no link, no server.
        assert!(!switch_settled(
            &due(&["de"], &app_id("whisper-large-v3-turbo")),
            Some(&map)
        ));
        assert!(!switch_settled(
            &due(&["ja"], &app_id("parakeet-ultra")),
            Some(&map)
        ));
        assert!(!switch_settled(&due(&["de"], ""), Some(&map)));
        assert!(!switch_settled(
            &due(&["de"], &app_id("parakeet-ultra")),
            None
        ));
        let mut off = due(&["de"], &app_id("parakeet-ultra"));
        off.server_enabled = false;
        assert!(!switch_settled(&off, Some(&map)));
    }

    #[test]
    fn a_sign_in_makes_the_switch_due_and_a_choice_of_his_ends_it() {
        let mut settings = on_the_server(&["de"], &app_id("whisper-large-v3-turbo"));
        signed_in(&mut settings, &[]);
        assert!(settings.server_model_switch_due);
        settings.remove_models_on_server = true;
        chosen_by_person(&mut settings);
        assert!(!settings.server_model_switch_due);
        assert!(!settings.remove_models_on_server);
    }

    #[test]
    fn a_store_from_before_reads_with_the_switch_due() {
        // So an app of 0.9.7 that dictated here although it was signed in
        // moves over once, at its first link after the update.
        let mut stored = serde_json::to_value(on_the_server(&["de"], "")).unwrap();
        stored
            .as_object_mut()
            .unwrap()
            .remove("server_model_switch_due");
        let settings: AppSettings = serde_json::from_value(stored).unwrap();
        assert!(settings.server_model_switch_due);
        assert!(crate::settings::get_default_settings().server_model_switch_due);
    }

    /// A server whose map names Qwen after Parakeet Ultra in its default:
    /// for German and Japanese together, Qwen writes both.
    const BOTH: &str = r#"{
      "format": 1,
      "models": {
        "parakeet-ultra": {"catalog_id": "parakeet-ultra", "whole": true},
        "nemotron-3.5-asr-streaming-0.6b": {"catalog_id": "nemotron-3.5-asr-streaming-0.6b", "live": true},
        "qwen3-asr-1.7b": {"catalog_id": "Qwen3-ASR-1.7B", "whole": true, "takes_prompt": true}
      },
      "default": {"whole": ["parakeet-ultra", "qwen3-asr-1.7b"], "live": ["nemotron-3.5-asr-streaming-0.6b"]},
      "languages": {"ja": {"whole": ["qwen3-asr-1.7b"], "live": ["nemotron-3.5-asr-streaming-0.6b"]}}
    }"#;

    fn both_listed(names: &[&str]) -> SpeechModelMap {
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        SpeechModelMap::parse(BOTH.as_bytes())
            .expect("the map")
            .offered(&names)
    }

    /// The page Models' click on a model of the server's group, as the
    /// command `set_profile_value` carries it out.
    fn clicked(settings: &mut AppSettings, catalog_id: &str) {
        set_by_person(
            settings,
            &crate::profile_layers::Scope::Defaults,
            "selected_model",
            serde_json::Value::String(app_id(catalog_id)),
        )
        .expect("the page's choice is stored");
    }

    #[test]
    fn a_server_model_the_person_clicked_stays_although_a_language_is_missing() {
        // German and Japanese; the app would take Qwen, which writes both.
        let mut settings = on_the_server(&["de", "ja"], "");
        let map = both_listed(&ROOM);
        assert_eq!(
            model_to_choose(&settings, Some(&map), false),
            Some(app_id("Qwen3-ASR-1.7B"))
        );
        // The person clicks Parakeet Ultra in the server's group (no files
        // here, no Japanese); the link opens again, its offer the same.
        clicked(&mut settings, "parakeet-ultra");
        assert_eq!(settings.selected_model, app_id("parakeet-ultra"));
        assert_eq!(model_to_choose(&settings, Some(&map), false), None);
        // Its offer changes, Parakeet Ultra still in it.
        let changed = both_listed(&["parakeet-ultra", "qwen3-asr-1.7b"]);
        assert_eq!(model_to_choose(&settings, Some(&changed), false), None);
    }

    #[test]
    fn the_person_s_choice_goes_once_the_server_no_longer_offers_it() {
        let mut settings = on_the_server(&["de", "ja"], "");
        clicked(&mut settings, "parakeet-ultra");
        let without_parakeet = both_listed(&["qwen3-asr-1.7b", "nemotron-3.5-asr-streaming-0.6b"]);
        assert_eq!(
            model_to_choose(&settings, Some(&without_parakeet), false),
            Some(app_id("Qwen3-ASR-1.7B"))
        );
    }

    #[test]
    fn a_due_switch_still_replaces_a_model_the_person_chose_before_the_sign_in() {
        let mut settings = on_the_server(&["de", "ja"], "");
        clicked(&mut settings, "parakeet-ultra");
        signed_in(&mut settings, &[]);
        assert_eq!(
            model_to_choose(&settings, Some(&both_listed(&ROOM)), false),
            Some(app_id("Qwen3-ASR-1.7B"))
        );
    }

    #[test]
    fn a_choice_of_the_app_s_own_is_not_the_person_s() {
        // The app chose Parakeet Ultra by itself (`choose_now` writes
        // `selected_model` alone); then the languages became German and
        // Japanese: today's rule applies.
        let mut settings = on_the_server(&["de", "ja"], &app_id("parakeet-ultra"));
        settings.speech_models_chosen_by_person.insert(
            crate::profiles::DEFAULT_PROFILE_ID.to_string(),
            app_id("whisper-large-v3-turbo"),
        );
        assert_eq!(
            model_to_choose(&settings, Some(&both_listed(&ROOM)), false),
            Some(app_id("Qwen3-ASR-1.7B"))
        );
    }

    #[test]
    fn a_store_from_before_keeps_today_s_rule() {
        // Whether its choice was the person's isn't known.
        let mut stored =
            serde_json::to_value(on_the_server(&["de", "ja"], &app_id("parakeet-ultra"))).unwrap();
        stored
            .as_object_mut()
            .unwrap()
            .remove("speech_models_chosen_by_person");
        let settings: AppSettings = serde_json::from_value(stored).unwrap();
        assert!(settings.speech_models_chosen_by_person.is_empty());
        assert_eq!(
            model_to_choose(&settings, Some(&both_listed(&ROOM)), false),
            Some(app_id("Qwen3-ASR-1.7B"))
        );
    }

    #[test]
    fn the_tray_s_and_the_page_server_s_choice_is_the_person_s_too() {
        // They switch the model and then call `chosen_by_person`.
        let mut settings = on_the_server(&["de", "ja"], &app_id("parakeet-ultra"));
        chosen_by_person(&mut settings);
        assert_eq!(
            model_to_choose(&settings, Some(&both_listed(&ROOM)), false),
            None
        );
    }

    #[test]
    fn a_profile_s_choice_not_in_use_ends_no_due_switch() {
        let mut settings = due(&["de"], &app_id("whisper-large-v3-turbo"));
        let work =
            crate::profiles::profile_for_test(&settings, "profile_1795300000001", "Work", |_| {});
        settings.profiles.push(work);
        set_by_person(
            &mut settings,
            &crate::profile_layers::Scope::Profile {
                id: "profile_1795300000001".to_string(),
            },
            "selected_model",
            serde_json::Value::String(app_id("parakeet-ultra")),
        )
        .expect("the profile's choice is stored");
        assert!(settings.server_model_switch_due);
        assert_eq!(
            settings.speech_models_chosen_by_person.get(WORK),
            Some(&app_id("parakeet-ultra"))
        );
    }

    const WORK: &str = "profile_1795300000001";
    const HOME: &str = "profile_1795300000002";

    fn with_profiles(settings: &mut AppSettings, ids: &[(&str, &str)]) {
        for (id, name) in ids {
            let profile = crate::profiles::profile_for_test(settings, id, name, |_| {});
            settings.profiles.push(profile);
        }
    }

    fn set_in(settings: &mut AppSettings, id: &str, catalog_id: &str) {
        let scope = if id == crate::profiles::DEFAULT_PROFILE_ID {
            crate::profile_layers::Scope::Defaults
        } else {
            crate::profile_layers::Scope::Profile { id: id.to_string() }
        };
        let model = if catalog_id.is_empty() {
            String::new()
        } else {
            app_id(catalog_id)
        };
        set_by_person(
            settings,
            &scope,
            "selected_model",
            serde_json::Value::String(model),
        )
        .expect("the page's choice is stored");
    }

    #[test]
    fn a_choice_in_another_profile_leaves_the_one_in_use_the_person_s() {
        // The defaults are in use; the person clicks Parakeet Ultra there,
        // then Whisper for the profile Work, which isn't in use.
        let mut settings = on_the_server(&["de", "ja"], "");
        with_profiles(&mut settings, &[(WORK, "Work")]);
        clicked(&mut settings, "parakeet-ultra");
        set_in(&mut settings, WORK, "whisper-large-v3-turbo");
        assert_eq!(settings.selected_model, app_id("parakeet-ultra"));
        assert_eq!(
            model_to_choose(&settings, Some(&both_listed(&ROOM)), false),
            None
        );
    }

    #[test]
    fn each_profile_keeps_the_person_s_choice_when_it_comes_into_use() {
        let mut settings = on_the_server(&["de", "ja"], "");
        with_profiles(&mut settings, &[(WORK, "Work"), (HOME, "Home")]);
        set_in(&mut settings, WORK, "parakeet-ultra");
        set_in(&mut settings, HOME, "whisper-large-v3-turbo");
        crate::profiles::switch_to(&mut settings, WORK, false).expect("Work in use");
        assert_eq!(settings.selected_model, app_id("parakeet-ultra"));
        assert_eq!(
            model_to_choose(&settings, Some(&both_listed(&ROOM)), false),
            None
        );
    }

    #[test]
    fn a_profile_that_follows_the_defaults_asks_the_defaults_choice() {
        // Work holds no model of its own: the defaults' choice is in use.
        let mut settings = on_the_server(&["de", "ja"], "");
        with_profiles(&mut settings, &[(WORK, "Work")]);
        clicked(&mut settings, "parakeet-ultra");
        crate::profiles::switch_to(&mut settings, WORK, false).expect("Work in use");
        assert_eq!(settings.selected_model, app_id("parakeet-ultra"));
        assert_eq!(
            model_to_choose(&settings, Some(&both_listed(&ROOM)), false),
            None
        );
    }

    #[test]
    fn a_choice_emptied_is_no_longer_the_person_s() {
        // The person clicks Parakeet Ultra, then empties the choice; later
        // the app writes Parakeet Ultra by itself (`choose_now`).
        let mut settings = on_the_server(&["de", "ja"], "");
        clicked(&mut settings, "parakeet-ultra");
        set_in(&mut settings, crate::profiles::DEFAULT_PROFILE_ID, "");
        settings.selected_model = app_id("parakeet-ultra");
        assert_eq!(
            model_to_choose(&settings, Some(&both_listed(&ROOM)), false),
            Some(app_id("Qwen3-ASR-1.7B"))
        );
    }

    /// A speech model of this computer's that the server doesn't offer.
    const HERE: &str = "parakeet-tdt-0.6b-v3";

    /// The link to the server opens, with the files of [`HERE`] on this
    /// computer: what the app's `server_model_choice::choose_now` and
    /// `settle` do, the change stored as `settings::update` stores it.
    fn link_opens(settings: &mut AppSettings, map: &SpeechModelMap) -> Option<String> {
        let has_files = settings.selected_model == app_id(HERE);
        let chosen = model_to_choose(settings, Some(map), has_files);
        if let Some(model) = &chosen {
            settings.selected_model = model.clone();
            crate::profile_layers::route_flat(settings);
        }
        if switch_settled(settings, Some(map)) {
            settings.server_model_switch_due = false;
        }
        chosen
    }

    /// The model each layer dictates with: the defaults, Work, Home.
    fn models_of(settings: &AppSettings) -> [String; 3] {
        [crate::profiles::DEFAULT_PROFILE_ID, WORK, HOME].map(|id| {
            crate::profiles::values_of(settings, id)
                .expect("the layer")
                .selected_model
        })
    }

    /// A person who dictated on this computer with a model nobody noted as
    /// theirs, has the profiles Work and Home, and signed in; the server
    /// hasn't let them in yet.
    fn waiting_to_be_let_in() -> AppSettings {
        let mut settings = on_the_server(&["de"], &app_id(HERE));
        crate::profile_layers::route_flat(&mut settings);
        with_profiles(&mut settings, &[(WORK, "Work"), (HOME, "Home")]);
        signed_in(&mut settings, &[app_id(HERE)]);
        settings
    }

    /// As the settings file keeps it from one start to the next.
    fn restarted(settings: &AppSettings) -> AppSettings {
        serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap()
    }

    #[test]
    fn a_model_chosen_for_a_profile_not_in_use_stays_once_the_server_lets_the_person_in() {
        let mut settings = waiting_to_be_let_in();
        set_in(&mut settings, WORK, HERE);
        crate::profiles::switch_to(&mut settings, WORK, false).expect("Work in use");
        assert_eq!(link_opens(&mut settings, &listed(&ROOM)), None);
        assert_eq!(models_of(&settings)[1], app_id(HERE));
        // Nor at the next start.
        let mut settings = restarted(&settings);
        assert_eq!(link_opens(&mut settings, &listed(&ROOM)), None);
        assert_eq!(models_of(&settings)[1], app_id(HERE));
    }

    #[test]
    fn a_model_chosen_for_the_defaults_stays_though_a_profile_was_in_use() {
        // Work, in use, holds a model of its own, so the choice in the
        // defaults isn't the one in use.
        let mut settings = on_the_server(&["de"], &app_id(HERE));
        crate::profile_layers::route_flat(&mut settings);
        with_profiles(&mut settings, &[(WORK, "Work"), (HOME, "Home")]);
        set_in(&mut settings, WORK, HERE);
        crate::profiles::switch_to(&mut settings, WORK, false).expect("Work in use");
        signed_in(&mut settings, &[app_id(HERE)]);
        let defaults = crate::profiles::DEFAULT_PROFILE_ID;
        set_in(&mut settings, defaults, HERE);
        assert!(settings.server_model_switch_due);
        crate::profiles::switch_to(&mut settings, defaults, false).expect("the defaults in use");
        assert_eq!(link_opens(&mut settings, &listed(&ROOM)), None);
        assert_eq!(models_of(&settings)[0], app_id(HERE));
        let mut settings = restarted(&settings);
        assert_eq!(link_opens(&mut settings, &listed(&ROOM)), None);
        assert_eq!(models_of(&settings)[0], app_id(HERE));
    }

    #[test]
    fn a_model_chosen_for_the_profile_in_use_stays() {
        let mut settings = waiting_to_be_let_in();
        crate::profiles::switch_to(&mut settings, WORK, false).expect("Work in use");
        set_in(&mut settings, WORK, HERE);
        assert_eq!(link_opens(&mut settings, &listed(&ROOM)), None);
        assert_eq!(models_of(&settings)[1], app_id(HERE));
    }

    #[test]
    fn a_choice_in_the_defaults_stays_for_a_profile_that_follows_them() {
        let mut settings = waiting_to_be_let_in();
        crate::profiles::switch_to(&mut settings, WORK, false).expect("Work in use");
        set_in(&mut settings, crate::profiles::DEFAULT_PROFILE_ID, HERE);
        assert_eq!(link_opens(&mut settings, &listed(&ROOM)), None);
        assert_eq!(models_of(&settings), [HERE; 3].map(app_id));
    }

    #[test]
    fn who_chose_no_model_gets_the_server_s_beside_a_profile_with_a_choice() {
        let mut settings = waiting_to_be_let_in();
        set_in(&mut settings, WORK, HERE);
        assert_eq!(
            link_opens(&mut settings, &listed(&ROOM)),
            Some(app_id("parakeet-ultra"))
        );
        // The defaults and Home, which follows them, and not Work.
        assert_eq!(
            models_of(&settings),
            ["parakeet-ultra", HERE, "parakeet-ultra"].map(app_id)
        );
        assert!(!settings.server_model_switch_due);
        // Work comes into use, and the link opens again.
        crate::profiles::switch_to(&mut settings, WORK, false).expect("Work in use");
        assert_eq!(link_opens(&mut settings, &listed(&ROOM)), None);
        assert_eq!(models_of(&settings)[1], app_id(HERE));
    }

    #[test]
    fn a_kept_choice_leaves_the_switch_due_for_who_chose_none() {
        let mut settings = waiting_to_be_let_in();
        set_in(&mut settings, WORK, HERE);
        crate::profiles::switch_to(&mut settings, WORK, false).expect("Work in use");
        assert_eq!(link_opens(&mut settings, &listed(&ROOM)), None);
        crate::profiles::switch_to(&mut settings, HOME, false).expect("Home in use");
        assert_eq!(
            link_opens(&mut settings, &listed(&ROOM)),
            Some(app_id("parakeet-ultra"))
        );
        assert_eq!(
            models_of(&settings),
            ["parakeet-ultra", HERE, "parakeet-ultra"].map(app_id)
        );
    }

    #[test]
    fn a_model_of_this_computer_s_chosen_before_the_sign_in_gives_way() {
        // 298 b, point 1: the person signs in to dictate on the server.
        for id in [crate::profiles::DEFAULT_PROFILE_ID, WORK] {
            let mut settings = on_the_server(&["de"], &app_id(HERE));
            crate::profile_layers::route_flat(&mut settings);
            with_profiles(&mut settings, &[(WORK, "Work"), (HOME, "Home")]);
            set_in(&mut settings, id, HERE);
            crate::profiles::switch_to(&mut settings, id, false).expect("in use");
            signed_in(&mut settings, &[app_id(HERE)]);
            assert_eq!(
                link_opens(&mut settings, &listed(&ROOM)),
                Some(app_id("parakeet-ultra")),
                "{id}"
            );
        }
    }

    #[test]
    fn a_sign_in_forgets_nothing_but_whose_choice_a_model_here_was() {
        let mut settings = on_the_server(&["de"], "");
        settings.custom_words = vec!["Bethli".to_string()];
        crate::profile_layers::route_flat(&mut settings);
        for (id, name) in [(WORK, "Work"), (HOME, "Home")] {
            let profile = crate::profiles::profile_for_test(&settings, id, name, |values| {
                values.profile_words = vec!["Sayob".to_string()];
                values.post_process_mode = crate::settings::PostProcessMode::Never;
                values.audio_feedback = !values.audio_feedback;
            });
            settings.profiles.push(profile);
        }
        clicked(&mut settings, "Qwen3-ASR-1.7B");
        set_in(&mut settings, WORK, HERE);
        set_in(&mut settings, HOME, "parakeet-ultra");
        let mut expected = settings.clone();
        signed_in(&mut settings, &[app_id(HERE)]);
        expected.server_model_switch_due = true;
        expected.speech_models_chosen_by_person.remove(WORK);
        assert_eq!(expected.speech_models_chosen_by_person.len(), 2);
        // The profiles with their models, words, workflows and modes, and
        // every other setting.
        assert_eq!(
            serde_json::to_value(&settings).unwrap(),
            serde_json::to_value(&expected).unwrap()
        );
    }
}
