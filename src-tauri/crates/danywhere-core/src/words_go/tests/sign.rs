//! The overlay's ➤ (`words_go::sign`) for each case of the rule's table, as
//! the overlay is told it (`server_sign::told::SignTold`): at the start
//! with the end it is expected to take, after a change of profile, at each
//! kind of end and at the way back to the profile's provider. Nothing shows
//! ➤ where no text goes out, and it never misses where text does.

use std::sync::Mutex;

use super::*;
use crate::server_sign::{ServerSign, SignPort, SignRun, SignTold, Signs};

/// The overlay of one case: the cloud it shows for the audio, what the
/// server offers, and every pair of signs told.
struct Overlay {
    cloud: Option<ServerSign>,
    server: ServerSide,
    /// The dictation's speech model takes the word lists when it decodes
    /// on this computer.
    takes_vocabulary: bool,
    /// The server gives its model the word lists.
    server_takes_vocabulary: bool,
    told: Mutex<Vec<Signs>>,
}

impl Overlay {
    fn text(&self) -> TextSign {
        self.told
            .lock()
            .unwrap()
            .last()
            .map(|signs| signs.text.clone())
            .expect("told")
    }
}

impl SignPort for Overlay {
    fn sign_for(&self, _settings: &AppSettings, _dictation: bool) -> Option<ServerSign> {
        self.cloud.clone()
    }
    fn text_for(
        &self,
        settings: &AppSettings,
        post_process: bool,
        audio: Option<&ServerSign>,
        without_word_lists: bool,
    ) -> TextGoes {
        // As the app asks it.
        crate::words_go::sign::text_of_run(
            settings,
            self.server.offer.clone(),
            false,
            post_process,
            audio,
            self.takes_vocabulary && !without_word_lists,
            self.server_takes_vocabulary && !without_word_lists,
        )
    }
    fn tell(&self, signs: &Signs) -> bool {
        self.told.lock().unwrap().push(signs.clone());
        true
    }
    fn show_profile(&self, _profile: Option<&crate::app_profiles::OverlayProfile>) {}
}

/// The rule's answer for `case` running with `post_process`.
fn rule(case: &Case, heard_there: bool, post_process: bool) -> TextGoes {
    text_goes(
        &case.settings,
        &ServerSide {
            offer: case.server.offer.clone(),
            heard_there,
            shut_out: false,
        },
        Asked::Running {
            post_process,
            takes_vocabulary: false,
        },
    )
}

/// What is wrong with `shown` for a text that goes as `goes`, with the
/// audio at the server or not; empty where nothing is.
fn wrong(shown: &TextSign, goes: &TextGoes, at_server: bool) -> Vec<String> {
    let mut wrong = Vec::new();
    if shown.goes_out() != goes.goes_out() {
        wrong.push(format!(
            "the text goes out: {}, the signs say: {}",
            goes.goes_out(),
            shown.goes_out()
        ));
    }
    let to = goes.post_processing.as_ref().or(goes.name_check.as_ref());
    // ➤ exactly where the text goes to somebody else than the server that
    // got the audio.
    let other = match to {
        None => false,
        Some(TextTo::Server { .. }) => !at_server,
        Some(_) => true,
    };
    if shown.sent.is_some() != other {
        wrong.push(format!(
            "➤ shows: {}, expected: {other}",
            shown.sent.is_some()
        ));
    }
    // ➤ names whom the text reaches in the end.
    if let (Some(sent), Some(to)) = (&shown.sent, to) {
        let reaches = match to {
            TextTo::Provider { provider } => provider,
            TextTo::Server { server } => server,
            TextTo::ServerOnTo { provider, .. } => provider,
        };
        if &sent.receiver.to != reaches {
            wrong.push(format!("➤ names {:?}, not {reaches:?}", sent.receiver.to));
        }
    }
    // What goes along goes with the post-processing alone.
    if shown.along.is_some() != goes.post_processing.is_some() {
        wrong.push(format!(
            "what goes along goes out: {}, the signs say: {}",
            goes.post_processing.is_some(),
            shown.along.is_some()
        ));
    }
    wrong
}

/// Settings that keep everything here: no provider set up, no server.
fn stays_here() -> AppSettings {
    let mut settings = crate::settings::get_default_settings();
    settings.post_process_provider_id = LOCAL_MODEL_PROVIDER_ID.to_string();
    settings.word_list_llm_check = false;
    settings
}

