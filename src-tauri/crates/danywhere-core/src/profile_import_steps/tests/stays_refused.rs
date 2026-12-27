//! What a person refused at the import stays out of the profile also when
//! the defaults change afterwards, or a change of theirs is undone: the
//! provider is the profile's own, so what it took from the defaults then
//! would go where the person didn't allow it.

use super::asked_for::{in_every_list, plain};
use super::sequences::{does, EARLIER};
use super::*;

const THEIRS: &str = "anthropic";

/// `settings` once its defaults say what `change` makes of them.
pub(super) fn with_defaults(
    mut settings: AppSettings,
    change: &dyn Fn(&mut ProfileValues),
) -> AppSettings {
    let mut defaults = crate::profiles::default_values(&settings);
    change(&mut defaults);
    settings.default_values = Some(defaults);
    crate::profile_layers::propagate(&mut settings);
    let _ = settle_layers(&mut settings, crate::settings::system_platform(), None);
    settings
}

/// `here` with the profile of `yaml` as `consent` allows it, and its id.
pub(super) fn with_import(
    yaml: &str,
    here: &AppSettings,
    consent: &ImportConsent,
) -> (AppSettings, String) {
    let app = FakeApp::with(here);
    let keep = KeyConflictChoice::Keep;
    let result = profile_transfer::import_stored(&app, yaml, None, keep, consent, 5).unwrap();
    (app.settings(), result.profile.unwrap().id)
}

/// What profile `id` sends to the provider its file names.
fn sent_to_theirs(settings: &AppSettings, id: &str) -> Vec<String> {
    let all = does(settings, id).into_iter();
    all.filter(|what| what.contains(&format!("sends {THEIRS}")))
        .collect()
}

#[test]
fn a_refused_check_of_the_names_stays_away_once_the_defaults_have_it_again() {
    let off = with_defaults(fresh(), &|defaults| {
        defaults.post_process_mode = PostProcessMode::Never;
        defaults.word_list_llm_check = false;
    });
    let yaml = plain(PostProcessMode::Never, |values| {
        values["word_list_llm_check"] = true.into();
        values["post_process_provider_id"] = THEIRS.into();
    });
    let all = shown(&yaml, &off).needs_consent;
    assert!(!all.steps.is_empty());
    for (consent, allowed) in [(ImportConsent::default(), false), (all, true)] {
        let (here, id) = with_import(&yaml, &off, &consent);
        assert_eq!(!sent_to_theirs(&here, &id).is_empty(), allowed);
        let on = with_defaults(here, &|defaults| defaults.word_list_llm_check = true);
        let sent = sent_to_theirs(&on, &id);
        assert_eq!(!sent.is_empty(), allowed, "{sent:?}");
    }
}

#[test]
fn refused_earlier_dictations_stay_here_once_the_defaults_send_theirs_again() {
    let none = with_defaults(fresh(), &|defaults| {
        defaults.post_process_mode = PostProcessMode::WithInstructionKey;
        ends_of(defaults).for_each(|end| end.send_context = false);
    });
    let yaml = plain(PostProcessMode::WithInstructionKey, |values| {
        in_every_list(values, "send_context", true.into());
        values["post_process_provider_id"] = THEIRS.into();
    });
    let all = shown(&yaml, &none).needs_consent;
    assert!(all.steps.contains(&EarlierDictations), "{all:?}");
    let earlier = |settings: &AppSettings, id: &str| {
        let sent = sent_to_theirs(settings, id).into_iter();
        sent.filter(|what| what.starts_with(EARLIER)).count() > 0
    };
    for (consent, allowed) in [(ImportConsent::default(), false), (all, true)] {
        let (here, id) = with_import(&yaml, &none, &consent);
        assert_eq!(earlier(&here, &id), allowed);
        let sending = with_defaults(here, &|defaults| {
            ends_of(defaults).for_each(|end| end.send_context = true);
        });
        assert_eq!(earlier(&sending, &id), allowed);
    }
}

/// The lists make the workflow of a profile that doesn't get its file's: an
/// end that didn't check there doesn't come to by the defaults either.
#[test]
fn a_check_taken_from_an_end_there_doesnt_come_with_the_defaults_later() {
    let off = with_defaults(fresh(), &|defaults| defaults.word_list_llm_check = false);
    let mut theirs = crate::end_keys::with_two_ends(crate::settings::get_default_settings());
    theirs.word_list_llm_check = true;
    crate::workflow::stored::check_names::testing::checking_at(&mut theirs, "default", &["plain"]);
    let french = |values: &mut ProfileValues| values.selected_language = "fr".to_string();
    let work = crate::profiles::profile_for_test(&theirs, "work", "Work", french);
    theirs.profiles.push(work);
    // One that followed the changed workflow there, and one that brings it
    // along though it can't run here.
    for (layer, hold_ms) in [("work", None), ("default", Some(5))] {
        let yaml = profile_transfer::build_export(&theirs, layer, "Theirs", None).unwrap();
        let mut file: Value = serde_saphyr::from_str(&yaml).unwrap();
        if let Some(ms) = hold_ms {
            file["profile"]["values"]["workflow"]["hold_ms"] = json!(ms);
        }
        let yaml = serde_saphyr::to_string(&file).unwrap();
        let consent = shown(&yaml, &off).needs_consent;
        let (here, id) = with_import(&yaml, &off, &consent);
        let checks = |settings: &AppSettings| {
            let values = crate::profiles::values_of(settings, &id).unwrap();
            let workflow = Workflow::from_json(of_layer(settings, &id).unwrap()).unwrap();
            let mut steps = workflow.exits.iter().flat_map(|exit| &exit.steps);
            let step = steps.any(|step| step.action == Action::CheckNames);
            (values.word_list_llm_check, step)
        };
        assert_eq!(checks(&here), (false, false), "{layer}");
        let on = with_defaults(here, &|defaults| defaults.word_list_llm_check = true);
        assert_eq!(checks(&on), (false, false), "{layer}");
    }
}
