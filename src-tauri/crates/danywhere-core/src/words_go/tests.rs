//! The table of cases: each way of recognition (no server, DanyWhere's own
//! service, another Sharplight server, a DanyWhere server) with each way of
//! post-processing (none, a provider from here, one that stays here, the
//! server's own model, handed on, a server that can't with the way back
//! off and on), the names' check on and off, a dictation that runs and one
//! as it would start now.

use super::*;
use crate::post_process_place::ServerOffer;
use crate::server_protocol::{OfferedLlm, PostProcessOffer};
use crate::sharplight_server::ServerKind;

/// The server's own model the tests' servers offer.
const SERVER_MODEL: &str = "gemma-4-26b";

/// Settings that post-process with OpenAI, set up (a model and a key), no
/// server, the check off.
fn openai() -> AppSettings {
    let mut settings = crate::settings::get_default_settings();
    settings.post_process_provider_id = "openai".to_string();
    settings
        .post_process_models
        .insert("openai".to_string(), "gpt-5-mini".to_string());
    settings
        .post_process_api_keys
        .insert("openai".to_string(), "sk-test".to_string());
    settings.word_list_llm_check = false;
    settings
}

/// `settings` with the provider `id` at `base_url` (added where missing),
/// chosen and set up.
fn with_provider(mut settings: AppSettings, id: &str, base_url: &str) -> AppSettings {
    match settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == id)
    {
        Some(provider) => provider.base_url = base_url.to_string(),
        None => settings.post_process_providers.push(PostProcessProvider {
            id: id.to_string(),
            label: id.to_string(),
            base_url: base_url.to_string(),
            allow_base_url_edit: id == CUSTOM_PROVIDER_ID,
            models_endpoint: None,
            supports_structured_output: false,
            api_format: crate::settings::PostProcessApiFormat::OpenAi,
        }),
    }
    settings.post_process_provider_id = id.to_string();
    settings
        .post_process_models
        .insert(id.to_string(), "a-model".to_string());
    settings
        .post_process_api_keys
        .insert(id.to_string(), "key".to_string());
    settings
}

/// `settings` with ChatGPT's plan, signed in: only this computer asks it.
fn chatgpt(mut settings: AppSettings) -> AppSettings {
    settings.post_process_provider_id = "chatgpt".to_string();
    settings
        .post_process_models
        .insert("chatgpt".to_string(), "gpt-5".to_string());
    settings.chatgpt_signed_in = true;
    settings
}

/// `settings` with DanyWhere's own service in use (a Sharplight server at
/// the factory's address).
fn on_service(mut settings: AppSettings) -> AppSettings {
    settings.server_kind = ServerKind::Sharplight;
    settings.sharplight_address = crate::sharplight_server::FACTORY_ADDRESS.to_string();
    settings.server_enabled = true;
    settings
}

/// `settings` with another Sharplight server in use.
fn on_other_sharplight(mut settings: AppSettings) -> AppSettings {
    settings.server_kind = ServerKind::Sharplight;
    settings.sharplight_address = "https://sharplight.example/v1".to_string();
    settings.server_enabled = true;
    settings
}

/// `settings` with a DanyWhere server in use.
fn on_danywhere_server(mut settings: AppSettings) -> AppSettings {
    settings.server_kind = ServerKind::Danywhere;
    settings.server_address = "wss://studio.example:8443".to_string();
    settings.server_enabled = true;
    settings
}

/// `settings` whose server post-processes with its own model.
fn server_model(mut settings: AppSettings) -> AppSettings {
    settings.server_post_processing = ServerPostProcessing::Model {
        id: SERVER_MODEL.to_string(),
    };
    settings
}

/// `settings` whose server hands the job on to the profile's provider.
fn forwarded(mut settings: AppSettings) -> AppSettings {
    settings.server_post_processing = ServerPostProcessing::Forward;
    settings
}

/// `settings` with the way back switched on.
fn way_back(mut settings: AppSettings) -> AppSettings {
    settings.server_post_processing_fallback = ServerFallback::ProfileProvider;
    settings
}

