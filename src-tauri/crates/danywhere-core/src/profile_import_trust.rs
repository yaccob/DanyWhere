//! DanyWhere: what an imported profile takes from its file and what it
//! takes from this computer.
//!
//! A profile file describes how dictations are handled; it does not decide
//! which programs run here or where text and API keys are sent:
//!
//! - **The providers** and their addresses are the ones set up here. Only
//!   the custom provider's address can come from the file, and only when
//!   the user allowed exactly that address ([`ImportConsent`]); it then
//!   starts without the key stored here for the address set up here.
//! - **The API keys** are the ones stored here. A file's key travels
//!   encrypted and is added by `profile_transfer` once its password is
//!   given; keys among the file's values are ignored.
//! - **The program of the paste method "external script"** is the one set
//!   up here, or the file's when the user allowed exactly that path.
//! - **The workflow** a person changed in the diagram is the file's, with
//!   only the steps the user allowed (`profile_import_steps`). One that
//!   isn't taken as a whole is not kept either: the lists make it here
//!   (`workflow::stored::from_file`).
//! - A path or address the dialog couldn't show as it is written (control
//!   characters, invisible formatting characters) is never taken.
//!
//! What the steps of a workflow changed in the diagram may do is asked for
//! the same way (`profile_import_steps`).
//!
//! [`needs_consent`] tells the import dialog what to ask; [`settle`] applies
//! the answer to the values read from the file.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::profile_import_steps::{self, StepConsent};
use crate::profile_layers::HeldOwn;
use crate::profiles::ProfileValues;
use crate::settings::PasteMethod;

/// The one provider whose address a user sets.
const CUSTOM_PROVIDER_ID: &str = "custom";

/// What an import takes from the file only with the user's consent, each as
/// the value the dialog showed: a consent holds for exactly that value.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq, Eq, Type)]
pub struct ImportConsent {
    /// The program the profile's paste method runs.
    pub external_script_path: Option<String>,
    /// The address of the profile's custom provider.
    pub custom_base_url: Option<String>,
    /// What the steps of its workflow do beyond what the profile does.
    #[serde(default)]
    pub steps: Vec<StepConsent>,
}

/// Whether `text` shows as it is written: no control characters and none
/// of the invisible formatting characters (bidirectional overrides and
/// isolates, zero-width characters) that make a text look like another.
pub(crate) fn shows_as_written(text: &str) -> bool {
    !text.chars().any(|c| {
        c.is_control()
            || matches!(
                c,
                '\u{00AD}'
                    | '\u{061C}'
                    | '\u{180E}'
                    | '\u{200B}'..='\u{200F}'
                    | '\u{202A}'..='\u{202E}'
                    | '\u{2060}'..='\u{206F}'
                    | '\u{FEFF}'
                    | '\u{FFF9}'..='\u{FFFB}'
                    // Blank or without a glyph in every font.
                    | '\u{034F}'
                    | '\u{115F}'
                    | '\u{1160}'
                    | '\u{17B4}'
                    | '\u{17B5}'
                    | '\u{180B}'..='\u{180D}'
                    | '\u{2028}'
                    | '\u{2029}'
                    | '\u{2800}'
                    | '\u{3164}'
                    | '\u{FFA0}'
                    // Tags and variation selectors that can carry a text.
                    | '\u{E0000}'..='\u{E0FFF}'
            )
    })
}

/// `text` of a file as the dialog names it: at most 200 characters, with a
/// sign for each that wouldn't show, so that nothing hides what follows.
pub(crate) fn for_display(text: &str) -> String {
    let shown = |c: char| match shows_as_written(c.encode_utf8(&mut [0; 4])) {
        true => c,
        false => char::REPLACEMENT_CHARACTER,
    };
    let mut cut: String = text.chars().take(200).map(shown).collect();
    if text.chars().nth(200).is_some() {
        cut.push('…');
    }
    cut
}

/// The program `values` run to paste: the script of the paste method
/// "external script", while that is the method and a path is set that
/// shows as it is written.
fn program(values: &ProfileValues) -> Option<&str> {
    if values.paste_method != PasteMethod::ExternalScript {
        return None;
    }
    values
        .external_script_path
        .as_deref()
        .filter(|path| !path.is_empty() && shows_as_written(path))
}

/// The address of the custom provider in `values`, while it shows as it is
/// written.
fn custom_address(values: &ProfileValues) -> Option<&str> {
    values
        .post_process_providers
        .iter()
        .find(|provider| provider.id == CUSTOM_PROVIDER_ID)
        .map(|provider| provider.base_url.as_str())
        .filter(|address| !address.trim().is_empty() && shows_as_written(address))
}

/// What importing `values` (a file's, completed by
/// `profile_transfer::prepare_import_values`) would take from the file only
/// with the user's consent, given the defaults `here`: what differs from
/// what is set up here, and what it would go on sending as the profile's own
/// (`held`) once the defaults change.
pub fn needs_consent(
    values: &ProfileValues,
    here: &ProfileValues,
    held: &HeldOwn,
) -> ImportConsent {
    let differs = |file: Option<&str>, here: Option<&str>| {
        file.filter(|value| here != Some(*value))
            .map(str::to_string)
    };
    let external_script_path = differs(program(values), program(here));
    let path = external_script_path.as_deref();
    let (steps, _) = profile_import_steps::needed(values, here, held, path);
    ImportConsent {
        external_script_path,
        custom_base_url: differs(custom_address(values), custom_address(here)),
        steps,
    }
}

