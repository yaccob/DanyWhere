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

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::model_choice::{self, only_here, stays_here};
use crate::profile_layers::{self, Scope};
use crate::profiles::{self, DEFAULT_PROFILE_ID};
use crate::server_post_process_choice::server_key;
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

/// A layer that holds a speech model itself: the defaults, or a profile
/// with a model of its own. A profile that follows the defaults' model is
/// none. What is in use is asked with its latest values, the flat ones, and
/// so with the languages of a profile in use that follows the defaults.
struct Layer {
    /// The key its note is kept under (`speech_models_chosen_by_person`).
    id: String,
    model: String,
    languages: Vec<String>,
}

impl Layer {
    /// The layer the speech model in use comes from.
    fn in_use(settings: &AppSettings) -> Self {
        Self {
            id: layer_in_use(settings).to_string(),
            model: settings.selected_model.clone(),
            languages: settings.spoken_languages.clone(),
        }
    }

    /// Every other layer, the defaults first.
    fn others(settings: &AppSettings) -> Vec<Self> {
        let in_use = layer_in_use(settings);
        let own = settings
            .profiles
            .iter()
            .filter(|profile| profile.own.contains(SPEECH_MODEL))
            .map(|profile| (profile.id.as_str(), profile.values.clone()));
        std::iter::once((DEFAULT_PROFILE_ID, profiles::default_values(settings)))
            .chain(own)
            .filter(|(id, _)| *id != in_use)
            .map(|(id, values)| Self {
                id: id.to_string(),
                model: values.selected_model,
                languages: values.spoken_languages,
            })
            .collect()
    }

    fn all(settings: &AppSettings) -> Vec<Self> {
        let mut layers = vec![Self::in_use(settings)];
        layers.extend(Self::others(settings));
        layers
    }

    /// The layers a switch still due is for: every one after a sign-in;
    /// where nobody has signed in (an access key), the one in use alone.
    fn to_switch(settings: &AppSettings) -> Vec<Self> {
        if !has_signed_in(settings) {
            return vec![Self::in_use(settings)];
        }
        Self::all(settings)
    }

    /// Whether its model is the one the person chose in it: noted so, or
    /// chosen for this computer, which only the person does and a sign-in
    /// alone takes back ([`signed_in`]).
    fn noted(&self, settings: &AppSettings) -> bool {
        if stays_here(&self.model) {
            return true;
        }
        let chosen = settings.speech_models_chosen_by_person.get(&self.id);
        !self.model.is_empty() && chosen == Some(&self.model)
    }

    /// Whether the server behind `map` lists its model as one that writes
    /// text.
    fn is_offered(&self, map: &SpeechModelMap) -> bool {
        crate::catalog::catalog_id(&self.model).is_some_and(|catalog_id| {
            map.models
                .iter()
                .any(|model| model.catalog_id == catalog_id && model.whole)
        })
    }

    /// Whether the server behind `map` writes every language of the layer's
    /// with its model: it lists the model as one that writes text, and each
    /// language's own entry names it or the catalog says it speaks the
    /// language.
    fn is_written(&self, map: &SpeechModelMap) -> bool {
        let Some(catalog_id) = crate::catalog::catalog_id(&self.model) else {
            return false;
        };
        self.is_offered(map)
            && self
                .languages
                .iter()
                .all(|language| can_write(map, catalog_id, language))
    }

    /// The model the server behind `map` writes the layer's languages with,
    /// by the id the app knows it under; none where it is the layer's
    /// already.
    fn written_by(&self, map: &SpeechModelMap) -> Option<String> {
        let pick = writer_for(&self.languages, map);
        let app_id = crate::catalog::app_model_id(pick.model.as_deref()?)?;
        (app_id != self.model).then(|| app_id.to_string())
    }

    fn scope(&self) -> Scope {
        match self.id.as_str() {
            DEFAULT_PROFILE_ID => Scope::Defaults,
            id => Scope::Profile { id: id.to_string() },
        }
    }

    /// Stores `model` as this layer's, with its note where it has one.
    fn put(&self, settings: &mut AppSettings, model: String) {
        let noted = settings.speech_models_chosen_by_person.get(&self.id) == Some(&self.model);
        let value = model.as_str().into();
        match profile_layers::set_value(settings, &self.scope(), SPEECH_MODEL, value) {
            Ok(()) if noted => note(settings, &self.id, &model),
            Ok(()) => {}
            Err(error) => log::warn!("{} stays on its speech model: {error}", self.id),
        }
    }
}