/// `settings` with the check of the names on and a term in the word lists.
fn checked(mut settings: AppSettings) -> AppSettings {
    settings.word_list_llm_check = true;
    settings.custom_words = vec!["Kubernetes".to_string()];
    settings
}

/// `settings` with the check on and no term in any word list.
fn checked_without_terms(mut settings: AppSettings) -> AppSettings {
    settings.word_list_llm_check = true;
    settings.custom_words.clear();
    settings.profile_words.clear();
    settings.word_lists.clear();
    settings
}

fn mode(mut settings: AppSettings, mode: PostProcessMode) -> AppSettings {
    settings.post_process_mode = mode;
    settings
}

/// What a server named `name` offers: its model and handing on to OpenAI,
/// and every requirement of a job of this build, the word lists' check
/// among them.
fn offer(name: &str) -> ServerOffer {
    ServerOffer {
        server: name.to_string(),
        post_process: PostProcessOffer {
            models: vec![OfferedLlm {
                id: SERVER_MODEL.to_string(),
            }],
            forwards: vec!["openai".to_string()],
            knows: PostProcessOffer::known_requirements(),
            ..Default::default()
        },
    }
}

/// A server with a session that post-processes nothing.
fn offers_nothing(name: &str) -> ServerOffer {
    ServerOffer {
        server: name.to_string(),
        post_process: PostProcessOffer::default(),
    }
}

fn openai_recipient() -> Recipient {
    Recipient::Provider {
        id: "openai".to_string(),
        name: "OpenAI".to_string(),
        seat: Seat::Country {
            code: "US".to_string(),
        },
    }
}

fn service() -> Recipient {
    Recipient::DanywhereService {
        country: Some("DE".to_string()),
    }
}

fn post_processing(to: TextTo) -> TextGoes {
    TextGoes {
        post_processing: Some(to),
        name_check: None,
    }
}

fn from_here(provider: Recipient) -> TextGoes {
    post_processing(TextTo::Provider { provider })
}

fn checks(provider: Recipient) -> TextGoes {
    checks_by(TextTo::Provider { provider })
}

/// The check alone, through `to`.
fn checks_by(to: TextTo) -> TextGoes {
    TextGoes {
        post_processing: None,
        name_check: Some(to),
    }
}

/// `settings` whose post-processing on the server the person chose.
fn chosen(mut settings: AppSettings) -> AppSettings {
    settings.server_post_processing_chosen = true;
    settings
}

/// `settings` without the key for OpenAI: no provider set up.
fn no_key(mut settings: AppSettings) -> AppSettings {
    settings
        .post_process_api_keys
        .insert("openai".into(), "".into());
    settings
}

fn stays() -> TextGoes {
    TextGoes::default()
}

const POST_PROCESSES: Asked = Asked::Running {
    post_process: true,
    takes_vocabulary: false,
};
const PLAIN: Asked = Asked::Running {
    post_process: false,
    takes_vocabulary: false,
};
/// As it would start now, with a model that doesn't take the word lists.
const NOW: Asked = Asked::Now {
    takes_vocabulary: false,
};

struct Case {
    name: &'static str,
    settings: AppSettings,
    server: ServerSide,
    asked: Asked,
    expected: TextGoes,
}

fn case(
    name: &'static str,
    settings: AppSettings,
    offer: Option<ServerOffer>,
    asked: Asked,
    expected: TextGoes,
) -> Case {
    Case {
        name,
        settings,
        server: ServerSide {
            offer,
            heard_there: false,
        },
        asked,
        expected,
    }
}

/// `case` with the server having got the dictation's audio.
fn heard(mut case: Case) -> Case {
    case.server.heard_there = true;
    case
}