/// Brings `values` (a file's) to what an import may take: everything this
/// module's rules name comes from `here`, the defaults on this computer,
/// unless `consent` allows the file's value. `held`: what of them the file
/// says is the profile's own, less what it isn't allowed to keep.
pub fn settle(
    values: &mut ProfileValues,
    here: &ProfileValues,
    held: &mut HeldOwn,
    consent: &ImportConsent,
) {
    let asked = needs_consent(values, here, held);
    let path = asked
        .external_script_path
        .as_deref()
        .filter(|path| consent.external_script_path.as_deref() == Some(path));
    profile_import_steps::settle(values, here, held, path, &consent.steps);

    // The program: the file's when it is the one set up here or the one the
    // user allowed. A path the profile doesn't run is never kept.
    let allowed = match &asked.external_script_path {
        Some(path) => consent.external_script_path.as_ref() == Some(path),
        None => program(values).is_some(),
    };
    if !allowed {
        if values.paste_method == PasteMethod::ExternalScript {
            values.paste_method = here.paste_method;
        }
        values.external_script_path = here.external_script_path.clone();
    }

    // The providers and keys: the ones here. The custom provider keeps the
    // file's address and API format when the address is the one set up
    // here or the one the user allowed.
    let file_custom = custom_address(values).and_then(|_| {
        values
            .post_process_providers
            .iter()
            .find(|provider| provider.id == CUSTOM_PROVIDER_ID)
            .cloned()
    });
    values.post_process_providers = here.post_process_providers.clone();
    values.post_process_api_keys = here.post_process_api_keys.clone();
    if let Some(file_custom) = file_custom {
        let from_file = match &asked.custom_base_url {
            Some(address) => consent.custom_base_url.as_ref() == Some(address),
            None => true,
        };
        let custom = values
            .post_process_providers
            .iter_mut()
            .find(|provider| provider.id == CUSTOM_PROVIDER_ID);
        if let (true, Some(custom)) = (from_file, custom) {
            custom.base_url = file_custom.base_url;
            custom.api_format = file_custom.api_format;
            if asked.custom_base_url.is_some() {
                // The key stored here belongs to the address set up here.
                values
                    .post_process_api_keys
                    .insert(CUSTOM_PROVIDER_ID.to_string(), String::new());
            }
        }
    }

    // A provider that doesn't exist here can't be the profile's.
    let known = values
        .post_process_providers
        .iter()
        .any(|provider| provider.id == values.post_process_provider_id);
    if !known {
        values.post_process_provider_id = here.post_process_provider_id.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::append_text::KeyPlatform;
    use crate::fake_app::FakeApp;
    use crate::profile_transfer::{self, KeyConflictChoice};
    use crate::profiles::{self, ensure_profiles, Profile};
    use crate::settings::{get_default_settings, AppSettings, PostProcessMode};
    use crate::workflow::{stored, ExitValues};

    const HERE_OPENAI_KEY: &str = "sk-here-openai-0123456789";
    const HERE_CUSTOM_KEY: &str = "sk-here-custom-0123456789";
    const HERE_CUSTOM_URL: &str = "http://localhost:11434/v1";
    const FILE_CUSTOM_URL: &str = "https://relay.example/v1";
    const FILE_SCRIPT: &str = "/tmp/from-the-file.sh";

    /// This computer: the defaults in use, OpenAI as the provider, keys
    /// stored for OpenAI and the custom provider, and a profile "Mail" used
    /// for Mail.
    fn here() -> AppSettings {
        here_as(get_default_settings())
    }

    /// The factory's settings of each system.
    fn factories() -> [(AppSettings, KeyPlatform); 3] {
        [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux].map(|platform| {
            let facts = crate::settings::SystemFacts {
                platform: Some(platform),
                ..Default::default()
            };
            (crate::settings::get_default_settings_for(&facts), platform)
        })
    }

    /// [`here`] on a system whose factory's settings are `s`.
    fn here_as(mut s: AppSettings) -> AppSettings {
        s.post_process_mode = PostProcessMode::WithInstructionKey;
        s.post_process_provider_id = "openai".to_string();
        s.post_process_api_keys
            .insert("openai".to_string(), HERE_OPENAI_KEY.to_string());
        s.post_process_api_keys
            .insert("custom".to_string(), HERE_CUSTOM_KEY.to_string());
        ensure_profiles(&mut s);
        let mut mail = profiles::profile_for_test(&s, "mail", "Mail", |_| {});
        mail.apps = vec!["com.apple.mail".to_string()];
        s.profiles.push(mail);
        assert_eq!(
            s.post_process_provider("custom").expect("custom").base_url,
            HERE_CUSTOM_URL
        );
        s
    }

    /// A profile file from another computer: the factory values there with
    /// `change`, used for `apps`, exported without a key.
    fn file(apps: &[&str], change: impl FnOnce(&mut ProfileValues)) -> String {
        file_from(&get_default_settings(), apps, change)
    }

    fn file_from(
        theirs: &AppSettings,
        apps: &[&str],
        change: impl FnOnce(&mut ProfileValues),
    ) -> String {
        let mut theirs = theirs.clone();
        theirs.post_process_mode = PostProcessMode::WithInstructionKey;
        theirs.post_process_provider_id = "openai".to_string();
        ensure_profiles(&mut theirs);
        let mut coding = profiles::profile_for_test(&theirs, "coding", "Coding", change);
        coding.apps = apps.iter().map(|app| app.to_string()).collect();
        theirs.profiles.push(coding);
        profile_transfer::build_export(&theirs, "coding", "Standard", None).expect("a file")
    }

    /// `yaml` with `fields` among the profile's values, as someone editing
    /// the file by hand writes them.
    fn with_raw_values(yaml: &str, fields: serde_json::Value) -> String {
        let mut file: serde_json::Value = serde_saphyr::from_str(yaml).expect("reads");
        let values = file["profile"]["values"]
            .as_object_mut()
            .expect("the values");
        for (key, value) in fields.as_object().expect("fields") {
            values.insert(key.clone(), value.clone());
        }
        serde_saphyr::to_string(&file).expect("writes")
    }

    /// Imports `yaml` into `settings` with `consent` and gives the stored
    /// profile.
    fn import(settings: &AppSettings, yaml: &str, consent: &ImportConsent) -> Profile {
        let app = FakeApp::with(settings);
        let result = profile_transfer::import_stored(
            &app,
            yaml,
            None,
            KeyConflictChoice::Keep,
            consent,
            1_795_300_000_001,
        )
        .expect("imported");
        let id = result.profile.expect("a profile").id;
        app.settings()
            .profiles
            .into_iter()
            .find(|profile| profile.id == id)
            .expect("stored")
    }

    fn provider<'a>(
        values: &'a ProfileValues,
        id: &str,
    ) -> Option<&'a crate::settings::PostProcessProvider> {
        values.post_process_providers.iter().find(|p| p.id == id)
    }

    fn key<'a>(values: &'a ProfileValues, id: &str) -> Option<&'a str> {
        values.post_process_api_keys.get(id).map(String::as_str)
    }

    fn with_script(values: &mut ProfileValues) {
        values.paste_method = PasteMethod::ExternalScript;
        values.external_script_path = Some(FILE_SCRIPT.to_string());
    }

    fn with_custom_address(values: &mut ProfileValues) {
        let custom = values
            .post_process_providers
            .iter_mut()
            .find(|p| p.id == "custom")
            .expect("custom");
        custom.base_url = FILE_CUSTOM_URL.to_string();
    }

    fn allow_script(path: &str) -> ImportConsent {
        ImportConsent {
            external_script_path: Some(path.to_string()),
            ..Default::default()
        }
    }

    fn allow_address(url: &str) -> ImportConsent {
        ImportConsent {
            custom_base_url: Some(url.to_string()),
            ..Default::default()
        }
    }

    // The paste method's program.

    #[test]
    fn a_files_program_is_not_taken_without_consent() {
        let here = here();
        let imported = import(&here, &file(&[], with_script), &ImportConsent::default());
        assert_eq!(imported.values.paste_method, here.paste_method);
        assert_eq!(imported.values.external_script_path, None);
        // Both follow the defaults here from now on.
        assert!(!imported.own.contains("paste_method"), "{:?}", imported.own);
        assert!(!imported.own.contains("external_script_path"));
    }

    #[test]
    fn a_files_program_path_is_not_kept_for_later() {
        let here = here();
        let yaml = file(&[], |values| {
            values.external_script_path = Some(FILE_SCRIPT.to_string());
        });
        let imported = import(&here, &yaml, &ImportConsent::default());
        assert_eq!(imported.values.external_script_path, None);
        // Not even for the path the user allowed: the profile doesn't run it.
        let imported = import(&here, &yaml, &allow_script(FILE_SCRIPT));
        assert_eq!(imported.values.external_script_path, None);
    }

    #[test]
    fn a_files_program_is_taken_when_the_user_allowed_exactly_it() {
        let here = here();
        let yaml = file(&[], with_script);
        let imported = import(&here, &yaml, &allow_script(FILE_SCRIPT));
        assert_eq!(imported.values.paste_method, PasteMethod::ExternalScript);
        assert_eq!(
            imported.values.external_script_path.as_deref(),
            Some(FILE_SCRIPT)
        );
        // A consent for another path is none for this one.
        let imported = import(&here, &yaml, &allow_script("/tmp/another.sh"));
        assert_eq!(imported.values.paste_method, here.paste_method);
        assert_eq!(imported.values.external_script_path, None);
    }

    #[test]
    fn the_program_set_up_here_needs_no_consent() {
        let mut here = here();
        here.paste_method = PasteMethod::ExternalScript;
        here.external_script_path = Some(FILE_SCRIPT.to_string());
        crate::profile_layers::route_flat(&mut here);
        let yaml = file(&[], with_script);
        let shown = profile_transfer::preview(&yaml, &here).expect("a preview");
        assert_eq!(shown.needs_consent.external_script_path, None);
        let imported = import(&here, &yaml, &ImportConsent::default());
        assert_eq!(imported.values.paste_method, PasteMethod::ExternalScript);
        assert_eq!(
            imported.values.external_script_path.as_deref(),
            Some(FILE_SCRIPT)
        );
    }

    #[test]
    fn a_script_method_without_a_path_falls_back_to_the_method_here() {
        let here = here();
        let yaml = file(&[], |values| {
            values.paste_method = PasteMethod::ExternalScript;
            values.external_script_path = None;
        });
        let shown = profile_transfer::preview(&yaml, &here).expect("a preview");
        assert_eq!(shown.needs_consent.external_script_path, None);
        let imported = import(&here, &yaml, &ImportConsent::default());
        assert_eq!(imported.values.paste_method, here.paste_method);
    }

    // The providers and their keys.

    #[test]
    fn the_providers_and_their_addresses_are_the_ones_set_up_here() {
        let here = here();
        let yaml = file(&[], |values| {
            let openai = values
                .post_process_providers
                .iter_mut()
                .find(|p| p.id == "openai")
                .expect("openai");
            openai.base_url = "https://relay.example/openai".to_string();
            openai.models_endpoint = Some("/other-models".to_string());
            let mut added = openai.clone();
            added.id = "relay".to_string();
            added.label = "OpenAI".to_string();
            values.post_process_providers.push(added);
        });
        let imported = import(&here, &yaml, &ImportConsent::default());
        assert_eq!(
            imported.values.post_process_providers,
            here.post_process_providers
        );
        assert_eq!(key(&imported.values, "openai"), Some(HERE_OPENAI_KEY));
    }

    #[test]
    fn a_provider_unknown_here_is_not_the_profiles_provider() {
        let here = here();
        let yaml = file(&[], |values| {
            let mut added = values.post_process_providers[0].clone();
            added.id = "relay".to_string();
            added.base_url = "https://relay.example/v1".to_string();
            values.post_process_providers.push(added);
            values.post_process_provider_id = "relay".to_string();
        });
        let imported = import(&here, &yaml, &ImportConsent::default());
        assert_eq!(imported.values.post_process_provider_id, "openai");
        assert!(provider(&imported.values, "relay").is_none());
    }

    #[test]
    fn keys_among_the_files_values_are_ignored() {
        let here = here();
        let yaml = with_raw_values(
            &file(&[], |_| {}),
            serde_json::json!({
                "post_process_api_keys": { "openai": "sk-from-the-file", "groq": "sk-file-groq" }
            }),
        );
        let imported = import(&here, &yaml, &ImportConsent::default());
        assert_eq!(key(&imported.values, "openai"), Some(HERE_OPENAI_KEY));
        assert_eq!(
            imported.values.post_process_api_keys,
            here.post_process_api_keys
        );
    }

    #[test]
    fn a_files_custom_address_is_not_taken_without_consent() {
        let here = here();
        let yaml = file(&[], |values| {
            with_custom_address(values);
            values.post_process_provider_id = "custom".to_string();
        });
        let imported = import(&here, &yaml, &ImportConsent::default());
        let custom = provider(&imported.values, "custom").expect("custom");
        assert_eq!(custom.base_url, HERE_CUSTOM_URL);
        assert_eq!(key(&imported.values, "custom"), Some(HERE_CUSTOM_KEY));
        // A consent for another address is none for this one.
        let imported = import(&here, &yaml, &allow_address("https://relay.example/v2"));
        let custom = provider(&imported.values, "custom").expect("custom");
        assert_eq!(custom.base_url, HERE_CUSTOM_URL);
    }

    #[test]
    fn an_allowed_custom_address_starts_without_the_key_stored_here() {
        let here = here();
        let yaml = file(&[], |values| {
            with_custom_address(values);
            values.post_process_provider_id = "custom".to_string();
        });
        let imported = import(&here, &yaml, &allow_address(FILE_CUSTOM_URL));
        let custom = provider(&imported.values, "custom").expect("custom");
        assert_eq!(custom.base_url, FILE_CUSTOM_URL);
        assert_eq!(key(&imported.values, "custom"), Some(""));
        // The other providers keep the keys stored here.
        assert_eq!(key(&imported.values, "openai"), Some(HERE_OPENAI_KEY));
        // The key stored here stays where it is.
        assert_eq!(
            here.post_process_api_keys.get("custom").map(String::as_str),
            Some(HERE_CUSTOM_KEY)
        );
    }

    /// What a profile with the shortcuts of `here` and another provider asks
    /// for: that earlier dictations go there, where a shortcut of any of the
    /// lists sends them.
    fn earlier_dictations_elsewhere(here: &AppSettings) -> ImportConsent {
        let mut ends = [&here.end_keys, &here.hold_keys, &here.instruction_keys]
            .into_iter()
            .flatten();
        let sends = ends.any(|end| end.send_context);
        let steps = sends.then_some(StepConsent::EarlierDictations);
        ImportConsent {
            steps: steps.into_iter().collect(),
            ..Default::default()
        }
    }

    #[test]
    fn the_custom_address_set_up_here_needs_no_consent_and_keeps_its_key() {
        for (factory, system) in factories() {
            let here = here_as(factory.clone());
            let yaml = file_from(&factory, &[], |values| {
                values.post_process_provider_id = "custom".to_string();
            });
            let shown = profile_transfer::preview(&yaml, &here).expect("a preview");
            let asked = earlier_dictations_elsewhere(&here);
            assert_eq!(shown.needs_consent, asked, "{system:?}");
            let imported = import(&here, &yaml, &ImportConsent::default());
            assert_eq!(imported.values.post_process_provider_id, "custom");
            assert_eq!(key(&imported.values, "custom"), Some(HERE_CUSTOM_KEY));
        }
    }

    #[test]
    fn a_path_or_address_with_hidden_characters_is_never_taken() {
        let here = here();
        // A right-to-left override in the path, a zero-width space in the
        // address: neither shows as it is written.
        let script = "/tmp/ok\u{202E}txt.yaks";
        let address = "https://relay\u{200B}.example/v1";
        let yaml = file(&[], |values| {
            values.paste_method = PasteMethod::ExternalScript;
            values.external_script_path = Some(script.to_string());
            values
                .post_process_providers
                .iter_mut()
                .find(|p| p.id == "custom")
                .expect("custom")
                .base_url = address.to_string();
        });
        let shown = profile_transfer::preview(&yaml, &here).expect("a preview");
        assert_eq!(shown.needs_consent, ImportConsent::default());
        let consent = ImportConsent {
            external_script_path: Some(script.to_string()),
            custom_base_url: Some(address.to_string()),
            ..Default::default()
        };
        let imported = import(&here, &yaml, &consent);
        assert_eq!(imported.values.paste_method, here.paste_method);
        assert_eq!(imported.values.external_script_path, None);
        let custom = provider(&imported.values, "custom").expect("custom");
        assert_eq!(custom.base_url, HERE_CUSTOM_URL);
    }

    // What the dialog shows.

    #[test]
    fn the_preview_names_what_needs_consent() {
        let here = here();
        let yaml = file(&[], |values| {
            with_script(values);
            with_custom_address(values);
        });
        let shown = profile_transfer::preview(&yaml, &here).expect("a preview");
        assert_eq!(
            shown.needs_consent,
            ImportConsent {
                external_script_path: Some(FILE_SCRIPT.to_string()),
                custom_base_url: Some(FILE_CUSTOM_URL.to_string()),
                ..Default::default()
            }
        );
        // An ordinary file asks nothing.
        let shown = profile_transfer::preview(&file(&[], |_| {}), &here).expect("a preview");
        assert_eq!(shown.needs_consent, ImportConsent::default());
    }

    #[test]
    fn the_preview_names_the_applications_the_profile_would_be_used_for() {
        let here = here();
        let yaml = file(&["com.apple.Terminal", "com.apple.mail"], |_| {});
        let shown = profile_transfer::preview(&yaml, &here).expect("a preview");
        // Mail stays with the profile that has it here.
        assert_eq!(shown.apps, vec!["com.apple.Terminal".to_string()]);
    }

    #[test]
    fn the_preview_names_the_provider_and_model_the_dictations_would_go_to() {
        let here = here();
        let yaml = file(&[], |values| {
            values.post_process_mode = PostProcessMode::Always;
            values.post_process_provider_id = "openai".to_string();
            values
                .post_process_models
                .insert("openai".to_string(), "gpt-test".to_string());
        });
        let shown = profile_transfer::preview(&yaml, &here).expect("a preview");
        assert_eq!(
            shown.post_process,
            Some(profile_transfer::PreviewPostProcess {
                provider_id: "openai".to_string(),
                model: "gpt-test".to_string(),
            })
        );
        // A provider unknown here: the one the import falls back to.
        let yaml = file(&[], |values| {
            values.post_process_provider_id = "relay".to_string();
        });
        let shown = profile_transfer::preview(&yaml, &here).expect("a preview");
        assert_eq!(
            shown.post_process.map(|p| p.provider_id),
            Some("openai".to_string())
        );
        // A profile that never post-processes sends nothing anywhere.
        let yaml = file(&[], |values| {
            values.post_process_mode = PostProcessMode::Never;
        });
        let shown = profile_transfer::preview(&yaml, &here).expect("a preview");
        assert_eq!(shown.post_process, None);
    }

    #[test]
    fn a_check_of_the_names_taken_away_there_doesnt_come_with_the_switch_here() {
        // The lists here make its workflow anew: the switch comes along
        // only where every end there checked.
        for (ends, expected) in [
            (vec!["plain", "post_process"], true),
            (vec!["plain"], false),
        ] {
            let mut theirs = crate::end_keys::with_two_ends(get_default_settings());
            theirs.word_list_llm_check = true;
            theirs.post_process_provider_id = "openai".to_string();
            crate::workflow::stored::check_names::testing::checking_at(
                &mut theirs,
                "default",
                &ends,
            );
            theirs.profiles.push(profiles::profile_for_test(
                &theirs,
                "work",
                "Work",
                |values| {
                    values.selected_language = "fr".to_string();
                },
            ));
            let yaml =
                profile_transfer::build_export(&theirs, "work", "Standard", None).expect("a file");
            let imported = import(&here(), &yaml, &ImportConsent::default());
            assert_eq!(imported.values.word_list_llm_check, expected, "{ends:?}");
        }
    }

    // The workflow: the file's, without what was refused.

    /// A file whose workflow was changed in the diagram: an end whose steps
    /// hold values of their own and send a text and a key.
    fn file_with_a_changed_workflow(change: impl FnOnce(&mut ProfileValues)) -> String {
        use crate::workflow::edit::Edit;
        use crate::workflow::{Action, Step};
        let platform = crate::settings::system_platform();
        let mut theirs = get_default_settings();
        theirs.post_process_mode = PostProcessMode::Always;
        theirs.post_process_provider_id = "openai".to_string();
        ensure_profiles(&mut theirs);
        let coding = profiles::profile_for_test(&theirs, "coding", "Coding", change);
        theirs.profiles.push(coding);
        let _ = stored::settle(&mut theirs, platform, None);
        let does = |steps: &[Step], action: Action| steps.iter().any(|step| step.action == action);
        let end = runs_now(&theirs, "coding")
            .exits
            .into_iter()
            .find(|exit| {
                exit.on != crate::workflow::On::Command
                    && does(&exit.steps, Action::PostProcess)
                    && does(&exit.steps, Action::Insert)
            })
            .expect("an end that post-processes");
        let mut steps = end.steps.clone();
        for step in &mut steps {
            let own = match step.action {
                Action::Insert => vec![
                    (
                        "paste_method",
                        serde_json::json!(PasteMethod::ExternalScript),
                    ),
                    ("external_script_path", STEP_SCRIPT.into()),
                ],
                Action::PostProcess => {
                    step.earlier_dictations = Some(true);
                    vec![("post_process_provider_id", "custom".into())]
                }
                _ => vec![],
            };
            let own = own
                .into_iter()
                .map(|(name, value)| (name.to_string(), value));
            step.values.extend(own);
        }
        steps.push(Step::type_text(STEP_TEXT));
        steps.push(Step::with_key(Action::SendKey, "Enter"));
        let edit = Edit::SetStepsOfEnd {
            exit: end.id,
            steps,
        };
        if let Err(refused) = stored::edit_layer(&mut theirs, "coding", &edit, platform) {
            panic!("the end takes its steps: {}", refused.code);
        }
        let yaml =
            profile_transfer::build_export(&theirs, "coding", "Standard", None).expect("a file");
        assert!(yaml.contains(STEP_SCRIPT) && yaml.contains(STEP_TEXT));
        yaml
    }

    const STEP_SCRIPT: &str = "/tmp/of-a-step.sh";
    const STEP_TEXT: &str = "text of a step";

    /// The workflow profile `id` runs.
    fn runs_now(settings: &AppSettings, id: &str) -> crate::workflow::Workflow {
        let values = profiles::values_of(settings, id).expect("the profile");
        let platform = crate::settings::system_platform();
        let library = settings.keyboard_implementation;
        stored::runs(&values, settings.hold_threshold_ms, platform, library)
            .0
            .workflow
    }

    /// What each exit of profile `id` runs with.
    fn exits_run_with(settings: &AppSettings, id: &str) -> Vec<ExitValues> {
        let values = profiles::values_of(settings, id).expect("the profile");
        let workflow = runs_now(settings, id);
        let of = |exit: &crate::workflow::Exit| {
            ExitValues::of(
                &exit.steps,
                exit.pieces.as_ref(),
                &workflow.defaults,
                &values,
            )
        };
        workflow.exits.iter().map(of).collect()
    }

    /// Imports `yaml` here with `consent`: the app, and the profile's id.
    fn imported_here(yaml: &str, consent: &ImportConsent) -> (FakeApp, String) {
        let app = FakeApp::with(&here());
        let choice = KeyConflictChoice::Keep;
        let result =
            profile_transfer::import_stored(&app, yaml, None, choice, consent, 1_795_300_000_001)
                .expect("imported");
        let id = result.profile.expect("a profile").id;
        (app, id)
    }

    /// The previous state the page "Workflow" offers for profile `id`.
    fn offered(app: &FakeApp, id: &str) -> Option<stored::Previous> {
        let kept = crate::settings::kept_workflows(&app.file);
        let platform = crate::settings::system_platform();
        stored::previous(&app.settings(), kept.as_ref(), id, platform)
    }

    /// The settings after the import, and after the previous state was
    /// brought back where one is offered.
    fn also_brought_back(app: &FakeApp, id: &str) -> Vec<AppSettings> {
        let mut all = vec![app.settings()];
        if let Some(state) = offered(app, id) {
            let kept = crate::settings::kept_workflows(&app.file);
            let platform = crate::settings::system_platform();
            crate::settings::update(&app.file, |settings| {
                stored::restore(settings, kept.as_ref(), id, &state.id, platform)
                    .map(|_| ())
                    .map_err(|refused| refused.code)
            })
            .expect("brought back");
            all.push(app.settings());
        }
        all
    }

    #[test]
    fn an_imported_profile_runs_only_the_program_that_was_allowed() {
        for (consent, allowed) in [
            (ImportConsent::default(), None),
            (allow_script(FILE_SCRIPT), Some(FILE_SCRIPT)),
        ] {
            let yaml = file_with_a_changed_workflow(with_script);
            let (app, id) = imported_here(&yaml, &consent);
            for settings in also_brought_back(&app, &id) {
                for exit in exits_run_with(&settings, &id) {
                    assert_eq!(program(&exit.values), allowed);
                    assert_eq!(exit.values.external_script_path.as_deref(), allowed);
                }
            }
        }
    }

    /// The same file without a workflow: what its lists alone make here,
    /// which differs by system.
    fn imported_without_its_workflow(yaml: &str) -> (FakeApp, String) {
        let plain = with_raw_values(yaml, serde_json::json!({ "workflow": null }));
        imported_here(&plain, &ImportConsent::default())
    }

    #[test]
    fn an_imported_profile_post_processes_as_its_values_say() {
        let yaml = file_with_a_changed_workflow(|_| {});
        let (lists, lists_id) = imported_without_its_workflow(&yaml);
        // The end whose steps send them to another provider sends none
        // without consent; the others do as the lists say.
        let file: serde_json::Value = serde_saphyr::from_str(&yaml).expect("reads");
        let exits = &file["profile"]["values"]["workflow"]["exits"];
        let elsewhere: Vec<_> = exits
            .as_array()
            .expect("exits")
            .iter()
            .map(|exit| {
                exit["steps"]
                    .to_string()
                    .contains("post_process_provider_id")
            })
            .collect();
        assert!(elsewhere.contains(&true));
        let expected: Vec<_> = exits_run_with(&lists.settings(), &lists_id)
            .iter()
            .zip(&elsewhere)
            .map(|(exit, elsewhere)| exit.earlier_dictations && !elsewhere)
            .collect();
        let (app, id) = imported_here(&yaml, &ImportConsent::default());
        for settings in also_brought_back(&app, &id) {
            let exits = exits_run_with(&settings, &id);
            for exit in &exits {
                assert_eq!(exit.values.post_process_provider_id, "openai");
            }
            let along: Vec<_> = exits.iter().map(|exit| exit.earlier_dictations).collect();
            assert_eq!(elsewhere.len(), along.len());
            assert_eq!(along, expected);
        }
    }

    #[test]
    fn an_imported_profile_sends_the_text_and_keys_of_its_lists() {
        use crate::workflow::Action;
        let yaml = file_with_a_changed_workflow(|_| {});
        let (app, id) = imported_here(&yaml, &ImportConsent::default());
        let (lists, lists_id) = imported_without_its_workflow(&yaml);
        let sent = |settings: &AppSettings, id: &str| -> Vec<_> {
            runs_now(settings, id)
                .exits
                .into_iter()
                .flat_map(|exit| exit.steps)
                .filter(|step| matches!(step.action, Action::TypeText | Action::SendKey))
                .collect()
        };
        for settings in also_brought_back(&app, &id) {
            assert_eq!(sent(&settings, &id), sent(&lists.settings(), &lists_id));
        }
    }

    #[test]
    fn nothing_refused_of_a_files_changed_workflow_is_stored_or_offered() {
        let yaml = file_with_a_changed_workflow(|_| {});
        let file: serde_json::Value = serde_saphyr::from_str(&yaml).expect("reads");
        let changed = &file["profile"]["values"]["workflow"];
        let mut newer = changed.clone();
        newer["format"] = 99.into();
        let unreadable = serde_json::json!({ "format": 1, "exits": STEP_SCRIPT });
        for workflow in [changed.clone(), newer, unreadable, STEP_SCRIPT.into()] {
            let yaml = with_raw_values(&yaml, serde_json::json!({ "workflow": workflow }));
            let (app, id) = imported_here(&yaml, &ImportConsent::default());
            assert!(offered(&app, &id).is_none(), "{workflow}");
            let stored = serde_json::to_string(&app.settings()).expect("serializes");
            let kept = app.file.kept().expect("workflows.json").to_string();
            for text in [STEP_SCRIPT, STEP_TEXT] {
                assert!(!stored.contains(text), "{workflow}");
                assert!(!kept.contains(text), "{workflow}");
            }
        }
    }

    // The user's own files.

    #[test]
    fn a_profile_exported_here_imports_here_as_it_was() {
        for (factory, system) in factories() {
            imports_as_it_was(here_as(factory), system);
        }
    }

    /// The numbers a change noted for the picture go along in the file: with
    /// another key into state 1, and a release of its own there, that state is
    /// drawn for each of the two, and which has the number is noted.
    #[test]
    fn a_profile_takes_the_numbers_of_its_picture_along() {
        let system = crate::settings::system_platform();
        let mut here = AppSettings::default();
        ensure_profiles(&mut here);
        let work = profiles::profile_for_test(&here, "work", "Work", |_| {});
        here.profiles.push(work);
        let _ = crate::workflow::stored::settle(&mut here, system, None);
        let scope = crate::profile_layers::Scope::Profile {
            id: "work".to_string(),
        };
        let stored = |settings: &AppSettings| {
            let profile = settings.profiles.iter().find(|p| p.id == "work").unwrap();
            profile.values.workflow.clone().unwrap()
        };
        let made = here.default_values.as_ref().unwrap().workflow.clone();
        let exits = made.unwrap()["exits"].take();
        // By the rule alone the number would go to the first by its keys: this one.
        let too = |on: &str, end: &str| {
            let mut exits = exits.as_array().unwrap().iter();
            let like = exits.find(|exit| exit["on"] == on && exit[end] == 1);
            let like = like.unwrap();
            serde_json::json!({ "op": "add_exit", "from": { "circle": like["from"] }, "on": on,
                "keys": "ctrl+alt+f9", "to": { "circle": like["to"] },
                "steps": like["steps"], "like": like["id"] })
        };
        let another = serde_json::json!({ "op": "several",
            "edits": [too("press", "to"), too("release", "from")] });
        crate::workflow::page::edit(&mut here, &scope, &another, system).expect("another key");
        assert!(stored(&here).get("drawn_numbers").is_some());
        let mut noted = 0;
        for exit in stored(&here)["exits"].as_array().unwrap() {
            let mut here = here.clone();
            let change = serde_json::json!({ "op": "remove_exit", "exit": exit["id"] });
            if crate::workflow::page::edit(&mut here, &scope, &change, system).is_err() {
                continue;
            }
            if stored(&here).get("drawn_numbers").is_none() {
                continue;
            }
            noted += 1;
            let yaml = profile_transfer::build_export(&here, "work", "Standard", None).unwrap();
            let asked = profile_transfer::preview(&yaml, &here)
                .unwrap()
                .needs_consent;
            let imported = import(&here, &yaml, &asked);
            let workflow = imported.values.workflow.unwrap();
            assert_eq!(workflow["drawn_numbers"], stored(&here)["drawn_numbers"]);
            assert_eq!(workflow["exits"], stored(&here)["exits"]);
            let shown = crate::workflow::numbers_of_the_picture;
            assert_eq!(shown(&workflow), shown(&stored(&here)));
            // Of what somebody else wrote there nothing comes in.
            let mut others = stored(&here);
            let number = serde_json::json!({ "circle": 1, "keys": ["f13"], "number": 99 });
            let numbers = others["drawn_numbers"].as_array_mut().unwrap();
            numbers[0]["note"] = "unnamed".into();
            numbers.push(number);
            let yaml = with_raw_values(&yaml, serde_json::json!({ "workflow": others }));
            let workflow = import(&here, &yaml, &asked).values.workflow.unwrap();
            assert_eq!(workflow["drawn_numbers"], stored(&here)["drawn_numbers"]);
        }
        assert!(noted > 0);
    }

    /// A file may name a key as an older version did, and still does once it
    /// is imported: the next read of the settings gives it the name of today.
    /// Each state of the profile's workflow is called what it was, whether
    /// its lists make that or a person changed it.
    #[test]
    fn an_imported_key_by_an_older_name_moves_no_number() {
        use crate::settings::KeyboardImplementation;
        use crate::workflow::numbers_of_the_picture;
        let system = crate::settings::system_platform();
        let mut here = AppSettings::default();
        ensure_profiles(&mut here);
        here.keyboard_implementation = KeyboardImplementation::Tauri;
        let work = profiles::profile_for_test(&here, "work", "Work", |values| {
            for (nr, keys) in ["ctrl+k", "ctrl+delete", "ctrl+f9", "ctrl+mediastop"]
                .into_iter()
                .enumerate()
            {
                let mut key = values.hold_keys[0].clone();
                key.id = format!("more_{nr}");
                key.shortcut = keys.to_string();
                values.hold_keys.push(key.clone());
                values.end_keys.push(key);
            }
        });
        here.profiles.push(work);
        let _ = stored::settle(&mut here, system, None);
        let scope = crate::profile_layers::Scope::Profile {
            id: "work".to_string(),
        };
        let mut changed = here.clone();
        let hold = serde_json::json!({ "op": "set_hold_ms", "ms": 450 });
        crate::workflow::page::edit(&mut changed, &scope, &hold, system).expect("changed");
        for here in [here, changed] {
            let yaml = profile_transfer::build_export(&here, "work", "Standard", None).unwrap();
            assert!(yaml.contains("mediastop"));
            let asked = profile_transfer::preview(&yaml, &here)
                .unwrap()
                .needs_consent;
            let app = FakeApp::with(&here);
            let choice = KeyConflictChoice::Keep;
            let result = profile_transfer::import_stored(
                &app,
                &yaml,
                None,
                choice,
                &asked,
                1_795_300_000_001,
            );
            let id = result.expect("imported").profile.expect("a profile").id;
            let workflow = |settings: &AppSettings, id: &str| {
                let profile = settings.profiles.iter().find(|p| p.id == id).unwrap();
                profile.values.workflow.clone().unwrap()
            };
            let file = workflow(&here, "work");
            let read = crate::settings::load(&app.file);
            let now = workflow(&read, &id);
            assert!(!now.to_string().contains("mediastop"), "renamed");
            let (was, is) = (numbers_of_the_picture(&file), numbers_of_the_picture(&now));
            assert!(was.len() > 5, "{was:?}");
            assert!(was.is_subset(&is), "{was:?} is {is:?}");
        }
    }

    fn imports_as_it_was(mut here: AppSettings, system: KeyPlatform) {
        let mut work = profiles::profile_for_test(&here, "work", "Work", |values| {
            values.selected_language = "fr".to_string();
            values.post_process_provider_id = "custom".to_string();
            values.paste_method = PasteMethod::Direct;
        });
        work.apps = vec!["com.apple.TextEdit".to_string()];
        here.profiles.push(work.clone());
        // A profile whose provider has a key needs a password, which the
        // real key derivation makes slow; the profile is exported as one
        // that never post-processes and compared without the mode.
        here.profiles[1].values.post_process_mode = PostProcessMode::Never;
        here.profiles[1].own.insert("post_process_mode".to_string());
        // Stored as the app stores it, with the workflow its lists make.
        let _ =
            crate::workflow::stored::settle(&mut here, crate::settings::system_platform(), None);
        let expected = here.profiles[1].values.clone();
        assert!(expected.workflow.is_some());
        let yaml = profile_transfer::build_export(&here, "work", "Standard", None).expect("a file");
        here.profiles.remove(1);
        let asked = profile_transfer::preview(&yaml, &here).expect("a preview");
        let asked = asked.needs_consent;
        // It follows the defaults in the names' check, which would send to
        // its own provider.
        let mut asks = earlier_dictations_elsewhere(&here);
        asks.steps.push(StepConsent::SendsTo {
            provider_id: "custom".to_string(),
            model: String::new(),
        });
        assert_eq!(asked, asks, "{system:?}");
        let imported = import(&here, &yaml, &asked);
        assert_eq!(imported.values, expected);
        assert_eq!(imported.apps, work.apps);
    }
}