/// The serde name of the speech model among a layer's values.
const SPEECH_MODEL: &str = "selected_model";

/// The layer `selected_model` comes from now, by the key the note of the
/// person's choices (`speech_models_chosen_by_person`) keeps it under: the
/// profile in use where it holds a model of its own, else the defaults
/// (`profiles::DEFAULT_PROFILE_ID`), as `profile_layers::route_flat` sends
/// a change of it.
fn layer_in_use(settings: &AppSettings) -> &str {
    match profiles::active_profile(settings) {
        Some(profile) if profile.own.contains(SPEECH_MODEL) => profile.id.as_str(),
        _ => DEFAULT_PROFILE_ID,
    }
}

/// The key `scope` is noted under in `speech_models_chosen_by_person`.
fn layer_of(scope: &Scope) -> &str {
    match scope {
        Scope::Defaults => DEFAULT_PROFILE_ID,
        Scope::Profile { id } => id.as_str(),
    }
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
/// (`speech_models_chosen_by_person`, in the layer the model comes from)
/// stays as long as the server offers it, also where it lacks one of the
/// languages; a choice of the app's own, or one of a store from before that
/// note, doesn't.
///
/// A model chosen for this computer (`model_choice`) stays whatever became of
/// its files and whatever the server offers, and so does a file of the
/// person's own, unless a switch still due replaces it: no audio goes out
/// because something here is missing.
///
/// While the switch is due (`server_model_switch_due`: a sign-in was just
/// kept, or the first link after the update to 0.9.8), a model with files
/// here no longer keeps the choice: the person signed in to dictate on the
/// server (298 b, point 1). One noted as theirs does: [`signed_in`] forgot
/// the choices made before it, so the person made this one since.
pub fn model_to_choose(
    settings: &AppSettings,
    map: Option<&SpeechModelMap>,
    selected_has_files: bool,
) -> Option<String> {
    crate::sharplight_server::sharplight_in_use(settings)?;
    let map = map?;
    let layer = Layer::in_use(settings);
    if !layer.model.is_empty() {
        let noted = layer.noted(settings);
        if only_here(&layer.model) && (!settings.server_model_switch_due || noted) {
            return None;
        }
        if selected_has_files && (!settings.server_model_switch_due || noted) {
            return None;
        }
        if (noted && layer.is_offered(map)) || layer.is_written(map) {
            return None;
        }
    }
    layer.written_by(map)
}

/// While the switch is due, puts every layer but the one in use on the
/// server's model too, unless the person chose its model since the sign-in
/// or the server writes the layer's languages with it anyway: a profile
/// used for an application is never the one in use, so it can't wait for
/// that. The layer in use is [`model_to_choose`]'s, since its model has to
/// be loaded. Where nobody has signed in (an access key), none moves. The
/// layers moved, by their ids.
pub fn switch_others(settings: &mut AppSettings, map: Option<&SpeechModelMap>) -> Vec<String> {
    let in_use = crate::sharplight_server::sharplight_in_use(settings).is_some();
    let due = settings.server_model_switch_due && has_signed_in(settings);
    let Some(map) = map.filter(|_| in_use && due) else {
        return Vec::new();
    };
    let mut moved = Vec::new();
    for layer in Layer::others(settings) {
        if layer.noted(settings) || layer.is_written(map) {
            continue;
        }
        let Some(model) = layer.written_by(map) else {
            continue;
        };
        match profile_layers::set_value(settings, &layer.scope(), SPEECH_MODEL, model.into()) {
            Ok(()) => moved.push(layer.id),
            Err(error) => log::warn!("{} stays on its speech model: {error}", layer.id),
        }
    }
    for layer in &moved {
        settings.speech_models_chosen_by_person.remove(layer);
    }
    moved
}

/// Whether the switch the settings hold as due (`server_model_switch_due`)
/// has come about in every layer: a Sharplight server is in use, its link
/// is open (`map`), and each layer's model is one it writes the layer's
/// languages with or one the person chose since the sign-in.
pub fn switch_settled(settings: &AppSettings, map: Option<&SpeechModelMap>) -> bool {
    crate::sharplight_server::sharplight_in_use(settings).is_some()
        && map.is_some_and(|map| {
            Layer::to_switch(settings)
                .iter()
                .all(|layer| layer.noted(settings) || layer.is_written(map))
        })
}

/// Whether the person dictates with the server's model now: a Sharplight
/// server is in use, its link is open (`map`), and it writes every language
/// of the person's with the model in use.
pub fn dictates_on_server(settings: &AppSettings, map: Option<&SpeechModelMap>) -> bool {
    crate::sharplight_server::sharplight_in_use(settings).is_some()
        && map.is_some_and(|map| Layer::in_use(settings).is_written(map))
}

/// The person has signed in to a Sharplight server, whether it lets them in
/// yet or not: the next open link puts them on its model in every layer,
/// over a model with files here (`downloaded`: the ids of all of them), also
/// over one the person chose until now. The notes of those go, so that a
/// note is of a choice made since, which [`model_to_choose`] leaves alone.
/// So does the note of a server's model that by the catalog lacks a
/// language of its layer; one that speaks them all stays noted.
///
/// A model chosen for this computer until now (`model_choice`) loses that
/// place at the very first sign-in, by the user's 298 b: it puts the app on
/// the server, over what was chosen before it. **This is the one place that
/// takes it.** What the person chooses for this computer from then on stays,
/// also while they wait to be let in, once they are, and whichever server
/// they sign in to later; so does a file of the person's own, which runs
/// here alone ([`note_own_files`]).
///
/// Signing in to the server at `address` again (signed out, or the sign-in
/// ended) moves nothing: what the person chose since the first time stays,
/// and a switch still due stays due.
pub fn signed_in(settings: &mut AppSettings, address: &str, downloaded: &[String]) {
    let server = server_key(address);
    if !server.is_empty() && settings.signed_in_server == server {
        return;
    }
    let first_of_all = settings.signed_in_server.is_empty() && !server.is_empty();
    // Until the first switch has come about, what waits for it still does.
    let waits = settings.server_model_switch_due;
    if !server.is_empty() {
        settings.signed_in_server = server;
    }
    settings.server_model_switch_due = true;
    if first_of_all {
        take_places(settings);
    } else if !waits {
        note_own_files(settings);
    }
    let in_use = Layer::in_use(settings);
    let mut languages = vec![(in_use.id, in_use.languages)];
    languages.extend(settings.profiles.iter().map(|profile| {
        let spoken = profile.values.spoken_languages.clone();
        (profile.id.clone(), spoken)
    }));
    let defaults = profiles::default_values(settings).spoken_languages;
    languages.push((DEFAULT_PROFILE_ID.to_string(), defaults));
    let lacks_one = |layer: &str, model: &str| {
        let mut asked = languages.iter().filter(|(id, _)| id == layer);
        crate::catalog::catalog_id(model).is_some_and(|catalog_id| {
            asked.any(|(_, languages)| !languages.iter().all(|one| speaks(catalog_id, one)))
        })
    };
    settings
        .speech_models_chosen_by_person
        .retain(|layer, model| {
            (!first_of_all && only_here(model))
                || (!downloaded.contains(model) && !lacks_one(layer, model))
        });
}

/// Every file of the person's own that is chosen counts as their choice, as
/// it did when they took it: its id names no place, and it runs on this
/// computer alone (also in a store from before the notes).
fn note_own_files(settings: &mut AppSettings) {
    for layer in Layer::all(settings) {
        if only_here(&layer.model) {
            note(settings, &layer.id, &layer.model);
        }
    }
}

/// Every choice for this computer becomes one without a place, noted by
/// nobody ([`signed_in`]).
fn take_places(settings: &mut AppSettings) {
    settings
        .speech_models_chosen_by_person
        .retain(|_, model| !stays_here(model));
    for layer in Layer::all(settings) {
        if stays_here(&layer.model) {
            layer.put(settings, model_choice::model_of(&layer.model).to_string());
        }
    }
}

/// What [`AppSettings::signed_in_server`] holds once the person asked for
/// the server anew ([`asked_anew`]): somebody has signed in before, and the
/// next sign-in is to no server signed in to before. No host reads so.
const ASKED_ANEW: &str = "?";

/// The person asks for the server anew (`server_offer::seen`): the next
/// sign-in, to whichever server, moves every layer without a place as a
/// first one does. A choice for this computer stays: only the very first
/// sign-in takes that.
pub(crate) fn asked_anew(settings: &mut AppSettings) {
    if !settings.signed_in_server.is_empty() {
        settings.signed_in_server = ASKED_ANEW.to_string();
    }
}

/// Whether the person has signed in to a server they use still.
fn has_signed_in(settings: &AppSettings) -> bool {
    !["", ASKED_ANEW].contains(&settings.signed_in_server.as_str())
}

/// Notes the server at `address`, whose sign-in outlasts a change of all
/// settings ("Reset All Settings", "Restore Settings"), where they name none
/// now: the next sign-in isn't the very first one.
pub(crate) fn sign_in_outlasts(settings: &mut AppSettings, address: &str) {
    if !has_signed_in(settings) {
        settings.signed_in_server = server_key(address);
    }
}

/// At the app's start, where a sign-in to the server at `address` is kept:
/// notes it in a store from before that was noted. While the switch is
/// still due there, a profile's own model with files here (`downloaded`)
/// counts as the person's choice: that version moved only what was in use
/// and doesn't say who chose, so the sound stays on this computer. The
/// defaults move. Whether there was anything to note.
pub fn signed_in_before(settings: &mut AppSettings, address: &str, downloaded: &[String]) -> bool {
    let server = server_key(address);
    if !settings.signed_in_server.is_empty() || server.is_empty() {
        return false;
    }
    settings.signed_in_server = server;
    if settings.server_model_switch_due {
        let own = settings.profiles.iter().filter(|profile| {
            profile.own.contains(SPEECH_MODEL)
                && downloaded.contains(&profile.values.selected_model)
        });
        let own = own.map(|profile| (profile.id.clone(), profile.values.selected_model.clone()));
        settings
            .speech_models_chosen_by_person
            .extend(own.collect::<Vec<_>>());
    }
    true
}

/// Gives the speech models of a store from before a choice named its place
/// (`speech_model_places_known`) the place they run in today, once.
/// `runs_here`: the model's files are here and this computer runs them.
///
/// Where no dictation goes to a server today (`signed_in`: the app asks the
/// server with something), every model is this computer's, whoever chose it:
/// no server or key set up one day gets the sound unasked, and only the very
/// first sign-in moves it ([`signed_in`]). Where a sign-in waits to be let
/// in, one nobody is known to have chosen stays without a place, and moves
/// then. Where a server is in use, only its offer tells ([`places_by_offer`]).
/// Whether anything changed.
pub fn places_from_before(
    settings: &mut AppSettings,
    signed_in: bool,
    runs_here: &dyn Fn(&str) -> bool,
) -> bool {
    if settings.speech_model_places_known || goes_to_a_server(settings, signed_in) {
        return false;
    }
    // Only a Sharplight server's sign-in waits to be let in; an access key
    // for a DanyWhere server is there without one in use too.
    let moves_soon = signed_in
        && settings.server_model_switch_due
        && crate::sharplight_server::sharplight_in_use(settings).is_some();
    for layer in Layer::all(settings) {
        if (layer.noted(settings) || !moves_soon) && runs_here(&layer.model) {
            let here = model_choice::on_this_computer(&layer.model);
            layer.put(settings, here.clone());
            note(settings, &layer.id, &here);
        }
    }
    settings.speech_model_places_known = true;
    true
}

/// Whether dictations may go to a server today: a DanyWhere server is in
/// use, or a Sharplight server the app has something to ask with and once
/// was let in to since (no switch is due any more).
fn goes_to_a_server(settings: &AppSettings, signed_in: bool) -> bool {
    crate::speech_server::server_in_use(settings).is_some()
        || (crate::sharplight_server::sharplight_in_use(settings).is_some()
            && signed_in
            && !settings.server_model_switch_due)
}

/// The rest of [`places_from_before`], once the link to the server in use is
/// open: who dictates through the server stays there, and a model the server
/// doesn't `offer`, which this computer transcribes with today, is this
/// computer's from now on, also should the server offer it one day. Whether
/// anything changed.
pub fn places_by_offer(
    settings: &mut AppSettings,
    offers: &dyn Fn(&str) -> bool,
    runs_here: &dyn Fn(&str) -> bool,
) -> bool {
    if settings.speech_model_places_known {
        return false;
    }
    for layer in Layer::all(settings) {
        if !offers(&layer.model) && runs_here(&layer.model) {
            layer.put(settings, model_choice::on_this_computer(&layer.model));
        }
    }
    settings.speech_model_places_known = true;
    true
}

/// [`set_by_person`] of a choice as a list hands it, whose speech model gets
/// the place it was taken for (`model_choice::taken`).
pub fn taken_by_person(
    settings: &mut AppSettings,
    scope: &Scope,
    field: &str,
    value: serde_json::Value,
    offers: &dyn Fn(&str) -> bool,
    runs_here: &dyn Fn(&str) -> bool,
) -> Result<(), String> {
    let value = match value.as_str().filter(|_| field == SPEECH_MODEL) {
        Some(choice) => {
            let model = model_choice::model_of(choice);
            model_choice::taken(choice, offers(model), runs_here(model)).into()
        }
        None => value,
    };
    set_by_person(settings, scope, field, value)
}

/// The person set `field` of `scope` to `value` by hand (the command
/// `set_profile_value`, which the page Models writes its choice with). A
/// speech model set so is the person's choice in that layer
/// (`speech_models_chosen_by_person`), beside the choices of the other
/// layers; a choice emptied is none. Where it is the one in use now, it is
/// a choice as from the tray ([`chosen_by_person`]).
pub fn set_by_person(
    settings: &mut AppSettings,
    scope: &Scope,
    field: &str,
    value: serde_json::Value,
) -> Result<(), String> {
    let model = (field == SPEECH_MODEL)
        .then(|| value.as_str().map(str::to_string))
        .flatten();
    profile_layers::set_value(settings, scope, field, value)?;
    let Some(model) = model else {
        return Ok(());
    };
    let layer = layer_of(scope).to_string();
    if settings.selected_model == model && layer_in_use(settings) == layer {
        chosen_by_person(settings);
    } else {
        note(settings, &layer, &model);
        end_where_all_chose(settings);
    }
    Ok(())
}

/// Notes `model` as the person's choice in `layer`; an empty one is none.
fn note(settings: &mut AppSettings, layer: &str, model: &str) {
    let notes = &mut settings.speech_models_chosen_by_person;
    if model.is_empty() {
        notes.remove(layer);
    } else {
        notes.insert(layer.to_string(), model.to_string());
    }
}

/// The person chose the speech model in use (`selected_model`) themselves:
/// it is theirs in the layer it comes from, where a switch still due is
/// done with it. The other layers' stays due.
pub fn chosen_by_person(settings: &mut AppSettings) {
    let layer = Layer::in_use(settings);
    note(settings, &layer.id, &layer.model);
    end_where_all_chose(settings);
    // The offer's box deletes the models only for a switch to the server.
    settings.remove_models_on_server = false;
}

/// The person picked `choice`, the speech model in use, once more (in the
/// tray): where a switch still due would replace it, it is theirs from now
/// on, for the place `model_choice::taken` says.
pub fn confirmed_by_person(
    settings: &mut AppSettings,
    choice: &str,
    offered: bool,
    files_here: bool,
) {
    if settings.server_model_switch_due && settings.selected_model == choice {
        settings.selected_model = model_choice::taken(choice, offered, files_here);
        chosen_by_person(settings);
    }
}

/// Ends a switch still due where the person chose in every layer: no link
/// has to open for that, and an older version, which knows one switch for
/// all layers, leaves them alone too.
fn end_where_all_chose(settings: &mut AppSettings) {
    let all = Layer::to_switch(settings);
    if all.iter().all(|layer| layer.noted(settings)) {
        settings.server_model_switch_due = false;
    }
}

/// What the settings held before a model was put in use, for one that
/// doesn't load ([`put_back`]).
#[derive(Debug, Clone)]
pub struct Replaced {
    profile: String,
    layer: String,
    to: String,
    model: String,
    note: Option<String>,
    due: bool,
    remove: bool,
}

/// Puts `model` in use, chosen by the person (`by_person`) or by the app.
/// The note goes with the model in one change, so that no link that opens
/// while the model loads takes the choice for nobody's.
pub fn put_in_use(settings: &mut AppSettings, model: &str, by_person: bool) -> Replaced {
    let layer = layer_in_use(settings).to_string();
    let replaced = Replaced {
        profile: settings.active_profile_id.clone(),
        to: model.to_string(),
        model: std::mem::replace(&mut settings.selected_model, model.to_string()),
        note: settings.speech_models_chosen_by_person.get(&layer).cloned(),
        due: settings.server_model_switch_due,
        remove: settings.remove_models_on_server,
        layer,
    };
    if by_person {
        chosen_by_person(settings);
    } else {
        note(settings, &replaced.layer, "");
    }
    replaced
}

/// Puts back what [`put_in_use`] replaced, where nobody chose another model
/// or profile since. A choice that only runs here stays although it doesn't
/// load where the one before it may go to a server: the next dictation says
/// what is wrong instead of going there.
pub fn put_back(settings: &mut AppSettings, replaced: &Replaced) {
    let as_left = settings.active_profile_id == replaced.profile
        && layer_in_use(settings) == replaced.layer
        && settings.selected_model == replaced.to;
    let would_go_out = only_here(&replaced.to) && !only_here(&replaced.model);
    if !as_left || would_go_out {
        return;
    }
    settings.selected_model = replaced.model.clone();
    let before = replaced.note.as_deref().unwrap_or_default();
    note(settings, &replaced.layer, before);
    settings.server_model_switch_due |= replaced.due;
    settings.remove_models_on_server |= replaced.remove;
}

/// The person made the speech model of `scope` theirs without picking it
/// from the list: they held it as a profile's own, or gave the defaults a
/// profile's ("Change the Default Instead"). Both name a model for that
/// layer, so both are a choice.
pub(crate) fn kept_by_person(settings: &mut AppSettings, scope: &Scope, field: &str) {
    if field != SPEECH_MODEL {
        return;
    }
    let model = match scope {
        Scope::Defaults => Some(profiles::default_values(settings).selected_model),
        Scope::Profile { id } => {
            let mut all = settings.profiles.iter();
            let profile = all.find(|profile| profile.id == *id);
            profile.map(|profile| profile.values.selected_model.clone())
        }
    };
    note(settings, layer_of(scope), &model.unwrap_or_default());
}

/// Profile `copy` was made from `source`: a model of its own is the
/// person's choice in it where it is in `source`.
pub(crate) fn copied(settings: &mut AppSettings, source: &str, copy: &str) {
    let mut all = settings.profiles.iter();
    let own = all.any(|profile| profile.id == copy && profile.own.contains(SPEECH_MODEL));
    let chosen = settings.speech_models_chosen_by_person.get(source).cloned();
    if let Some(chosen) = chosen.filter(|_| own) {
        note(settings, copy, &chosen);
    }
}

/// Whether the person chose the speech model layer `id` dictates with, in
/// it or in the defaults it follows: what a profile's file says of it.
pub(crate) fn is_chosen(settings: &AppSettings, id: &str) -> bool {
    let mut all = settings.profiles.iter();
    let own = all.any(|profile| profile.id == id && profile.own.contains(SPEECH_MODEL));
    let layer = if own { id } else { DEFAULT_PROFILE_ID };
    profiles::values_of(settings, id).is_some_and(|values| {
        let model = values.selected_model;
        !model.is_empty() && settings.speech_models_chosen_by_person.get(layer) == Some(&model)
    })
}

/// The speech model `model` of a profile's file from before a choice named
/// its place, as the profile gets it: for this computer where it `runs_here`,
/// since the sound stays here where nobody can say, whoever dictated through
/// a server there; else `None`, and it stays as the file has it.
pub(crate) fn place_from_older_file(
    model: &str,
    runs_here: &dyn Fn(&str) -> bool,
) -> Option<String> {
    let runs = !model.is_empty() && runs_here(model);
    runs.then(|| model_choice::on_this_computer(model))
}

/// Profile `id` came from a file in which the person `chose` its speech
/// model. One the defaults here happen to have, and are about to lose,
/// becomes the profile's own.
pub(crate) fn imported(settings: &mut AppSettings, id: &str, chose: bool) {
    let due = settings.server_model_switch_due;
    let defaults_move = due && !is_chosen(settings, DEFAULT_PROFILE_ID);
    let mut all = settings.profiles.iter_mut();
    let Some(profile) = all.find(|profile| profile.id == id) else {
        return;
    };
    let follows = !profile.own.contains(SPEECH_MODEL);
    let model = profile.values.selected_model.clone();
    if !chose || model.is_empty() || (follows && !defaults_move) {
        return;
    }
    profile.own.insert(SPEECH_MODEL.to_string());
    note(settings, id, &model);
}

/// What a change that took a layer's speech model away needs for "Undo"
/// beside the model ([`crate::profile_layers::taken_back`]). A profile's
/// note stays when it loses its model, and is of it again once it is back.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct TakenChoice {
    /// The switch was due, so it is again for a model that comes back.
    pub due: bool,
    /// The person's choice in the defaults before the change, and the one
    /// the change left.
    pub defaults: Option<ReplacedNote>,
}