fn table() -> Vec<Case> {
    let service_offer = || Some(offer("api.danywhere.net"));
    vec![
        // ---- Speech here, no server.
        case(
            "no server, post-processed with OpenAI",
            openai(),
            None,
            POST_PROCESSES,
            from_here(openai_recipient()),
        ),
        case(
            "no server, not post-processed, no check",
            openai(),
            None,
            PLAIN,
            stays(),
        ),
        case(
            "no server, not post-processed, the check on",
            checked(openai()),
            None,
            PLAIN,
            checks(openai_recipient()),
        ),
        case(
            "no server, post-processed, the check on: no check then",
            checked(openai()),
            None,
            POST_PROCESSES,
            from_here(openai_recipient()),
        ),
        case(
            "post-processing not set up (no key): nothing is asked",
            {
                let mut settings = checked(openai());
                settings
                    .post_process_api_keys
                    .insert("openai".into(), "".into());
                settings
            },
            None,
            POST_PROCESSES,
            stays(),
        ),
        case(
            "the local model",
            checked(with_provider(
                openai(),
                LOCAL_MODEL_PROVIDER_ID,
                crate::settings::LOCAL_MODEL_BASE_URL,
            )),
            None,
            POST_PROCESSES,
            stays(),
        ),
        case(
            "Apple Intelligence",
            checked(with_provider(
                openai(),
                APPLE_INTELLIGENCE_PROVIDER_ID,
                "apple-intelligence://local",
            )),
            None,
            POST_PROCESSES,
            stays(),
        ),
        case(
            "Custom on this computer, its check too",
            checked(with_provider(
                openai(),
                CUSTOM_PROVIDER_ID,
                "http://localhost:11434/v1",
            )),
            None,
            PLAIN,
            stays(),
        ),
        case(
            "Custom at a loopback address",
            with_provider(openai(), CUSTOM_PROVIDER_ID, "http://127.0.0.2:8080/v1"),
            None,
            POST_PROCESSES,
            stays(),
        ),
        case(
            "Custom in the local network leaves this computer",
            with_provider(openai(), CUSTOM_PROVIDER_ID, "http://192.168.1.20:11434/v1"),
            None,
            POST_PROCESSES,
            from_here(Recipient::OwnAddress {
                host: "192.168.1.20".to_string(),
            }),
        ),
        case(
            "Custom elsewhere, named by its host",
            with_provider(openai(), CUSTOM_PROVIDER_ID, " https://LLM.example.org/v1 "),
            None,
            POST_PROCESSES,
            from_here(Recipient::OwnAddress {
                host: "llm.example.org".to_string(),
            }),
        ),
        case(
            "OpenRouter passes it on",
            with_provider(openai(), "openrouter", "https://openrouter.ai/api/v1"),
            None,
            POST_PROCESSES,
            from_here(Recipient::Provider {
                id: "openrouter".to_string(),
                name: "OpenRouter".to_string(),
                seat: Seat::PassesOn,
            }),
        ),
        case(
            "a provider without a country",
            with_provider(openai(), "newcomer", "https://api.newcomer.example/v1"),
            None,
            POST_PROCESSES,
            from_here(Recipient::Provider {
                id: "newcomer".to_string(),
                name: "newcomer".to_string(),
                seat: Seat::Unknown,
            }),
        ),
        // ---- DanyWhere's own service.
        case(
            "the service's own model",
            server_model(on_service(openai())),
            service_offer(),
            POST_PROCESSES,
            post_processing(TextTo::Server { server: service() }),
        ),
        case(
            "the service's own model needs no provider set up",
            {
                let mut settings = server_model(on_service(openai()));
                settings
                    .post_process_api_keys
                    .insert("openai".into(), "".into());
                settings
            },
            service_offer(),
            POST_PROCESSES,
            post_processing(TextTo::Server { server: service() }),
        ),
        case(
            "the service's own model, not post-processed, the check on: from here",
            checked(server_model(on_service(openai()))),
            service_offer(),
            PLAIN,
            checks(openai_recipient()),
        ),
        case(
            "the service's post-processing off: the provider from here",
            on_service(openai()),
            service_offer(),
            POST_PROCESSES,
            from_here(openai_recipient()),
        ),
        case(
            "the service, no session, the way back off: the text stays",
            server_model(on_service(openai())),
            None,
            POST_PROCESSES,
            stays(),
        ),
        case(
            "the service, no session, the way back on: the provider from here",
            way_back(server_model(on_service(openai()))),
            None,
            POST_PROCESSES,
            from_here(openai_recipient()),
        ),
        case(
            "the service doesn't offer the model, the way back off",
            server_model(on_service(openai())),
            Some(offers_nothing("api.danywhere.net")),
            POST_PROCESSES,
            stays(),
        ),
        case(
            "the service doesn't offer the model, the way back on",
            way_back(server_model(on_service(openai()))),
            Some(offers_nothing("api.danywhere.net")),
            POST_PROCESSES,
            from_here(openai_recipient()),
        ),
        case(
            "the way back on, but the provider isn't set up",
            {
                let mut settings = way_back(server_model(on_service(openai())));
                settings
                    .post_process_api_keys
                    .insert("openai".into(), "".into());
                settings
            },
            None,
            POST_PROCESSES,
            stays(),
        ),
        case(
            "the server switched off: the provider from here",
            {
                let mut settings = server_model(on_service(openai()));
                settings.server_enabled = false;
                settings
            },
            None,
            POST_PROCESSES,
            from_here(openai_recipient()),
        ),
        // ---- Handed on.
        case(
            "a DanyWhere server hands it on to OpenAI",
            forwarded(on_danywhere_server(openai())),
            Some(offer("trooper-frankfurt")),
            POST_PROCESSES,
            post_processing(TextTo::ServerOnTo {
                server: Recipient::Server {
                    name: "trooper-frankfurt".to_string(),
                },
                provider: openai_recipient(),
            }),
        ),
        case(
            "handing on ChatGPT's plan: only this computer asks it",
            forwarded(on_danywhere_server(chatgpt(openai()))),
            Some(offer("trooper-frankfurt")),
            POST_PROCESSES,
            from_here(Recipient::Provider {
                id: "chatgpt".to_string(),
                name: "ChatGPT (subscription)".to_string(),
                seat: Seat::Country {
                    code: "US".to_string(),
                },
            }),
        ),
        case(
            "a server that hands nothing on, the way back off",
            forwarded(on_danywhere_server(openai())),
            Some(offers_nothing("trooper-frankfurt")),
            POST_PROCESSES,
            stays(),
        ),
        // ---- Another Sharplight server.
        case(
            "another Sharplight server's own model, by its name",
            server_model(on_other_sharplight(openai())),
            Some(offer("sharplight.example")),
            POST_PROCESSES,
            post_processing(TextTo::Server {
                server: Recipient::Server {
                    name: "sharplight.example".to_string(),
                },
            }),
        ),
        case(
            "a DanyWhere server's own model, by its name",
            server_model(on_danywhere_server(openai())),
            Some(offer("trooper-frankfurt")),
            POST_PROCESSES,
            post_processing(TextTo::Server {
                server: Recipient::Server {
                    name: "trooper-frankfurt".to_string(),
                },
            }),
        ),
        // ---- The check only where there is something to check.
        case(
            "the check on, no word list has a term: nothing to check",
            checked_without_terms(openai()),
            None,
            PLAIN,
            stays(),
        ),
        case(
            "the service's own model, the check on, no term: nothing goes",
            checked_without_terms(server_model(on_service(openai()))),
            service_offer(),
            PLAIN,
            stays(),
        ),
        case(
            "the check on, a model that takes the word lists: nothing to check",
            checked(openai()),
            None,
            Asked::Running {
                post_process: false,
                takes_vocabulary: true,
            },
            stays(),
        ),
        case(
            "a model that takes the word lists, post-processed: the provider still",
            checked(openai()),
            None,
            Asked::Running {
                post_process: true,
                takes_vocabulary: true,
            },
            from_here(openai_recipient()),
        ),
        case(
            "now, on request, the check on, a model that takes the word lists",
            checked(mode(openai(), PostProcessMode::WithInstructionKey)),
            None,
            Asked::Now {
                takes_vocabulary: true,
            },
            from_here(openai_recipient()),
        ),
        case(
            "now, on request, the check on, no term",
            checked_without_terms(mode(openai(), PostProcessMode::WithInstructionKey)),
            None,
            NOW,
            from_here(openai_recipient()),
        ),
        // ---- As it would start now.
        case(
            "now, on request, the check on: either may go",
            checked(mode(openai(), PostProcessMode::WithInstructionKey)),
            None,
            NOW,
            TextGoes {
                post_processing: Some(TextTo::Provider {
                    provider: openai_recipient(),
                }),
                name_check: Some(TextTo::Provider {
                    provider: openai_recipient(),
                }),
            },
        ),
        case(
            "now, always post-processed: never the check",
            checked(mode(openai(), PostProcessMode::Always)),
            None,
            NOW,
            from_here(openai_recipient()),
        ),
        case(
            "now, never post-processed: nothing, the check neither",
            checked(mode(openai(), PostProcessMode::Never)),
            None,
            NOW,
            stays(),
        ),
        case(
            "now, on request without the check",
            mode(openai(), PostProcessMode::WithInstructionKey),
            None,
            NOW,
            from_here(openai_recipient()),
        ),
        case(
            "now, the service's model on request, the check on: two ways",
            checked(server_model(on_service(mode(
                openai(),
                PostProcessMode::WithInstructionKey,
            )))),
            service_offer(),
            NOW,
            TextGoes {
                post_processing: Some(TextTo::Server { server: service() }),
                name_check: Some(TextTo::Provider {
                    provider: openai_recipient(),
                }),
            },
        ),
        // ---- The check through the server (`word_list_check::whom`).
        case(
            "the service's own model chosen, not post-processed, the check on: the service",
            chosen(checked(server_model(on_service(openai())))),
            service_offer(),
            PLAIN,
            checks_by(TextTo::Server { server: service() }),
        ),
        heard(case(
            "the service's own model, it got the audio, the check on: the service",
            checked(server_model(on_service(openai()))),
            service_offer(),
            PLAIN,
            checks_by(TextTo::Server { server: service() }),
        )),
        case(
            "handed on, not post-processed, the check on: the server hands it on",
            checked(forwarded(on_danywhere_server(openai()))),
            Some(offer("trooper-frankfurt")),
            PLAIN,
            checks_by(TextTo::ServerOnTo {
                server: Recipient::Server {
                    name: "trooper-frankfurt".to_string(),
                },
                provider: openai_recipient(),
            }),
        ),
        case(
            "the server's model chosen, no session, the way back off: the check asks nobody",
            chosen(checked(server_model(on_service(openai())))),
            None,
            PLAIN,
            stays(),
        ),
        case(
            "the server's model chosen, no session, the way back on: OpenAI from here",
            way_back(chosen(checked(server_model(on_service(openai()))))),
            None,
            PLAIN,
            checks(openai_recipient()),
        ),
        heard(case(
            "no provider set up, the service got the audio: its preferred model",
            no_key(checked(on_service(openai()))),
            service_offer(),
            PLAIN,
            checks_by(TextTo::Server { server: service() }),
        )),
        case(
            "no provider set up, the audio stayed here: nobody",
            no_key(checked(on_service(openai()))),
            service_offer(),
            PLAIN,
            stays(),
        ),
        heard(case(
            "now, on request, the speech at the service with its model: both to the service",
            checked(server_model(on_service(mode(
                openai(),
                PostProcessMode::WithInstructionKey,
            )))),
            service_offer(),
            NOW,
            TextGoes {
                post_processing: Some(TextTo::Server { server: service() }),
                name_check: Some(TextTo::Server { server: service() }),
            },
        )),
    ]
}

