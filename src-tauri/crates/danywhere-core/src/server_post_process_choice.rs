//! DanyWhere: the model a Sharplight server post-processes the dictations
//! with, chosen by the app itself once the server lets the person in (the
//! user's 253 a, 2026-12-11: Gemma 4 26B is the model of DanyWhere's server
//! for post-processing; sidecar
//! qa/2026-12-11_1644_auftrag-nachbearbeitung-ueber-den-server-ab-werk.md).
//!
//! As it comes, `server_post_processing` is off, and a tester on the
//! server's way was asked for free services or a subscription although the
//! server post-processes. The app asks [`apply`] whenever the link to the
//! server changes, as it does for the speech model (`server_model_choice`),
//! so the choice follows the unlock, a restart and a switch of the kind of
//! server to Sharplight, whatever is open.
//!
//! A choice of the person's is never overwritten: the setting is filled
//! only while it is off and was never set by the person
//! (`server_post_processing_chosen`), or names a model the server doesn't
//! offer (any more).

use crate::post_process_place::ServerPostProcessing;
use crate::server_protocol::PostProcessOffer;
use crate::settings::AppSettings;

/// The model of a server's own that DanyWhere post-processes with where the
/// server offers it (the user's 253 a): Gemma 4 26B A4B, by the alias of
/// DanyWhere's server. It followed his prompt in 19 of his 20 dictations,
/// Gemma 4 12B in 15 to 16, and took 3.7 s against 6.6 s (sidecar
/// qa/2026-12-11_1525_auftrag-gemma-4-26b-auf-den-enterprise-server.md).
pub const PREFERRED_MODEL: &str = "gemma-4-26b-a4b";

/// The model the server post-processes with as it comes: [`PREFERRED_MODEL`]
/// where `offer` names it, else the first model it offers, else none.
pub fn preferred_model(offer: &PostProcessOffer) -> Option<&str> {
    offer
        .models
        .iter()
        .find(|model| model.id == PREFERRED_MODEL)
        .or_else(|| offer.models.first())
        .map(|model| model.id.as_str())
}

/// What the person set `server_post_processing` to, by a click of theirs:
/// the value, and the note that it was theirs, so the app never fills it
/// again ([`apply`]).
pub fn set_by_person(settings: &mut AppSettings, value: ServerPostProcessing) {
    settings.server_post_processing = value;
    settings.server_post_processing_chosen = true;
}

/// Whether the person chose `server_post_processing` themselves for the
/// server the settings use now ([`set_by_person`]): a choice belongs to the
/// server it was made on, and [`follow_server`] forgets it once the
/// settings name another one.
pub fn chosen_by_person(settings: &AppSettings) -> bool {
    settings.server_post_processing_chosen
}

/// The server the settings use, as far as a choice for it goes: its kind
/// and its address, written the same however it was typed.
fn server_of(settings: &AppSettings) -> (crate::sharplight_server::ServerKind, String) {
    let address = match settings.server_kind {
        crate::sharplight_server::ServerKind::Sharplight => &settings.sharplight_address,
        crate::sharplight_server::ServerKind::Danywhere => &settings.server_address,
    };
    (
        settings.server_kind,
        address.trim().trim_end_matches('/').to_lowercase(),
    )
}

/// After a change of the settings from `before` to `after`: where the
/// change names another server (another kind, another address: a sign-in
/// to another server), the person's choice for the old one no longer
/// counts there ([`chosen_by_person`]), and the app may fill the setting
/// again for the new one ([`model_to_choose`]). A choice made in the same
/// change is the new server's and stays. The switch "Use Server", a key or
/// a sign-in to the same server keep it. Called by every change of the
/// settings (`settings::update`), so a settings file loses nothing that
/// wasn't changed.
pub fn follow_server(before: &AppSettings, after: &mut AppSettings) {
    let chosen_now = after.server_post_processing_chosen && !before.server_post_processing_chosen;
    if server_of(before) != server_of(after) && !chosen_now {
        after.server_post_processing_chosen = false;
    }
}

