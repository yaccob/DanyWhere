//! DanyWhere: the tray's line that says where a dictation's speech is
//! transcribed (`danywhere_core::dictation_place`) and whom its text goes
//! to (`danywhere_core::words_go`), right above "Unload Model" (sidecar qa
//! 2026-12-08_1220). The footer says the same with the same texts
//! (`src/components/footer/DictationPlace.tsx`).

use danywhere_core::dictation_place::DictationPlace;
use danywhere_core::server_dictation::ServerNeeded;
use danywhere_core::tray_i18n::get_tray_translations;
use danywhere_core::words_go::LineRecipient;

/// The text of the line that says where a dictation's speech is
/// transcribed and whom its text goes to (`text_to`,
/// `danywhere_core::words_go::line_recipients`), in the menu's language;
/// where a locale lacks it, in English rather than as an empty item. A
/// click on it opens the page Server, where the reason and the settings
/// are. It says "local" only where nothing goes out: with text that goes
/// out, the speech is "here" and the text goes to whom it goes to.
pub(super) fn place_label(
    locale: &str,
    place: &DictationPlace,
    text_to: &[LineRecipient],
) -> String {
    if text_to.is_empty() {
        return place_only(locale, place);
    }
    let own = get_tray_translations(Some(locale.to_string()));
    let english = get_tray_translations(Some("en".to_string()));
    let text = |own: &str, english: &str| {
        if own.is_empty() {
            english.to_string()
        } else {
            own.to_string()
        }
    };
    let service = text(&own.danywhere_server_name, &english.danywhere_server_name);
    let via = |provider: &str, server: &str| {
        text(&own.via_server, &english.via_server)
            .replace("{{provider}}", provider)
            .replace("{{server}}", server)
    };
    let on_request = |to: &str| text(&own.on_request, &english.on_request).replace("{{to}}", to);
    // A provider's name stands in the language's quotation marks (user,
    // 2026-12-22, "613: a"), as the footer says it (`providerInSentence`);
    // `tray.viaServer` carries them itself. A host or a server stays bare.
    let quoted = |provider: &str| {
        text(&own.provider_in_sentence, &english.provider_in_sentence)
            .replace("{{provider}}", provider)
    };
    struct Words<'a> {
        service: &'a str,
        via: &'a dyn Fn(&str, &str) -> String,
        on_request: &'a dyn Fn(&str) -> String,
        quoted: &'a dyn Fn(&str) -> String,
    }
    fn named(recipient: &LineRecipient, words: &Words) -> String {
        match recipient {
            LineRecipient::Provider { name } => (words.quoted)(name),
            LineRecipient::Named { name } => name.clone(),
            LineRecipient::DanywhereService => words.service.to_string(),
            LineRecipient::ViaDanywhereService { provider } => (words.via)(provider, words.service),
            LineRecipient::ViaServer { provider, server } => (words.via)(provider, server),
            LineRecipient::OnRequest { to } => (words.on_request)(&named(to, words)),
        }
    }
    let words = Words {
        service: &service,
        via: &via,
        on_request: &on_request,
        quoted: &quoted,
    };
    let to = text_to
        .iter()
        .map(|recipient| named(recipient, &words))
        .collect::<Vec<_>>()
        .join(", ");
    match place {
        // The speech is here, the text isn't: never "local" then.
        DictationPlace::Local { model } => {
            text(&own.speech_here_text_to, &english.speech_here_text_to)
                .replace("{{model}}", model)
                .replace("{{to}}", &to)
        }
        DictationPlace::LocalServerDown { model, reason } => text(
            &own.local_server_down_text_to,
            &english.local_server_down_text_to,
        )
        .replace("{{model}}", model)
        .replace("{{reason}}", &reason_label(&own, &english, *reason))
        .replace("{{to}}", &to),
        _ => text(&own.line_text_to, &english.line_text_to)
            .replace("{{line}}", &place_only(locale, place))
            .replace("{{to}}", &to),
    }
}