#[test]
fn words_go_the_table_of_cases() {
    let mut failed = Vec::new();
    let cases = table();
    for case in &cases {
        let actual = text_goes(&case.settings, &case.server, case.asked);
        if actual != case.expected {
            failed.push(format!(
                "{}:\n  expected {:?}\n  actual   {:?}",
                case.name, case.expected, actual
            ));
        }
    }
    assert!(
        failed.is_empty(),
        "{} of {} cases failed:\n{}",
        failed.len(),
        cases.len(),
        failed.join("\n")
    );
}

#[test]
fn words_go_a_provider_s_seat() {
    let seat = |id: &str| seat_of(id);
    assert_eq!(
        seat("openai"),
        Seat::Country {
            code: "US".to_string()
        }
    );
    assert_eq!(
        seat("zai"),
        Seat::Country {
            code: "SG".to_string()
        }
    );
    assert_eq!(seat("openrouter"), Seat::PassesOn);
    assert_eq!(seat("huggingface"), Seat::PassesOn);
    assert_eq!(seat("bedrock_mantle"), Seat::ByRegion);
    // A provider the list doesn't know, and "Custom": no country.
    assert_eq!(seat("newcomer"), Seat::Unknown);
    assert_eq!(seat(CUSTOM_PROVIDER_ID), Seat::Unknown);
    // Every provider of the factory's list that leaves this computer is in
    // the list, but "Custom", whose country can't be known.
    for provider in crate::settings::default_post_process_providers() {
        if provider_recipient(&provider).is_none() || provider.id == CUSTOM_PROVIDER_ID {
            continue;
        }
        assert_ne!(seat(&provider.id), Seat::Unknown, "{}", provider.id);
    }
}