/// The person's choice in the defaults before a change and after it.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct ReplacedNote {
    pub before: Option<String>,
    pub after: Option<String>,
}

impl TakenChoice {
    /// Of the change from `before` to `after`.
    pub(crate) fn between(before: &AppSettings, after: &AppSettings) -> Self {
        let note = |settings: &AppSettings| {
            let notes = &settings.speech_models_chosen_by_person;
            notes.get(DEFAULT_PROFILE_ID).cloned()
        };
        let (was, is) = (note(before), note(after));
        Self {
            due: before.server_model_switch_due,
            defaults: (was != is).then_some(ReplacedNote {
                before: was,
                after: is,
            }),
        }
    }

    /// Its part in a profile, whose note stayed.
    pub(crate) fn of_profile(&self) -> Self {
        Self {
            defaults: None,
            ..self.clone()
        }
    }

    /// Takes it back in `settings`, where the speech model is back;
    /// `defaults`: also the defaults', or it never changed.
    pub(crate) fn take_back(&self, settings: &mut AppSettings, defaults: bool) {
        settings.server_model_switch_due |= self.due;
        let Some(replaced) = self.defaults.as_ref().filter(|_| defaults) else {
            return;
        };
        let now = settings
            .speech_models_chosen_by_person
            .get(DEFAULT_PROFILE_ID);
        if now == replaced.after.as_ref() {
            let before = replaced.before.as_deref().unwrap_or_default();
            note(settings, DEFAULT_PROFILE_ID, before);
        }
    }
}