/// The line where the text stays on this computer: where the speech goes.
fn place_only(locale: &str, place: &DictationPlace) -> String {
    let own = get_tray_translations(Some(locale.to_string()));
    let english = get_tray_translations(Some("en".to_string()));
    let text = |own: &str, english: &str| {
        if own.is_empty() {
            english.to_string()
        } else {
            own.to_string()
        }
    };
    let with_model =
        |own: &str, english: &str, model: &str| text(own, english).replace("{{model}}", model);
    match place {
        DictationPlace::DanywhereServer => text(
            &own.dictation_on_danywhere_server,
            &english.dictation_on_danywhere_server,
        ),
        // Another server, named as the line named it before.
        DictationPlace::Server { name } => {
            text(&own.server_transcribes, &english.server_transcribes).replace("{{server}}", name)
        }
        DictationPlace::Local { model } => {
            with_model(&own.dictation_local, &english.dictation_local, model)
        }
        DictationPlace::LocalServerDown { model, reason } => {
            with_model(&own.local_server_down, &english.local_server_down, model)
                .replace("{{reason}}", &reason_label(&own, &english, *reason))
        }
        DictationPlace::ServerDoesNotOfferNoFiles { model } => with_model(
            &own.server_does_not_offer_no_files,
            &english.server_does_not_offer_no_files,
            model,
        ),
        DictationPlace::WaitsInHistory { reason } => {
            text(&own.waits_in_history, &english.waits_in_history)
                .replace("{{reason}}", &reason_label(&own, &english, *reason))
        }
        DictationPlace::NoServerNoFiles { model } => {
            with_model(&own.no_server_no_files, &english.no_server_no_files, model)
        }
        DictationPlace::NoServerDoesNotRunHere { model } => with_model(
            &own.no_server_does_not_run_here,
            &english.no_server_does_not_run_here,
            model,
        ),
    }
}