#[test]
fn words_go_danywheres_own_service_stands_in_germany() {
    assert_eq!(SERVICE_COUNTRY, Some("DE"));
}

#[test]
fn words_go_what_the_server_does_with_the_text_by_the_setting() {
    // No server, or the setting off: the server has no part.
    assert_eq!(server_post_processing(&server_model(openai())), None);
    assert_eq!(server_post_processing(&on_service(openai())), None);
    assert_eq!(
        server_post_processing(&server_model(on_service(openai()))),
        Some(ServerHands {
            to: ServerTextTo::OwnModel,
            fallback: None,
        })
    );
    assert_eq!(
        server_post_processing(&way_back(server_model(on_service(openai())))),
        Some(ServerHands {
            to: ServerTextTo::OwnModel,
            fallback: Some(openai_recipient()),
        })
    );
    assert_eq!(
        server_post_processing(&forwarded(on_danywhere_server(openai()))),
        Some(ServerHands {
            to: ServerTextTo::Provider {
                provider: openai_recipient(),
            },
            fallback: None,
        })
    );
    // ChatGPT's plan is asked from here, which the page says.
    assert_eq!(
        server_post_processing(&way_back(forwarded(on_danywhere_server(chatgpt(openai()))))),
        Some(ServerHands {
            to: ServerTextTo::NotHandedOn {
                provider: Some(Recipient::Provider {
                    id: "chatgpt".to_string(),
                    name: "ChatGPT (subscription)".to_string(),
                    seat: Seat::Country {
                        code: "US".to_string()
                    },
                }),
            },
            fallback: None,
        })
    );
    // The way back to a provider on this computer sends nothing out.
    assert_eq!(
        server_post_processing(&way_back(server_model(on_service(with_provider(
            openai(),
            CUSTOM_PROVIDER_ID,
            "http://localhost:11434/v1",
        ))))),
        Some(ServerHands {
            to: ServerTextTo::OwnModel,
            fallback: None,
        })
    );
    // Handing on a provider that isn't set up: nothing is handed on, and
    // nothing asked.
    let mut no_key = forwarded(on_danywhere_server(openai()));
    no_key
        .post_process_api_keys
        .insert("openai".into(), "".into());
    assert_eq!(
        server_post_processing(&no_key),
        Some(ServerHands {
            to: ServerTextTo::NotHandedOn { provider: None },
            fallback: None,
        })
    );
}