/// The model the app chooses for post-processing now, by its id in the
/// server's offer, or `None` to leave the setting as it is. Only while the
/// settings use a Sharplight server (`sharplight_in_use`) and its link is
/// open (`offer`: what it offers now), and only where the setting can be
/// filled: it is off and was never set by the person, or it names a model
/// the server doesn't offer. Handing on to the profile's provider was the
/// person's choice and stays.
pub fn model_to_choose(settings: &AppSettings, offer: Option<&PostProcessOffer>) -> Option<String> {
    crate::sharplight_server::sharplight_in_use(settings)?;
    let offer = offer?;
    let fillable = match &settings.server_post_processing {
        ServerPostProcessing::Off => !chosen_by_person(settings),
        ServerPostProcessing::Model { id } => !offer.models.iter().any(|model| &model.id == id),
        ServerPostProcessing::Forward => false,
    };
    if !fillable {
        return None;
    }
    preferred_model(offer).map(str::to_string)
}

/// Chooses the model [`model_to_choose`] names, in `settings`: the setting
/// names it, and where it was off, the defaults become usable as a finished
/// setup makes them (`post_process_setup::make_usable`: the factory prompt
/// active where none is, "On Request" where they never post-processed), so
/// the same dictations are post-processed as after a setup on the page
/// "Improve your texts". `Ok(Some(id))` with the model chosen, `Ok(None)`
/// where the setting stays.
pub fn apply(
    settings: &mut AppSettings,
    offer: Option<&PostProcessOffer>,
) -> Result<Option<String>, String> {
    let Some(id) = model_to_choose(settings, offer) else {
        return Ok(None);
    };
    let mut next = settings.clone();
    if next.server_post_processing == ServerPostProcessing::Off {
        crate::post_process_setup::make_usable(&mut next)?;
    }
    next.server_post_processing = ServerPostProcessing::Model { id: id.clone() };
    *settings = next;
    Ok(Some(id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::post_process_setup::with_defaults;
    use crate::server_protocol::OfferedLlm;
    use crate::settings::PostProcessMode;
    use crate::sharplight_server::ServerKind;

    /// DanyWhere's server as it offers its chat models on 2026-12-11.
    const TODAY: [&str; 2] = ["gemma-4-12b", "gemma-4-26b-a4b"];

    fn offering(ids: &[&str]) -> PostProcessOffer {
        PostProcessOffer {
            models: ids
                .iter()
                .map(|id| OfferedLlm { id: id.to_string() })
                .collect(),
            ..PostProcessOffer::default()
        }
    }

    /// Settings on the server's way: a Sharplight server in use, the
    /// setting `server_post_processing` as it comes.
    fn on_the_server() -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.server_kind = ServerKind::Sharplight;
        settings.server_enabled = true;
        settings.sharplight_address = "https://api.danywhere.net/v1".to_string();
        settings
    }

    fn model(id: &str) -> ServerPostProcessing {
        ServerPostProcessing::Model { id: id.to_string() }
    }

    /// The defaults' active prompts, by their ids.
    fn active_prompts(settings: &AppSettings) -> Vec<String> {
        crate::prompt_library::requested(&with_defaults(settings))
            .iter()
            .map(|prompt| prompt.id.clone())
            .collect()
    }

    #[test]
    fn gemma_26b_is_preferred_where_the_server_offers_it() {
        assert_eq!(preferred_model(&offering(&TODAY)), Some(PREFERRED_MODEL));
        assert_eq!(
            preferred_model(&offering(&["gemma-4-26b-a4b", "gemma-4-12b"])),
            Some(PREFERRED_MODEL)
        );
    }

    #[test]
    fn else_the_first_model_the_server_offers() {
        assert_eq!(
            preferred_model(&offering(&["gemma-4-12b", "another"])),
            Some("gemma-4-12b")
        );
        assert_eq!(preferred_model(&offering(&[])), None);
    }

    #[test]
    fn a_setting_never_set_is_filled_with_gemma_26b() {
        let settings = on_the_server();
        assert_eq!(settings.server_post_processing, ServerPostProcessing::Off);
        assert_eq!(
            model_to_choose(&settings, Some(&offering(&TODAY))).as_deref(),
            Some(PREFERRED_MODEL)
        );
        assert_eq!(
            model_to_choose(&settings, Some(&offering(&["gemma-4-12b"]))).as_deref(),
            Some("gemma-4-12b")
        );
    }

    #[test]
    fn applying_it_sets_the_model() {
        let mut settings = on_the_server();
        let chosen = apply(&mut settings, Some(&offering(&TODAY))).expect("applies");
        assert_eq!(chosen.as_deref(), Some(PREFERRED_MODEL));
        assert_eq!(settings.server_post_processing, model(PREFERRED_MODEL));
        // Not the person's choice: a model gone later is replaced again.
        assert!(!settings.server_post_processing_chosen);
        assert_eq!(apply(&mut settings, Some(&offering(&TODAY))), Ok(None));
    }

    #[test]
    fn the_same_dictations_post_process_as_after_a_setup_on_the_page() {
        // As it comes no prompt is active, and a dictation that asks for
        // post-processing would fail for want of one.
        let mut settings = on_the_server();
        assert!(active_prompts(&settings).is_empty());
        let mut set_up = settings.clone();
        crate::post_process_setup::make_usable(&mut set_up).expect("usable");

        apply(&mut settings, Some(&offering(&TODAY))).expect("applies");
        let layer = with_defaults(&settings);
        assert_eq!(active_prompts(&settings), active_prompts(&set_up));
        assert!(!active_prompts(&settings).is_empty());
        assert_eq!(
            layer.post_process_mode,
            with_defaults(&set_up).post_process_mode
        );
        // "On Request": a dictation that asks post-processes, another one
        // doesn't, as after a setup.
        assert!(layer.post_process_mode.post_processes(true));
        assert!(!layer.post_process_mode.post_processes(false));
    }

    #[test]
    fn defaults_that_never_post_processed_do_on_request_as_after_a_setup() {
        let mut settings = on_the_server();
        crate::profile_layers::set_value(
            &mut settings,
            &crate::profile_layers::Scope::Defaults,
            "post_process_mode",
            serde_json::to_value(PostProcessMode::Never).unwrap(),
        )
        .unwrap();
        apply(&mut settings, Some(&offering(&TODAY))).expect("applies");
        assert_eq!(
            with_defaults(&settings).post_process_mode,
            PostProcessMode::WithInstructionKey
        );
    }

    #[test]
    fn off_set_by_the_person_stays_off() {
        let mut settings = on_the_server();
        set_by_person(&mut settings, ServerPostProcessing::Off);
        assert!(settings.server_post_processing_chosen);
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
        let before = serde_json::to_value(&settings).unwrap();
        assert_eq!(apply(&mut settings, Some(&offering(&TODAY))), Ok(None));
        assert_eq!(serde_json::to_value(&settings).unwrap(), before);
    }

    #[test]
    fn a_model_the_server_offers_stays_whoever_chose_it() {
        let mut settings = on_the_server();
        set_by_person(&mut settings, model("gemma-4-12b"));
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
        // Also one the app chose once.
        settings.server_post_processing_chosen = false;
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
    }

    #[test]
    fn a_model_the_server_no_longer_offers_is_replaced() {
        let mut settings = on_the_server();
        set_by_person(&mut settings, model("gemma-3-27b"));
        assert_eq!(
            model_to_choose(&settings, Some(&offering(&TODAY))).as_deref(),
            Some(PREFERRED_MODEL)
        );
        // Only the model: the prompts stay as the person left them.
        let prompts = active_prompts(&settings);
        apply(&mut settings, Some(&offering(&TODAY))).expect("applies");
        assert_eq!(settings.server_post_processing, model(PREFERRED_MODEL));
        assert_eq!(active_prompts(&settings), prompts);
    }

    #[test]
    fn handing_on_stays() {
        let mut settings = on_the_server();
        set_by_person(&mut settings, ServerPostProcessing::Forward);
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
    }

    #[test]
    fn nothing_without_an_open_link_or_a_model_on_offer() {
        let settings = on_the_server();
        assert_eq!(model_to_choose(&settings, None), None);
        assert_eq!(model_to_choose(&settings, Some(&offering(&[]))), None);
        // A model gone while the link is down stays until it is open again.
        let mut gone = on_the_server();
        gone.server_post_processing = model("gemma-3-27b");
        assert_eq!(model_to_choose(&gone, None), None);
    }

    #[test]
    fn nothing_without_a_sharplight_server_in_use() {
        let mut danywhere = on_the_server();
        danywhere.server_kind = ServerKind::Danywhere;
        assert_eq!(model_to_choose(&danywhere, Some(&offering(&TODAY))), None);
        let mut switched_off = on_the_server();
        switched_off.server_enabled = false;
        assert_eq!(
            model_to_choose(&switched_off, Some(&offering(&TODAY))),
            None
        );
    }

    #[test]
    fn switching_the_kind_to_sharplight_fills_it() {
        let mut settings = on_the_server();
        settings.server_kind = ServerKind::Danywhere;
        assert_eq!(apply(&mut settings, Some(&offering(&TODAY))), Ok(None));
        settings.server_kind = ServerKind::Sharplight;
        assert_eq!(
            apply(&mut settings, Some(&offering(&TODAY))),
            Ok(Some(PREFERRED_MODEL.to_string()))
        );
    }

    #[test]
    fn the_setting_reads_without_the_note_as_never_set() {
        let mut stored = serde_json::to_value(on_the_server()).unwrap();
        stored
            .as_object_mut()
            .unwrap()
            .remove("server_post_processing_chosen");
        let settings: AppSettings = serde_json::from_value(stored).unwrap();
        assert!(!settings.server_post_processing_chosen);
    }

    // ---- A choice belongs to the server it was made on -----------------------

    use crate::settings::testing::MemoryFile;

    fn chosen(file: &MemoryFile) -> bool {
        crate::settings::load(file).server_post_processing_chosen
    }

    /// A file on the service whose person turned post-processing on the
    /// server off by a click.
    fn turned_off_by_the_person() -> MemoryFile {
        let file = MemoryFile::default();
        crate::settings::update(&file, |settings| {
            *settings = on_the_server();
            set_by_person(settings, ServerPostProcessing::Off);
            Ok(())
        })
        .expect("stored");
        file
    }

    #[test]
    fn a_choice_stays_while_the_server_does() {
        let file = turned_off_by_the_person();
        for change in [
            (|s: &mut AppSettings| s.server_enabled = false) as fn(&mut AppSettings),
            |s| s.server_enabled = true,
            |s| s.word_list_llm_check = true,
            |s| s.sharplight_address = " https://api.danywhere.net/v1/ ".to_string(),
        ] {
            crate::settings::update(&file, |settings| {
                change(settings);
                Ok(())
            })
            .expect("stored");
            assert!(chosen(&file));
        }
        let settings = crate::settings::load(&file);
        assert_eq!(model_to_choose(&settings, Some(&offering(&TODAY))), None);
    }

    #[test]
    fn signed_in_to_another_server_the_old_choice_no_longer_counts() {
        for (name, change) in [
            (
                "another Sharplight server",
                (|s: &mut AppSettings| {
                    s.sharplight_address = "https://sharplight.example/v1".to_string()
                }) as fn(&mut AppSettings),
            ),
            ("a DanyWhere server instead", |s| {
                s.server_kind = ServerKind::Danywhere;
                s.server_address = "wss://server.example:8443".to_string();
            }),
        ] {
            let file = turned_off_by_the_person();
            crate::settings::update(&file, |settings| {
                change(settings);
                Ok(())
            })
            .expect("stored");
            assert!(!chosen(&file), "{name}");
        }
        // On the other Sharplight server the app fills the model in.
        let file = turned_off_by_the_person();
        crate::settings::update(&file, |settings| {
            settings.sharplight_address = "https://sharplight.example/v1".to_string();
            Ok(())
        })
        .expect("stored");
        let settings = crate::settings::load(&file);
        assert_eq!(
            model_to_choose(&settings, Some(&offering(&TODAY))).as_deref(),
            Some(PREFERRED_MODEL)
        );
    }

    #[test]
    fn a_choice_made_with_the_change_of_server_is_the_new_servers() {
        // Never chosen before: the choice that comes with the new address
        // is the new server's.
        let file = MemoryFile::default();
        crate::settings::update(&file, |settings| {
            *settings = on_the_server();
            Ok(())
        })
        .expect("stored");
        crate::settings::update(&file, |settings| {
            settings.sharplight_address = "https://sharplight.example/v1".to_string();
            set_by_person(settings, ServerPostProcessing::Off);
            Ok(())
        })
        .expect("stored");
        assert!(chosen(&file));
    }

    #[test]
    fn a_stored_choice_is_kept_as_it_was() {
        let mut stored = on_the_server();
        set_by_person(&mut stored, ServerPostProcessing::Off);
        let file = MemoryFile::holding(serde_json::to_value(&stored).expect("json"));
        assert!(chosen(&file));
        assert_eq!(
            model_to_choose(&crate::settings::load(&file), Some(&offering(&TODAY))),
            None
        );
    }
}