/// Why no dictation goes to the server, in the few words the footer's line
/// says too (`tray.reason…`, `src/lib/serverNeeded.ts`): the reason a
/// dictation's notice names (`server_dictation::ServerNeeded`).
fn reason_label(
    own: &danywhere_core::tray_i18n::TrayStrings,
    english: &danywhere_core::tray_i18n::TrayStrings,
    reason: ServerNeeded,
) -> String {
    let pick = |strings: &danywhere_core::tray_i18n::TrayStrings| -> String {
        match reason {
            ServerNeeded::NoServer => &strings.reason_no_server,
            ServerNeeded::NotHere => &strings.reason_not_here,
            ServerNeeded::NotSignedIn => &strings.reason_not_signed_in,
            ServerNeeded::NotUnlocked => &strings.reason_not_unlocked,
            ServerNeeded::SignInExpired => &strings.reason_sign_in_expired,
            ServerNeeded::SignInMisconfigured => &strings.reason_sign_in_misconfigured,
            ServerNeeded::KeyRefused => &strings.reason_key_refused,
            ServerNeeded::Unreachable => &strings.reason_unreachable,
            ServerNeeded::Busy => &strings.reason_busy,
            ServerNeeded::NotOffered => &strings.reason_not_offered,
            ServerNeeded::NoModelForLanguages => &strings.reason_no_model_for_languages,
            ServerNeeded::Unknown => &strings.reason_unknown,
        }
        .clone()
    };
    let said = pick(own);
    if said.is_empty() {
        pick(english)
    } else {
        said
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODEL: &str = "Parakeet Ultra";

    /// Every place, each with its names filled in.
    fn every_place() -> Vec<DictationPlace> {
        let model = || MODEL.to_string();
        vec![
            DictationPlace::DanywhereServer,
            DictationPlace::Server {
                name: "Studio".to_string(),
            },
            DictationPlace::Local { model: model() },
            DictationPlace::LocalServerDown {
                model: model(),
                reason: ServerNeeded::Unreachable,
            },
            DictationPlace::ServerDoesNotOfferNoFiles { model: model() },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::Unreachable,
            },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::NotSignedIn,
            },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::NotUnlocked,
            },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::Busy,
            },
            DictationPlace::WaitsInHistory {
                reason: ServerNeeded::NoModelForLanguages,
            },
            DictationPlace::NoServerNoFiles { model: model() },
            DictationPlace::NoServerDoesNotRunHere { model: model() },
        ]
    }

    #[test]
    fn the_dictation_place_line_reads_in_english_with_its_names_filled_in() {
        let said: Vec<String> = every_place()
            .iter()
            .map(|place| place_label("en", place, &[]))
            .collect();
        assert_eq!(
            said,
            [
                "Dictation via DanyWhere's server",
                "Server Studio transcribes",
                "Dictation on this computer (model Parakeet Ultra)",
                "⚠ Server can't be reached: dictation on this computer (model Parakeet Ultra)",
                "⚠ Server doesn't offer Parakeet Ultra: dictations wait in History",
                "⚠ Server can't be reached: dictations wait in History",
                "⚠ Signed out of the server: dictations wait in History",
                "⚠ Not let in by the server: dictations wait in History",
                "⚠ Server busy: dictations wait in History",
                "⚠ No model for your languages: dictations wait in History",
                "⚠ Parakeet Ultra isn't on this computer: dictations wait in History",
                "⚠ Parakeet Ultra doesn't run on this computer: dictations wait in History",
            ]
        );
    }

    #[test]
    fn the_dictation_place_line_reads_in_german_with_its_names_filled_in() {
        let said: Vec<String> = every_place()
            .iter()
            .map(|place| place_label("de", place, &[]))
            .collect();
        assert_eq!(
            said,
            [
                "Diktat über den Server von DanyWhere",
                "Server Studio transkribiert",
                "Diktat auf diesem Computer (Modell Parakeet Ultra)",
                "⚠ Server nicht erreichbar: Diktat auf diesem Computer (Modell Parakeet Ultra)",
                "⚠ Server bietet Parakeet Ultra nicht an: Diktate warten im Verlauf",
                "⚠ Server nicht erreichbar: Diktate warten im Verlauf",
                "⚠ Vom Server abgemeldet: Diktate warten im Verlauf",
                "⚠ Am Server nicht freigeschaltet: Diktate warten im Verlauf",
                "⚠ Server ausgelastet: Diktate warten im Verlauf",
                "⚠ Kein Modell für deine Sprachen: Diktate warten im Verlauf",
                "⚠ Parakeet Ultra ist nicht auf diesem Computer: Diktate warten im Verlauf",
                "⚠ Parakeet Ultra läuft nicht auf diesem Computer: Diktate warten im Verlauf",
            ]
        );
    }

    #[test]
    fn the_dictation_place_line_is_never_empty_and_keeps_no_placeholder_in_any_language() {
        // A language the menu has no texts in reads in English.
        let mut locales: Vec<&str> = vec!["xx"];
        locales.extend(danywhere_core::tray_i18n::TRANSLATIONS.keys().copied());
        assert!(locales.len() > 20, "every locale of the app: {locales:?}");
        for locale in locales {
            for place in every_place() {
                let label = place_label(locale, &place, &[]);
                assert!(!label.is_empty(), "{locale}, {place:?}");
                assert!(!label.contains("{{"), "{locale}: {label}");
                // Every line names what it is about.
                match &place {
                    DictationPlace::Server { name } => {
                        assert!(label.contains(name.as_str()), "{locale}: {label}")
                    }
                    DictationPlace::Local { model }
                    | DictationPlace::LocalServerDown { model, .. }
                    | DictationPlace::ServerDoesNotOfferNoFiles { model }
                    | DictationPlace::NoServerNoFiles { model }
                    | DictationPlace::NoServerDoesNotRunHere { model } => {
                        assert!(label.contains(model.as_str()), "{locale}: {label}")
                    }
                    DictationPlace::DanywhereServer => {
                        assert!(label.contains("DanyWhere"), "{locale}: {label}")
                    }
                    DictationPlace::WaitsInHistory { .. } => {}
                }
                // A warning reads as one, and only a warning does.
                assert_eq!(label.starts_with('⚠'), place.warns(), "{locale}: {label}");
            }
        }
    }

    // Whom the text goes to (`danywhere_core::words_go`): the line never
    // says "local" while text goes out.

    fn named(name: &str) -> LineRecipient {
        LineRecipient::Named {
            name: name.to_string(),
        }
    }

    fn provider(name: &str) -> LineRecipient {
        LineRecipient::Provider {
            name: name.to_string(),
        }
    }

    fn local() -> DictationPlace {
        DictationPlace::Local {
            model: MODEL.to_string(),
        }
    }

    fn down() -> DictationPlace {
        DictationPlace::LocalServerDown {
            model: MODEL.to_string(),
            reason: ServerNeeded::Unreachable,
        }
    }

    /// One case of each kind: nothing goes out, a provider, the server, a
    /// provider through the server, two recipients, a warning.
    fn every_kind() -> Vec<(DictationPlace, Vec<LineRecipient>)> {
        vec![
            (local(), vec![]),
            (local(), vec![provider("OpenAI")]),
            (DictationPlace::DanywhereServer, vec![]),
            (DictationPlace::DanywhereServer, vec![provider("OpenAI")]),
            (local(), vec![LineRecipient::DanywhereService]),
            (
                local(),
                vec![LineRecipient::ViaDanywhereService {
                    provider: "OpenAI".to_string(),
                }],
            ),
            (
                local(),
                vec![LineRecipient::ViaServer {
                    provider: "Anthropic".to_string(),
                    server: "Studio".to_string(),
                }],
            ),
            (
                local(),
                vec![LineRecipient::DanywhereService, provider("OpenAI")],
            ),
            (
                DictationPlace::Server {
                    name: "Studio".to_string(),
                },
                vec![named("llm.example.org")],
            ),
            (down(), vec![provider("OpenAI")]),
            (
                DictationPlace::NoServerNoFiles {
                    model: MODEL.to_string(),
                },
                vec![provider("OpenAI")],
            ),
            (
                local(),
                vec![LineRecipient::OnRequest {
                    to: Box::new(provider("OpenAI")),
                }],
            ),
        ]
    }

    #[test]
    fn the_line_says_whom_the_text_goes_to_in_english() {
        let said: Vec<String> = every_kind()
            .iter()
            .map(|(place, to)| place_label("en", place, to))
            .collect();
        assert_eq!(
            said,
            [
                "Dictation on this computer (model Parakeet Ultra)",
                "Speech on this computer (model Parakeet Ultra) · text to “OpenAI”",
                "Dictation via DanyWhere's server",
                "Dictation via DanyWhere's server · text to “OpenAI”",
                "Speech on this computer (model Parakeet Ultra) · text to DanyWhere's server",
                "Speech on this computer (model Parakeet Ultra) · text to “OpenAI” via DanyWhere's server",
                "Speech on this computer (model Parakeet Ultra) · text to “Anthropic” via Studio",
                "Speech on this computer (model Parakeet Ultra) · text to DanyWhere's server, “OpenAI”",
                "Server Studio transcribes · text to llm.example.org",
                "⚠ Server can't be reached: speech on this computer (model Parakeet Ultra) · text to “OpenAI”",
                "⚠ Parakeet Ultra isn't on this computer: dictations wait in History · text to “OpenAI”",
                "Speech on this computer (model Parakeet Ultra) · text to “OpenAI” on request",
            ]
        );
    }

    #[test]
    fn the_line_says_whom_the_text_goes_to_in_german() {
        let said: Vec<String> = every_kind()
            .iter()
            .map(|(place, to)| place_label("de", place, to))
            .collect();
        assert_eq!(
            said,
            [
                "Diktat auf diesem Computer (Modell Parakeet Ultra)",
                "Sprache auf diesem Computer (Modell Parakeet Ultra) · Text an „OpenAI“",
                "Diktat über den Server von DanyWhere",
                "Diktat über den Server von DanyWhere · Text an „OpenAI“",
                "Sprache auf diesem Computer (Modell Parakeet Ultra) · Text an den Server von DanyWhere",
                "Sprache auf diesem Computer (Modell Parakeet Ultra) · Text an „OpenAI“ über den Server von DanyWhere",
                "Sprache auf diesem Computer (Modell Parakeet Ultra) · Text an „Anthropic“ über Studio",
                "Sprache auf diesem Computer (Modell Parakeet Ultra) · Text an den Server von DanyWhere, „OpenAI“",
                "Server Studio transkribiert · Text an llm.example.org",
                "⚠ Server nicht erreichbar: Sprache auf diesem Computer (Modell Parakeet Ultra) · Text an „OpenAI“",
                "⚠ Parakeet Ultra ist nicht auf diesem Computer: Diktate warten im Verlauf · Text an „OpenAI“",
                "Sprache auf diesem Computer (Modell Parakeet Ultra) · Text an „OpenAI“ auf Wunsch",
            ]
        );
    }

    #[test]
    fn the_line_with_text_going_out_never_reads_as_the_local_line_in_any_language() {
        let mut locales: Vec<&str> = vec!["xx"];
        locales.extend(danywhere_core::tray_i18n::TRANSLATIONS.keys().copied());
        for locale in locales {
            let only_local = place_label(locale, &local(), &[]);
            for (place, to) in every_kind() {
                let label = place_label(locale, &place, &to);
                assert!(!label.contains("{{"), "{locale}: {label}");
                if to.is_empty() {
                    continue;
                }
                // The local line's own words never stand in it.
                assert!(!label.contains(&only_local), "{locale}: {label}");
                for recipient in &to {
                    let recipient = match recipient {
                        LineRecipient::OnRequest { to } => to.as_ref(),
                        other => other,
                    };
                    let name = match recipient {
                        LineRecipient::Provider { name } | LineRecipient::Named { name } => {
                            name.as_str()
                        }
                        // Taken off above.
                        LineRecipient::OnRequest { .. } => "",
                        LineRecipient::DanywhereService => "DanyWhere",
                        LineRecipient::ViaDanywhereService { provider }
                        | LineRecipient::ViaServer { provider, .. } => provider.as_str(),
                    };
                    assert!(label.contains(name), "{locale}: {label}");
                }
                assert_eq!(label.starts_with('⚠'), place.warns(), "{locale}: {label}");
            }
        }
    }
}