mod line {
    use super::*;

    fn local() -> DictationPlace {
        DictationPlace::Local {
            model: "Parakeet Ultra".to_string(),
        }
    }

    fn named(name: &str) -> LineRecipient {
        LineRecipient::Named {
            name: name.to_string(),
        }
    }

    fn other_server() -> Recipient {
        Recipient::Server {
            name: "trooper-frankfurt".to_string(),
        }
    }

    #[test]
    fn words_go_the_line_names_whom_the_text_goes_to() {
        let cases: Vec<(&str, DictationPlace, TextGoes, Vec<LineRecipient>)> = vec![
            ("all here", local(), stays(), vec![]),
            (
                "speech here, text to OpenAI",
                local(),
                from_here(openai_recipient()),
                vec![named("OpenAI")],
            ),
            (
                "speech here, the names' check at OpenAI",
                local(),
                checks(openai_recipient()),
                vec![named("OpenAI")],
            ),
            (
                "post-processing and the check at OpenAI: once",
                local(),
                TextGoes {
                    post_processing: Some(TextTo::Provider {
                        provider: openai_recipient(),
                    }),
                    name_check: Some(TextTo::Provider {
                        provider: openai_recipient(),
                    }),
                },
                vec![named("OpenAI")],
            ),
            (
                "speech and text at the service: one name",
                DictationPlace::DanywhereServer,
                post_processing(TextTo::Server { server: service() }),
                vec![],
            ),
            (
                "speech and text at another server: one name",
                DictationPlace::Server {
                    name: "trooper-frankfurt".to_string(),
                },
                post_processing(TextTo::Server {
                    server: other_server(),
                }),
                vec![],
            ),
            (
                "speech at the service, text to OpenAI from here",
                DictationPlace::DanywhereServer,
                from_here(openai_recipient()),
                vec![named("OpenAI")],
            ),
            (
                "speech at the service, which hands the text on",
                DictationPlace::DanywhereServer,
                post_processing(TextTo::ServerOnTo {
                    server: service(),
                    provider: openai_recipient(),
                }),
                vec![named("OpenAI")],
            ),
            (
                "speech here, text to the service",
                local(),
                post_processing(TextTo::Server { server: service() }),
                vec![LineRecipient::DanywhereService],
            ),
            (
                "speech here, the service hands the text on",
                local(),
                post_processing(TextTo::ServerOnTo {
                    server: service(),
                    provider: openai_recipient(),
                }),
                vec![LineRecipient::ViaDanywhereService {
                    provider: "OpenAI".to_string(),
                }],
            ),
            (
                "the server down, speech here, another server hands it on",
                DictationPlace::LocalServerDown {
                    model: "Parakeet Ultra".to_string(),
                    reason: crate::server_dictation::ServerNeeded::Unreachable,
                },
                post_processing(TextTo::ServerOnTo {
                    server: other_server(),
                    provider: openai_recipient(),
                }),
                vec![LineRecipient::ViaServer {
                    provider: "OpenAI".to_string(),
                    server: "trooper-frankfurt".to_string(),
                }],
            ),
            (
                "the service's model, the check at OpenAI: two",
                local(),
                TextGoes {
                    post_processing: Some(TextTo::Server { server: service() }),
                    name_check: Some(TextTo::Provider {
                        provider: openai_recipient(),
                    }),
                },
                vec![LineRecipient::DanywhereService, named("OpenAI")],
            ),
            (
                "speech at the service, the check there too: one name",
                DictationPlace::DanywhereServer,
                checks_by(TextTo::Server { server: service() }),
                vec![],
            ),
            (
                "speech here, the check at the service",
                local(),
                checks_by(TextTo::Server { server: service() }),
                vec![LineRecipient::DanywhereService],
            ),
            (
                "speech here, the service's model and its check: once",
                local(),
                TextGoes {
                    post_processing: Some(TextTo::Server { server: service() }),
                    name_check: Some(TextTo::Server { server: service() }),
                },
                vec![LineRecipient::DanywhereService],
            ),
            (
                "speech here, another server hands the check on",
                local(),
                checks_by(TextTo::ServerOnTo {
                    server: other_server(),
                    provider: openai_recipient(),
                }),
                vec![LineRecipient::ViaServer {
                    provider: "OpenAI".to_string(),
                    server: "trooper-frankfurt".to_string(),
                }],
            ),
            (
                "an address of one's own, by its host",
                local(),
                from_here(Recipient::OwnAddress {
                    host: "llm.example.org".to_string(),
                }),
                vec![named("llm.example.org")],
            ),
            (
                "the recordings wait, the text will go to OpenAI",
                DictationPlace::NoServerNoFiles {
                    model: "Parakeet Ultra".to_string(),
                },
                from_here(openai_recipient()),
                vec![named("OpenAI")],
            ),
        ];
        let mut failed = Vec::new();
        for (name, place, text, expected) in &cases {
            let actual = line_recipients(place, text);
            if &actual != expected {
                failed.push(format!("{name}: expected {expected:?}, actual {actual:?}"));
            }
        }
        assert!(
            failed.is_empty(),
            "{} of {} cases failed:\n{}",
            failed.len(),
            cases.len(),
            failed.join("\n")
        );
    }
}

mod sign;