/// The deleted profile `id` is back, and the switch was due when it went.
pub(crate) fn restored(settings: &mut AppSettings, id: &str, due: bool) {
    let mut all = settings.profiles.iter();
    let own = all.any(|profile| profile.id == id && profile.own.contains(SPEECH_MODEL));
    settings.server_model_switch_due |= due && own;
}

/// Speech model `from` is called `to` now, also in the notes of who chose
/// it. Whether one named it.
pub(crate) fn renamed(settings: &mut AppSettings, from: &str, to: &str) -> bool {
    let notes = settings.speech_models_chosen_by_person.values_mut();
    let mut changed = false;
    for model in notes.filter(|model| *model == from) {
        *model = to.to_string();
        changed = true;
    }
    changed
}

#[cfg(test)]
mod per_layer_tests;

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
    pub(super) const ROOM: [&str; 4] = [
        "parakeet-ultra",
        "nemotron-3.5-asr-streaming-0.6b",
        "gemma-4-12b",
        "qwen3-asr-1.7b",
    ];

    pub(super) fn listed(names: &[&str]) -> SpeechModelMap {
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        SpeechModelMap::parse(TODAY.as_bytes())
            .expect("the map")
            .offered(&names)
    }

    pub(super) fn languages(codes: &[&str]) -> Vec<String> {
        codes.iter().map(|code| code.to_string()).collect()
    }

    pub(super) fn app_id(catalog_id: &str) -> String {
        crate::catalog::app_model_id(catalog_id)
            .expect("a model of the catalog")
            .to_string()
    }

    /// Settings on the server's way: a Sharplight server in use, the
    /// languages `codes`, the model `selected`.
    pub(super) fn on_the_server(codes: &[&str], selected: &str) -> AppSettings {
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
        signed_in(&mut settings, "https://api.server.test", &[]);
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
        signed_in(&mut settings, "https://api.server.test", &[]);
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
        switch_others(settings, Some(map));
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
        signed_in(&mut settings, "https://api.server.test", &[app_id(HERE)]);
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
        signed_in(&mut settings, "https://api.server.test", &[app_id(HERE)]);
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
        // They moved with the link that left Work alone.
        assert_eq!(link_opens(&mut settings, &listed(&ROOM)), None);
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
            signed_in(&mut settings, "https://api.server.test", &[app_id(HERE)]);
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
        signed_in(&mut settings, "https://api.server.test", &[app_id(HERE)]);
        expected.signed_in_server = "api.server.test".to_string();
        expected.server_model_switch_due = true;
        expected.signed_in_server = server_key("https://api.server.test");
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
