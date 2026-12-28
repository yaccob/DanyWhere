//! DanyWhere: the one-time offer to dictate on DanyWhere's server, for an
//! installation from before it (the user's 298 b, points 2 and 4): at the
//! first start of a version with it, a person who finished the onboarding
//! and doesn't dictate on a server yet sees one screen with "Sign in with
//! Google" and "Later", and never again by itself ([`due`], [`seen`]).
//! The screen may offer to delete the speech models downloaded here, which
//! the server makes unneeded; they go only once the person dictates with the
//! server's model (`server_model_choice::switch_settled`), so a sign-in the
//! server doesn't let in yet leaves them in place ([`removable`]).

use crate::server_dictation::ServerCredential;
use crate::settings::AppSettings;
use crate::speech_here::SpeechHere;

/// A speech model with files here, as the model list knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Downloaded {
    /// The id the app knows it under.
    pub id: String,
    /// Placed here by the person, not downloaded by the app.
    pub custom: bool,
}

/// Whether the offer is due at this start: the onboarding is done, the
/// offer wasn't shown yet (`server_offer_seen`, unset only in a store from
/// before it), and the person doesn't dictate on a server: neither a
/// DanyWhere server in use nor a Sharplight server chosen that the app
/// signed in to or holds a key for (`credential`, as the link asks it).
/// On a computer that runs no speech models (`here`, the user's 172 a) the
/// offer, which then says why, is due once more although the first one was
/// shown (`server_only_offer_seen`).
pub fn due(settings: &AppSettings, credential: ServerCredential, here: SpeechHere) -> bool {
    let signed_in = settings.server_kind == crate::sharplight_server::ServerKind::Sharplight
        && !matches!(credential, ServerCredential::Nothing);
    let shown = if here.runs_here() {
        settings.server_offer_seen
    } else {
        settings.server_only_offer_seen
    };
    settings.onboarding_completed
        && !shown
        && !signed_in
        && crate::speech_server::server_in_use(settings).is_none()
}

/// The offer was shown: never again by itself. A sign-in from it is a wish
/// for the server, so it counts as the first one there and moves every layer
/// but those chosen for this computer (`server_model_choice::asked_anew`).
pub fn seen(settings: &mut AppSettings) {
    settings.server_offer_seen = true;
    settings.server_only_offer_seen = true;
    crate::server_model_choice::asked_anew(settings);
}