#[test]
fn words_go_the_overlays_sign_for_each_case_of_the_table() {
    let cloud = || ServerSign::Server {
        name: "the server".to_string(),
    };
    let mut failed = Vec::new();
    let mut runs = 0;
    for case in table() {
        // The audio as the case has it, and also at the server where one
        // is in use.
        let mut audios = vec![case.server.heard_there];
        if case.server.offer.is_some() && !case.server.heard_there {
            audios.push(true);
        }
        for at_server in audios {
            for expected_end in [true, false] {
                runs += 1;
                let overlay = Overlay {
                    cloud: at_server.then(cloud),
                    server: case.server.clone(),
                    takes_vocabulary: false,
                    server_takes_vocabulary: false,
                    told: Mutex::new(Vec::new()),
                };
                let told = SignTold::default();
                let mut check = |when: &str, goes: TextGoes| {
                    for why in wrong(&overlay.text(), &goes, at_server) {
                        failed.push(format!(
                            "{} (audio at the server: {at_server}, expected end post-processes: \
                             {expected_end}) {when}: {why}",
                            case.name
                        ));
                    }
                };
                // The start, with the end it is expected to take.
                told.begin(
                    1,
                    SignRun::dictation(&case.settings, Some(expected_end)),
                    true,
                    None,
                    &overlay,
                );
                check("at the start", rule(&case, at_server, expected_end));
                // A change of profile at the end, to one that keeps
                // everything here and back: the end hasn't decided yet.
                let here = stays_here();
                told.begin(1, SignRun::dictation(&here, None), true, None, &overlay);
                check("in a profile that keeps it here", TextGoes::default());
                told.begin(
                    1,
                    SignRun::dictation(&case.settings, None),
                    true,
                    None,
                    &overlay,
                );
                check("back in its profile", rule(&case, at_server, expected_end));
                // Each kind of end.
                for post_process in [true, false, expected_end] {
                    told.decide_text(1, post_process, &overlay);
                    check(
                        &format!("at an end that post-processes: {post_process}"),
                        rule(&case, at_server, post_process),
                    );
                }
                // The way back from this computer, where the server didn't.
                told.decide_text(1, true, &overlay);
                told.fell_back(1, &overlay);
                let back = fallen_back(&case.settings);
                check("at the way back", back.clone());
                if let Some(sent) = &overlay.text().sent {
                    if !sent.fallback {
                        failed.push(format!("{}: the way back isn't said", case.name));
                    }
                }
            }
        }
    }
    assert!(
        failed.is_empty(),
        "{} wrong in {runs} runs:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

/// The design's own cases (way 2), by name.
#[test]
fn words_go_the_overlays_sign_names_the_receiver() {
    let on_service = ServerSign::DanywhereServer;
    // Speech here, text to OpenAI.
    let shown = text_sign(&from_here(openai_recipient()), None, false);
    assert_eq!(
        shown.sent.map(|sent| (sent.receiver, sent.purpose)),
        Some((
            Receiver {
                to: openai_recipient(),
                via: None,
            },
            Purpose::PostProcessing
        ))
    );
    assert_eq!(shown.along.map(|along| along.to), Some(openai_recipient()));
    // Speech and text at DanyWhere's server: one cloud that names both.
    let both = text_sign(
        &post_processing(TextTo::Server { server: service() }),
        Some(&on_service),
        false,
    );
    assert_eq!(both.sent, None);
    assert_eq!(both.with_audio, Some(Purpose::PostProcessing));
    // Speech at the service, text handed on to OpenAI: ➤ OpenAI by way of
    // the service.
    let on_to = text_sign(
        &post_processing(TextTo::ServerOnTo {
            server: service(),
            provider: openai_recipient(),
        }),
        Some(&on_service),
        false,
    );
    assert_eq!(
        on_to.sent.map(|sent| sent.receiver),
        Some(Receiver {
            to: openai_recipient(),
            via: Some(service()),
        })
    );
    // The check alone: ➤ for the check, nothing goes along.
    let check = text_sign(&checks(openai_recipient()), None, false);
    assert_eq!(
        check.sent.as_ref().map(|sent| sent.purpose),
        Some(Purpose::NameCheck)
    );
    assert_eq!(check.along, None);
    // A recording that waits in History sends nothing now.
    let waiting = ServerSign::Waiting {
        reason: crate::server_dictation::ServerNeeded::Unreachable,
        sent: false,
    };
    assert_eq!(
        text_sign(&from_here(openai_recipient()), Some(&waiting), false),
        TextSign::default()
    );
    // Nothing goes out: nothing shows.
    assert_eq!(text_sign(&stays(), None, false), TextSign::default());
}

/// The overlay of a dictation whose audio has the cloud `cloud`, with a
/// server that offers `offer`; `takes_vocabulary`: its speech model takes
/// the word lists when it decodes on this computer.
fn overlay_of(cloud: ServerSign, offer: ServerOffer, takes_vocabulary: bool) -> Overlay {
    Overlay {
        cloud: Some(cloud),
        server: ServerSide {
            offer: Some(offer),
            heard_there: false,
            shut_out: false,
        },
        takes_vocabulary,
        server_takes_vocabulary: false,
        told: Mutex::new(Vec::new()),
    }
}

/// The live preview ran in the server while this computer writes the
/// text: the server never had the transcript, and the check doesn't count
/// it as heard there (`ServerSide::of`). A server the app chose by itself
/// doesn't get the check then, the provider does, and ➤ names it.
#[test]
fn words_go_the_names_check_after_a_preview_on_the_server_names_the_provider() {
    let settings = checked(server_model(on_other_sharplight(openai())));
    let overlay = overlay_of(
        ServerSign::PartlySent {
            to: crate::server_sign::SentTo::Server {
                name: "the server".to_string(),
            },
        },
        offer("the server"),
        false,
    );
    // What the check asks at the end: the transcript was written here.
    assert_eq!(
        crate::word_list_check::asker(
            &settings,
            false,
            &ServerSide::of(Some(offer("the server")), None)
        ),
        Some(crate::word_list_check::Asker::Provider)
    );
    let told = SignTold::default();
    told.begin(
        1,
        SignRun::dictation(&settings, Some(false)),
        true,
        None,
        &overlay,
    );
    let sent = overlay.text().sent.expect("➤");
    assert_eq!(
        (sent.receiver.to, sent.purpose),
        (openai_recipient(), Purpose::NameCheck)
    );
    assert_eq!(overlay.text().with_audio, None);
}

/// Whisper takes the word lists when it decodes on this computer; a
/// DanyWhere server that writes the text never gets them (a server's run
/// takes its language and nothing else), so the check runs after it, and ➤
/// names whom it asks.
#[test]
fn words_go_the_names_check_after_whisper_on_a_danywhere_server_names_the_provider() {
    let settings = checked(on_danywhere_server(openai()));
    let overlay = overlay_of(
        ServerSign::Server {
            name: "Studio".to_string(),
        },
        offer("Studio"),
        true,
    );
    let told = SignTold::default();
    told.begin(
        1,
        SignRun::dictation(&settings, Some(false)),
        true,
        None,
        &overlay,
    );
    let sent = overlay.text().sent.expect("➤");
    assert_eq!(
        (sent.receiver.to, sent.purpose),
        (openai_recipient(), Purpose::NameCheck)
    );
}

/// Whisper on a Sharplight server that gives it the word lists is as on this
/// computer: no check, no ➤.
#[test]
fn words_go_no_names_check_after_whisper_at_a_server_that_takes_the_word_lists() {
    let settings = checked(on_other_sharplight(openai()));
    let overlay = Overlay {
        server_takes_vocabulary: true,
        ..overlay_of(
            ServerSign::Server {
                name: "the server".to_string(),
            },
            offer("the server"),
            true,
        )
    };
    let told = SignTold::default();
    told.begin(
        1,
        SignRun::dictation(&settings, Some(false)),
        true,
        None,
        &overlay,
    );
    assert_eq!(overlay.text(), TextSign::default());
}

/// The same Whisper on this computer takes the word lists: no check, no ➤.
#[test]
fn words_go_no_names_check_after_whisper_here() {
    let settings = checked(on_danywhere_server(openai()));
    let overlay = Overlay {
        cloud: None,
        server: ServerSide::default(),
        takes_vocabulary: true,
        server_takes_vocabulary: false,
        told: Mutex::new(Vec::new()),
    };
    let told = SignTold::default();
    told.begin(
        1,
        SignRun::dictation(&settings, Some(false)),
        true,
        None,
        &overlay,
    );
    assert_eq!(overlay.text(), TextSign::default());
}