/// The models the offer's box deletes, in the model list's order: those
/// downloaded by the app, apart from a model a profile chose as its own or a
/// step of a workflow names (`of_steps`, `step_models::of_every_layer`) and, with
/// `keep_defaults`, the defaults' model. On the offer the defaults'
/// model counts (the switch replaces it); when they are deleted, after the
/// switch, the defaults' model is the one dictated with and stays. So a model
/// some layer chose for this computer (`model_choice`) is never deleted.
pub fn removable(
    settings: &AppSettings,
    downloaded: &[Downloaded],
    of_steps: &[String],
    keep_defaults: bool,
) -> Vec<String> {
    use crate::profiles::{values_of, DEFAULT_PROFILE_ID};
    let mut kept: Vec<String> = settings
        .profiles
        .iter()
        .filter(|profile| {
            profile.id != DEFAULT_PROFILE_ID && profile.own.contains("selected_model")
        })
        .filter_map(|profile| values_of(settings, &profile.id))
        .map(|values| values.selected_model)
        .chain(of_steps.iter().cloned())
        .collect();
    if keep_defaults {
        if let Some(defaults) = values_of(settings, DEFAULT_PROFILE_ID) {
            kept.push(defaults.selected_model);
        }
    }
    downloaded
        .iter()
        .filter(|model| {
            let chosen = |choice: &String| crate::model_choice::model_of(choice) == model.id;
            !model.custom && !kept.iter().any(chosen)
        })
        .map(|model| model.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::{Profile, ProfileValues};
    use crate::sharplight_server::ServerKind;

    const WHISPER: &str = "whisper-large-v3-turbo";
    const PARAKEET: &str = "parakeet-tdt-0.6b-v3";
    const NEMOTRON: &str = "nemotron-3.5-asr-streaming-0.6b";

    /// A store of 0.9.7 read by this version: the onboarding done, the
    /// offer not shown, Whisper chosen, no server.
    fn returning() -> AppSettings {
        let mut settings = crate::settings::get_default_settings();
        settings.onboarding_completed = true;
        settings.server_offer_seen = false;
        settings.selected_model = WHISPER.to_string();
        settings
    }

    fn downloaded(ids: &[(&str, bool)]) -> Vec<Downloaded> {
        ids.iter()
            .map(|(id, custom)| Downloaded {
                id: id.to_string(),
                custom: *custom,
            })
            .collect()
    }

    #[test]
    fn a_returning_installation_without_a_server_gets_the_offer() {
        assert!(due(
            &returning(),
            ServerCredential::Nothing,
            SpeechHere::Yes
        ));
        // The factory's kind with an access key nobody uses, or a Sharplight
        // server chosen without a sign-in: not on a server either.
        let mut sharplight = returning();
        sharplight.server_kind = ServerKind::Sharplight;
        assert!(due(&sharplight, ServerCredential::Nothing, SpeechHere::Yes));
    }

    #[test]
    fn the_offer_skips_the_onboarding_a_shown_offer_and_a_server_in_use() {
        let mut fresh = returning();
        fresh.onboarding_completed = false;
        assert!(!due(&fresh, ServerCredential::Nothing, SpeechHere::Yes));
        let mut shown = returning();
        seen(&mut shown);
        assert!(shown.server_offer_seen);
        assert!(!due(&shown, ServerCredential::Nothing, SpeechHere::Yes));
        for credential in [
            ServerCredential::SignedIn,
            ServerCredential::NotUnlocked,
            ServerCredential::PastedKey,
        ] {
            let mut signed_in = returning();
            signed_in.server_kind = ServerKind::Sharplight;
            assert!(
                !due(&signed_in, credential, SpeechHere::Yes),
                "{credential:?}"
            );
            // Switched off, the sign-in is still his: no offer to sign in.
            signed_in.server_enabled = false;
            assert!(
                !due(&signed_in, credential, SpeechHere::Yes),
                "{credential:?} off"
            );
        }
        let mut own_server = returning();
        own_server.server_kind = ServerKind::Danywhere;
        own_server.server_address = "wss://example.org:8443".to_string();
        assert!(!due(
            &own_server,
            ServerCredential::AccessKey,
            SpeechHere::Yes
        ));
    }

    #[test]
    fn a_store_from_before_reads_as_not_shown_and_a_new_one_as_shown() {
        let mut stored = serde_json::to_value(returning()).unwrap();
        stored.as_object_mut().unwrap().remove("server_offer_seen");
        let settings: AppSettings = serde_json::from_value(stored).unwrap();
        assert!(!settings.server_offer_seen);
        // A new installation sees the server's way in its onboarding.
        assert!(crate::settings::get_default_settings().server_offer_seen);
    }

    /// 172 a: a computer that runs no speech models sees the offer once
    /// more, saying why, although it saw the first one.
    #[test]
    fn a_computer_without_speech_models_gets_the_offer_once_more() {
        for here in [SpeechHere::IntelMac, SpeechHere::WithoutAvx2] {
            let mut later = returning();
            seen(&mut later);
            later.server_only_offer_seen = false;
            assert!(due(&later, ServerCredential::Nothing, here), "{here:?}");
            // Where speech models run, the first offer stays the only one.
            assert!(!due(&later, ServerCredential::Nothing, SpeechHere::Yes));
            seen(&mut later);
            assert!(later.server_only_offer_seen, "{here:?}");
            assert!(!due(&later, ServerCredential::Nothing, here), "{here:?}");
        }
    }

    #[test]
    fn the_second_offer_skips_a_server_in_use_and_the_onboarding() {
        let mut signed_in = returning();
        signed_in.server_kind = ServerKind::Sharplight;
        assert!(!due(
            &signed_in,
            ServerCredential::SignedIn,
            SpeechHere::IntelMac
        ));
        let mut fresh = returning();
        fresh.onboarding_completed = false;
        assert!(!due(
            &fresh,
            ServerCredential::Nothing,
            SpeechHere::WithoutAvx2
        ));
    }

    #[test]
    fn a_store_from_before_owes_the_second_offer_and_a_new_one_doesnt() {
        let mut stored = serde_json::to_value(returning()).unwrap();
        stored
            .as_object_mut()
            .unwrap()
            .remove("server_only_offer_seen");
        let settings: AppSettings = serde_json::from_value(stored).unwrap();
        assert!(!settings.server_only_offer_seen);
        // A new installation's onboarding goes the server's way there.
        let new = crate::settings::get_default_settings();
        assert!(new.server_only_offer_seen);
        let mut done = new;
        done.onboarding_completed = true;
        assert!(!due(&done, ServerCredential::Nothing, SpeechHere::IntelMac));
    }

    #[test]
    fn the_box_counts_the_app_s_downloads_but_no_model_a_profile_chose() {
        let mut settings = returning();
        let mut values = ProfileValues::from_settings(&settings);
        values.selected_model = PARAKEET.to_string();
        let mut work = Profile::new("profile_1795300000001", "Work", values);
        work.own.insert("selected_model".to_string());
        settings.profiles.push(work);
        let here = downloaded(&[
            (WHISPER, false),
            (PARAKEET, false),
            (NEMOTRON, false),
            ("my-own-model", true),
        ]);
        // On the offer the defaults' Whisper counts: the switch replaces it.
        assert_eq!(
            removable(&settings, &here, &[], false),
            vec![WHISPER.to_string(), NEMOTRON.to_string()]
        );
        // After the switch the defaults' model is the one dictated with.
        settings.selected_model = "parakeet-ultra".to_string();
        assert_eq!(
            removable(
                &settings,
                &downloaded(&[("parakeet-ultra", false), (WHISPER, false)]),
                &[],
                true
            ),
            vec![WHISPER.to_string()]
        );
    }
}
