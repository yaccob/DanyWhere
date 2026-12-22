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
/// server, the check off, with the ends that don't post-process of before
/// 2026-12-16 (`end_keys::with_builtin_ends`), so "On Request" waits for a
/// request.
fn openai() -> AppSettings {
    let mut settings = crate::end_keys::with_builtin_ends(crate::settings::get_default_settings());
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
        ..Default::default()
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
        name_check: Some(to),
        ..Default::default()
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

/// `text` for a dictation as it would start now whose post-processing runs
/// only when asked ("On Request", an ordinary end without it).
fn on_request(mut text: TextGoes) -> TextGoes {
    text.post_processing_on_request = true;
    text
}

/// `text` with the profile's provider from here as the way back beside
/// the server.
fn and_back_to(mut text: TextGoes, provider: Recipient) -> TextGoes {
    text.post_processing_fallback = Some(TextTo::Provider { provider });
    text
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
            shut_out: false,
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

/// `case` with the server letting nobody in until the person signs in or
/// is let in (`ServerSide::shut_out`).
fn shut(mut case: Case) -> Case {
    case.server.shut_out = true;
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
                local_network: true,
            }),
        ),
        case(
            "Custom elsewhere, named by its host",
            with_provider(openai(), CUSTOM_PROVIDER_ID, " https://LLM.example.org/v1 "),
            None,
            POST_PROCESSES,
            from_here(Recipient::OwnAddress {
                host: "llm.example.org".to_string(),
                local_network: false,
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
            "the service, no session, the way back off: the dictation waits for one, the service",
            server_model(on_service(openai())),
            None,
            POST_PROCESSES,
            post_processing(TextTo::Server { server: service() }),
        ),
        case(
            "the service, no session, the way back on: the service, and OpenAI from here",
            way_back(server_model(on_service(openai()))),
            None,
            POST_PROCESSES,
            and_back_to(
                post_processing(TextTo::Server { server: service() }),
                openai_recipient(),
            ),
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
            "no session, the way back on, but the provider isn't set up: the service alone",
            {
                let mut settings = way_back(server_model(on_service(openai())));
                settings
                    .post_process_api_keys
                    .insert("openai".into(), "".into());
                settings
            },
            None,
            POST_PROCESSES,
            post_processing(TextTo::Server { server: service() }),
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
            on_request(from_here(openai_recipient())),
        ),
        case(
            "now, on request, the check on, no term",
            checked_without_terms(mode(openai(), PostProcessMode::WithInstructionKey)),
            None,
            NOW,
            on_request(from_here(openai_recipient())),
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
                post_processing_on_request: true,
                ..Default::default()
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
            on_request(from_here(openai_recipient())),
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
                post_processing_on_request: true,
                ..Default::default()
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
        // ---- What the line said wrongly before (the five places).
        case(
            "the service's model, the way back on: the service, and OpenAI from here",
            way_back(server_model(on_service(openai()))),
            service_offer(),
            POST_PROCESSES,
            and_back_to(
                post_processing(TextTo::Server { server: service() }),
                openai_recipient(),
            ),
        ),
        case(
            "handed on, no session: the dictation waits for one, the server hands it on",
            forwarded(on_danywhere_server(openai())),
            None,
            POST_PROCESSES,
            post_processing(TextTo::ServerOnTo {
                server: Recipient::Server {
                    name: "studio.example".to_string(),
                },
                provider: openai_recipient(),
            }),
        ),
        case(
            "another Sharplight server's model, no session: named by its host",
            server_model(on_other_sharplight(openai())),
            None,
            POST_PROCESSES,
            post_processing(TextTo::Server {
                server: Recipient::Server {
                    name: "sharplight.example".to_string(),
                },
            }),
        ),
        case(
            "the server doesn't offer the model, the way back on: OpenAI alone, nothing to the server",
            way_back(server_model(on_other_sharplight(openai()))),
            Some(offers_nothing("sharplight.example")),
            POST_PROCESSES,
            from_here(openai_recipient()),
        ),
        // ---- Signed out or not let in yet: nothing goes to the server
        //      until then, unlike a server away for a moment.
        shut(case(
            "the service's model, signed out, the way back off: stays",
            server_model(on_service(openai())),
            None,
            POST_PROCESSES,
            stays(),
        )),
        shut(case(
            "the service's model, signed out, the way back on: OpenAI from here alone",
            way_back(server_model(on_service(openai()))),
            None,
            POST_PROCESSES,
            from_here(openai_recipient()),
        )),
        shut(case(
            "handed on, the key refused: stays",
            forwarded(on_danywhere_server(openai())),
            None,
            POST_PROCESSES,
            stays(),
        )),
        shut(case(
            "the service's model, not let in, an offer still kept: stays",
            server_model(on_service(openai())),
            service_offer(),
            POST_PROCESSES,
            stays(),
        )),
        shut(case(
            "signed out, as it would start now, the way back on: OpenAI from here alone, on request",
            way_back(server_model(on_service(openai()))),
            None,
            NOW,
            on_request(from_here(openai_recipient())),
        )),
        case(
            "now, on request, an ordinary end post-processes: not on request",
            {
                let mut settings = mode(openai(), PostProcessMode::WithInstructionKey);
                for end in &mut settings.end_keys {
                    end.post_processes = true;
                }
                settings
            },
            None,
            NOW,
            from_here(openai_recipient()),
        ),
        case(
            "running, on request, asked for: not on request",
            mode(openai(), PostProcessMode::WithInstructionKey),
            None,
            POST_PROCESSES,
            from_here(openai_recipient()),
        ),
        case(
            "Custom with the scheme in capitals leaves this computer",
            with_provider(openai(), CUSTOM_PROVIDER_ID, "HTTPS://llm.example.org/v1"),
            None,
            POST_PROCESSES,
            from_here(Recipient::OwnAddress {
                host: "llm.example.org".to_string(),
                local_network: false,
            }),
        ),
        case(
            "Custom with a name and password: the host after the @",
            with_provider(
                openai(),
                CUSTOM_PROVIDER_ID,
                "https://localhost:password@llm.example.org/v1",
            ),
            None,
            POST_PROCESSES,
            from_here(Recipient::OwnAddress {
                host: "llm.example.org".to_string(),
                local_network: false,
            }),
        ),
        case(
            "Custom at an address that can't be read is never here",
            with_provider(openai(), CUSTOM_PROVIDER_ID, "llm.example.org/v1"),
            None,
            POST_PROCESSES,
            from_here(Recipient::Provider {
                id: CUSTOM_PROVIDER_ID.to_string(),
                name: "Custom".to_string(),
                seat: Seat::Unknown,
            }),
        ),
        case(
            "Amazon Bedrock, fixed to us-east-1: in the USA",
            with_provider(
                openai(),
                "bedrock_mantle",
                "https://bedrock-mantle.us-east-1.api.aws/v1",
            ),
            None,
            POST_PROCESSES,
            from_here(Recipient::Provider {
                id: "bedrock_mantle".to_string(),
                name: "AWS Bedrock (Mantle)".to_string(),
                seat: Seat::Country {
                    code: "US".to_string(),
                },
            }),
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
                post_processing_on_request: true,
                ..Default::default()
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
            code: "CN".to_string()
        }
    );
    assert_eq!(seat("openrouter"), Seat::PassesOn);
    assert_eq!(seat("huggingface"), Seat::PassesOn);
    // Its address is fixed to `us-east-1`.
    assert_eq!(
        seat("bedrock_mantle"),
        Seat::Country {
            code: "US".to_string()
        }
    );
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

    fn provider(name: &str) -> LineRecipient {
        LineRecipient::Provider {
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
                vec![provider("OpenAI")],
            ),
            (
                "speech here, the names' check at OpenAI",
                local(),
                checks(openai_recipient()),
                vec![provider("OpenAI")],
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
                    ..Default::default()
                },
                vec![provider("OpenAI")],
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
                vec![provider("OpenAI")],
            ),
            (
                "speech at the service, which hands the text on",
                DictationPlace::DanywhereServer,
                post_processing(TextTo::ServerOnTo {
                    server: service(),
                    provider: openai_recipient(),
                }),
                vec![provider("OpenAI")],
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
                    ..Default::default()
                },
                vec![LineRecipient::DanywhereService, provider("OpenAI")],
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
                    ..Default::default()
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
                    local_network: false,
                }),
                vec![named("llm.example.org")],
            ),
            (
                "on request: OpenAI on request",
                local(),
                on_request(from_here(openai_recipient())),
                vec![LineRecipient::OnRequest {
                    to: Box::new(provider("OpenAI")),
                }],
            ),
            (
                "on request, the check at OpenAI in any case: OpenAI plainly",
                local(),
                on_request(TextGoes {
                    post_processing: Some(TextTo::Provider {
                        provider: openai_recipient(),
                    }),
                    name_check: Some(TextTo::Provider {
                        provider: openai_recipient(),
                    }),
                    ..Default::default()
                }),
                vec![provider("OpenAI")],
            ),
            (
                "speech here, the service's model and the way back: the service alone",
                local(),
                and_back_to(
                    post_processing(TextTo::Server { server: service() }),
                    openai_recipient(),
                ),
                vec![LineRecipient::DanywhereService],
            ),
            (
                "speech at the service, its model and the way back: nobody besides the service",
                DictationPlace::DanywhereServer,
                and_back_to(
                    post_processing(TextTo::Server { server: service() }),
                    openai_recipient(),
                ),
                vec![],
            ),
            (
                "the recordings wait, the text will go to OpenAI",
                DictationPlace::NoServerNoFiles {
                    model: "Parakeet Ultra".to_string(),
                },
                from_here(openai_recipient()),
                vec![provider("OpenAI")],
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

/// The sentence below the choice of the provider
/// (`get_post_process_goes`): who really gets the text with what is set
/// now, the server where it does the post-processing instead of the
/// provider on the page, and the way back only where it is on.
#[test]
fn words_go_the_page_post_process_names_who_really_gets_the_text() {
    let local = |settings: AppSettings| {
        with_provider(
            settings,
            LOCAL_MODEL_PROVIDER_ID,
            crate::settings::LOCAL_MODEL_BASE_URL,
        )
    };
    let goes = |to: Option<TextTo>, fallback: Option<TextTo>| PostProcessGoes {
        to,
        fallback,
        not_now: None,
    };
    let cases: Vec<(&str, AppSettings, Option<ServerOffer>, PostProcessGoes)> = vec![
        (
            "OpenAI, no server",
            openai(),
            None,
            goes(
                Some(TextTo::Provider {
                    provider: openai_recipient(),
                }),
                None,
            ),
        ),
        (
            "the local model, no server: stays",
            local(openai()),
            None,
            goes(None, None),
        ),
        (
            "the service's model, the local model beside it: the service",
            local(server_model(on_service(openai()))),
            Some(offer("api.danywhere.net")),
            goes(Some(TextTo::Server { server: service() }), None),
        ),
        (
            "the service's model, OpenAI on the page, the way back off: the service alone",
            server_model(on_service(openai())),
            Some(offer("api.danywhere.net")),
            goes(Some(TextTo::Server { server: service() }), None),
        ),
        (
            "the service's model, OpenAI on the page, the way back on: OpenAI if it can't",
            way_back(server_model(on_service(openai()))),
            Some(offer("api.danywhere.net")),
            goes(
                Some(TextTo::Server { server: service() }),
                Some(TextTo::Provider {
                    provider: openai_recipient(),
                }),
            ),
        ),
        (
            "handed on: the server, and OpenAI behind it",
            forwarded(on_danywhere_server(openai())),
            Some(offer("trooper-frankfurt")),
            goes(
                Some(TextTo::ServerOnTo {
                    server: Recipient::Server {
                        name: "trooper-frankfurt".to_string(),
                    },
                    provider: openai_recipient(),
                }),
                None,
            ),
        ),
        (
            "the service's model, no session yet: the service",
            server_model(on_service(openai())),
            None,
            goes(Some(TextTo::Server { server: service() }), None),
        ),
        (
            "OpenAI without a key yet: where it will go once set up",
            no_key(openai()),
            None,
            goes(
                Some(TextTo::Provider {
                    provider: openai_recipient(),
                }),
                None,
            ),
        ),
    ];
    let mut failed = Vec::new();
    for (name, settings, offer, expected) in &cases {
        let actual = post_process_goes(settings, offer.as_ref(), false);
        if &actual != expected {
            failed.push(format!(
                "{name}:\n  expected {expected:?}\n  actual   {actual:?}"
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

/// The table of what each place says, one line per case: the page Post
/// Process (`post_process_goes`), the page Server
/// (`server_post_processing`), the page Word Lists
/// (`word_list_check::CheckAsks`), and the menu bar's and the footer's
/// line (`line_recipients`, which both render with the same texts). In no
/// line may two of them disagree: whom one names for post-processing or
/// the check, the others name too. `cargo test … words_go_every_place_says_the_same
/// -- --nocapture` prints the table.
#[test]
fn words_go_every_place_says_the_same() {
    use crate::word_list_check::CheckAsks;
    let name = |recipient: &Recipient| match recipient {
        Recipient::Provider { name, .. } | Recipient::Server { name } => name.clone(),
        Recipient::OwnAddress { host, .. } => host.clone(),
        Recipient::DanywhereService { .. } => "DanyWhere's server".to_string(),
    };
    let names_of = |to: &TextTo| -> Vec<String> {
        match to {
            TextTo::Provider { provider } => vec![name(provider)],
            TextTo::Server { server } => vec![name(server)],
            TextTo::ServerOnTo { server, provider } => vec![name(server), name(provider)],
        }
    };
    let said = |to: &Option<TextTo>| {
        to.as_ref()
            .map_or("here".to_string(), |to| names_of(to).join(" → "))
    };
    let line_name = |recipient: &LineRecipient| -> String {
        fn of(recipient: &LineRecipient) -> String {
            match recipient {
                LineRecipient::Provider { name } | LineRecipient::Named { name } => name.clone(),
                LineRecipient::DanywhereService => "DanyWhere's server".to_string(),
                LineRecipient::ViaDanywhereService { provider } => {
                    format!("{provider} via DanyWhere's server")
                }
                LineRecipient::ViaServer { provider, server } => format!("{provider} via {server}"),
                LineRecipient::OnRequest { to } => format!("{} on request", of(to)),
            }
        }
        of(recipient)
    };
    let local = || DictationPlace::Local {
        model: "Parakeet".to_string(),
    };
    let service_offer = || Some(offer("api.danywhere.net"));
    let cases: Vec<(&str, AppSettings, Option<ServerOffer>, DictationPlace)> = vec![
        (
            "OpenAI, no server",
            mode(openai(), PostProcessMode::Always),
            None,
            local(),
        ),
        (
            "OpenAI on request, no server",
            mode(openai(), PostProcessMode::WithInstructionKey),
            None,
            local(),
        ),
        (
            "OpenAI and the check, on request",
            checked(mode(openai(), PostProcessMode::WithInstructionKey)),
            None,
            local(),
        ),
        (
            "the local model",
            mode(
                with_provider(
                    openai(),
                    LOCAL_MODEL_PROVIDER_ID,
                    crate::settings::LOCAL_MODEL_BASE_URL,
                ),
                PostProcessMode::Always,
            ),
            None,
            local(),
        ),
        (
            "Custom in the local network",
            mode(
                with_provider(openai(), CUSTOM_PROVIDER_ID, "http://192.168.1.20:11434/v1"),
                PostProcessMode::Always,
            ),
            None,
            local(),
        ),
        (
            "Custom, scheme in capitals",
            mode(
                with_provider(openai(), CUSTOM_PROVIDER_ID, "HTTPS://llm.example.org/v1"),
                PostProcessMode::Always,
            ),
            None,
            local(),
        ),
        (
            "the service's model, the local model on the page",
            mode(
                server_model(on_service(with_provider(
                    openai(),
                    LOCAL_MODEL_PROVIDER_ID,
                    crate::settings::LOCAL_MODEL_BASE_URL,
                ))),
                PostProcessMode::Always,
            ),
            service_offer(),
            DictationPlace::DanywhereServer,
        ),
        (
            "the service's model, speech here",
            mode(server_model(on_service(openai())), PostProcessMode::Always),
            service_offer(),
            local(),
        ),
        (
            "the service's model, the way back on",
            mode(
                way_back(server_model(on_service(openai()))),
                PostProcessMode::Always,
            ),
            service_offer(),
            local(),
        ),
        (
            "the service's model, no session yet",
            mode(server_model(on_service(openai())), PostProcessMode::Always),
            None,
            local(),
        ),
        (
            "the service's model, no session, the way back on",
            mode(
                way_back(server_model(on_service(openai()))),
                PostProcessMode::Always,
            ),
            None,
            local(),
        ),
        (
            "a DanyWhere server hands on to OpenAI",
            mode(
                forwarded(on_danywhere_server(openai())),
                PostProcessMode::Always,
            ),
            Some(offer("trooper-frankfurt")),
            local(),
        ),
        (
            "handed on, the check on, on request",
            checked(chosen(forwarded(on_danywhere_server(openai())))),
            Some(offer("trooper-frankfurt")),
            local(),
        ),
        (
            "the service doesn't offer the model, the way back on",
            mode(
                way_back(server_model(on_service(openai()))),
                PostProcessMode::Always,
            ),
            Some(offers_nothing("api.danywhere.net")),
            local(),
        ),
        (
            "the service's model chosen, the check on, on request",
            checked(chosen(server_model(on_service(openai())))),
            service_offer(),
            local(),
        ),
        (
            "Amazon Bedrock",
            mode(
                with_provider(
                    openai(),
                    "bedrock_mantle",
                    "https://bedrock-mantle.us-east-1.api.aws/v1",
                ),
                PostProcessMode::Always,
            ),
            None,
            local(),
        ),
    ];
    // Signed out or not let in yet: nothing goes to the server until then.
    let shut_cases: Vec<(&str, AppSettings, Option<ServerOffer>, DictationPlace)> = vec![
        (
            "signed out, the service's model",
            mode(server_model(on_service(openai())), PostProcessMode::Always),
            None,
            local(),
        ),
        (
            "signed out, the service's model, the way back on",
            mode(
                way_back(server_model(on_service(openai()))),
                PostProcessMode::Always,
            ),
            None,
            local(),
        ),
        (
            "signed out, the service's model, the local model on the page",
            mode(
                server_model(on_service(with_provider(
                    openai(),
                    LOCAL_MODEL_PROVIDER_ID,
                    crate::settings::LOCAL_MODEL_BASE_URL,
                ))),
                PostProcessMode::Always,
            ),
            None,
            local(),
        ),
    ];
    let cases: Vec<(&str, AppSettings, Option<ServerOffer>, DictationPlace, bool)> = cases
        .into_iter()
        .map(|(case, settings, offer, place)| (case, settings, offer, place, false))
        .chain(
            shut_cases
                .into_iter()
                .map(|(case, settings, offer, place)| (case, settings, offer, place, true)),
        )
        .collect();
    // The two texts that speak of the provider on the page alone, as the
    // window shows them: the badge beside the provider
    // (`ProviderLocationBadge.tsx`, its hint) and the card of the local
    // model in the setup (`ConnectedCard.tsx`, only for the local model).
    let english: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../src/i18n/locales/en/translation.json"
    )))
    .expect("the English locale");
    let text = |path: &str| -> String {
        path.split('.')
            .fold(&english, |value, key| &value[key])
            .as_str()
            .unwrap_or_else(|| panic!("no text at {path}"))
            .to_string()
    };
    let badge_text = |settings: &AppSettings| -> String {
        let here = settings
            .active_post_process_provider()
            .is_some_and(|provider| provider_recipient(provider).is_none());
        text(if here {
            "settings.postProcessing.api.provider.location.localHint"
        } else {
            "settings.postProcessing.api.provider.location.cloudHint"
        })
    };
    let card_text = |settings: &AppSettings| -> String {
        if settings.post_process_provider_id == LOCAL_MODEL_PROVIDER_ID {
            text("settings.postProcessing.setup.local.connectedBody")
        } else {
            "—".to_string()
        }
    };
    // What such a text says of where a dictation's text goes: that it stays
    // here, that it goes to the provider on the page, or nothing (it speaks
    // of the provider alone).
    let claim_of = |said: &str| -> Option<&'static str> {
        let lower = said.to_lowercase();
        let of_the_text = lower.contains("text") || lower.contains("dictation");
        if !of_the_text {
            None
        } else if lower.contains("stay") || lower.contains("doesn't leave") {
            Some("stays")
        } else {
            Some("to the provider")
        }
    };
    let mut rows = vec![
        "| Case | Post-Processing page | Server page | Word Lists | Menu bar and footer | Badge beside the provider | Card of the local model |"
            .to_string(),
        "|---|---|---|---|---|---|---|".to_string(),
    ];
    let mut failed = Vec::new();
    for (case, settings, offer, place, shut_out) in &cases {
        let server = ServerSide {
            offer: offer.clone(),
            heard_there: speech_at_server(place),
            shut_out: *shut_out,
        };
        let page = post_process_goes(settings, offer.as_ref(), *shut_out);
        let hands = server_post_processing(settings);
        let asks = CheckAsks::of(settings, &server);
        let now = text_goes(
            settings,
            &server,
            Asked::Now {
                takes_vocabulary: false,
            },
        );
        let line = line_recipients(place, &now);
        // The sentence one sees when pointing at the line adds the way back.
        let back = line_fallback(place, &now);
        let line_text = match &back {
            Some(back) => format!(
                "{} (pointing: if it can't, {})",
                line.iter().map(line_name).collect::<Vec<_>>().join(", "),
                line_name(back)
            ),
            None => line.iter().map(line_name).collect::<Vec<_>>().join(", "),
        };
        let page_text = match (&page.not_now, &page.fallback) {
            (Some(why), _) => format!("not post-processed now: {why:?}"),
            (None, fallback) => match fallback {
                Some(fallback) => format!(
                    "{}; if it can't: {}",
                    said(&page.to),
                    said(&Some(fallback.clone()))
                ),
                None => said(&page.to),
            },
        };
        let server_text = match &hands {
            None => "—".to_string(),
            Some(hands) => {
                let to = match &hands.to {
                    ServerTextTo::OwnModel => "its own model".to_string(),
                    ServerTextTo::Provider { provider } => {
                        format!("hands on to {}", name(provider))
                    }
                    ServerTextTo::NotHandedOn { provider } => format!(
                        "hands nothing on: {}",
                        provider.as_ref().map_or("here".to_string(), name)
                    ),
                };
                match &hands.fallback {
                    Some(fallback) => format!("{to}; way back: {}", name(fallback)),
                    None => to,
                }
            }
        };
        let asks_text = match &asks {
            CheckAsks::Provider { provider_id } => format!("provider {provider_id}"),
            CheckAsks::Server {
                name, provider_id, ..
            } => match provider_id {
                Some(provider) => format!("server {name} → {provider}"),
                None => format!("server {name}"),
            },
            CheckAsks::Never => "never".to_string(),
            CheckAsks::Unsupported { provider_id } => format!("unsupported {provider_id}"),
            CheckAsks::Missing => "nobody".to_string(),
            CheckAsks::ServerCantCheck { name, provider_id } => {
                format!("nobody: {name} too old beside {provider_id}")
            }
        };
        let badge = badge_text(settings);
        let card = card_text(settings);
        rows.push(format!(
            "| {case} | {page_text} | {server_text} | {asks_text} | {} | {badge} | {card} |",
            if line_text.is_empty() {
                "here"
            } else {
                &line_text
            }
        ));

        // 0. The badge and the card say nothing of the dictation's text
        //    that the page's sentence contradicts.
        let text_goes_out = page.to.is_some() || page.fallback.is_some();
        let to_the_provider = matches!(page.to, Some(TextTo::Provider { .. }));
        for (what, said) in [("badge", &badge), ("card", &card)] {
            match claim_of(said) {
                Some("stays") if text_goes_out => failed.push(format!(
                    "{case}: the {what} says the text stays, the page {page_text}"
                )),
                Some("to the provider") if !to_the_provider => failed.push(format!(
                    "{case}: the {what} says the text goes to the provider, the page {page_text}"
                )),
                _ => {}
            }
        }

        // 1. Whoever the page Post Process names for a dictation that
        //    post-processes, the line names (the speech's server once).
        let line_names: Vec<String> = line.iter().chain(back.iter()).map(line_name).collect();
        let named_in_line = |who: &str| {
            line_names.iter().any(|named| named.contains(who))
                || (speech_at_server(place) && matches!(who, "DanyWhere's server"))
        };
        if settings.post_process_mode.allows() {
            for to in [&page.to, &page.fallback].into_iter().flatten() {
                for who in names_of(to) {
                    if !named_in_line(&who) {
                        failed.push(format!("{case}: the page names {who}, the line doesn't"));
                    }
                }
            }
            // And the line names nobody for post-processing whom the page
            // doesn't.
            let page_names: Vec<String> = [&page.to, &page.fallback]
                .into_iter()
                .flatten()
                .flat_map(names_of)
                .collect();
            for to in [&now.post_processing, &now.post_processing_fallback]
                .into_iter()
                .flatten()
            {
                for who in names_of(to) {
                    if !page_names.contains(&who) {
                        failed.push(format!("{case}: the line names {who}, the page doesn't"));
                    }
                }
            }
        }
        // 2. The page Server says what the page Post Process says of the
        //    server's part, where a session tells what it offers.
        if let (Some(hands), Some(_)) = (&hands, offer) {
            match (&hands.to, &page.to) {
                (ServerTextTo::OwnModel, Some(TextTo::Server { .. }))
                | (ServerTextTo::Provider { .. }, Some(TextTo::ServerOnTo { .. })) => {
                    let back = hands.fallback.as_ref().map(name);
                    let page_back = page.fallback.as_ref().map(|to| names_of(to).join(""));
                    if back != page_back {
                        failed.push(format!(
                            "{case}: the way back: page Server {back:?}, page Post Process {page_back:?}"
                        ));
                    }
                }
                (_, Some(TextTo::Server { .. }) | Some(TextTo::ServerOnTo { .. })) => {
                    failed.push(format!("{case}: the page Server says {server_text}, the page Post Process {page_text}"));
                }
                _ => {}
            }
        }
        // 3. Whom Word Lists names for the check is whom the line names for
        //    it.
        let check = text_goes(
            settings,
            &server,
            Asked::Running {
                post_process: false,
                takes_vocabulary: false,
            },
        )
        .name_check;
        if settings.word_list_llm_check && settings.post_process_mode != PostProcessMode::Always {
            let agrees = matches!(
                (&asks, &check),
                (
                    CheckAsks::Provider { .. },
                    Some(TextTo::Provider { .. }) | None
                ) | (
                    CheckAsks::Server {
                        provider_id: None,
                        ..
                    },
                    Some(TextTo::Server { .. }),
                ) | (
                    CheckAsks::Server {
                        provider_id: Some(_),
                        ..
                    },
                    Some(TextTo::ServerOnTo { .. }),
                ) | (CheckAsks::Missing | CheckAsks::Never, None)
            );
            if !agrees {
                failed.push(format!(
                    "{case}: Word Lists says {asks_text}, the check goes {check:?}"
                ));
            }
            for who in check.iter().flat_map(names_of) {
                if !named_in_line(&who) {
                    failed.push(format!(
                        "{case}: the check goes to {who}, the line doesn't say so"
                    ));
                }
            }
        }
    }
    println!("{}", rows.join("\n"));
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

mod check_names;
mod sign;
mod way_back;

/// A Sharplight server of one's own that asks for no key: without a
/// sign-in and without a key the app sends its requests all the same, and
/// the server takes them. Nothing shuts the person out until the server
/// refuses (`server_dictation::shut_out`), so the page and the line name
/// the server that gets the text.
#[test]
fn words_go_an_open_server_without_a_key_gets_the_text() {
    use crate::server_dictation::{shut_out, ServerCredential};
    let settings = server_model(on_other_sharplight(openai()));
    let shut = shut_out(None, ServerCredential::Nothing);
    let server_named = Some(TextTo::Server {
        server: Recipient::Server {
            name: "sharplight.example".to_string(),
        },
    });
    let page = post_process_goes(&settings, Some(&offer("sharplight.example")), shut);
    let line = text_goes(
        &settings,
        &ServerSide {
            offer: Some(offer("sharplight.example")),
            heard_there: false,
            shut_out: shut,
        },
        POST_PROCESSES,
    );
    let mut wrong = Vec::new();
    if page.to != server_named || page.not_now.is_some() {
        wrong.push(format!("page: {page:?}"));
    }
    if line.post_processing != server_named {
        wrong.push(format!("line: {line:?}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn with_the_server_out_of_reach_the_line_names_the_way_back_too() {
    let text = TextGoes {
        post_processing: Some(TextTo::Server { server: service() }),
        post_processing_fallback: Some(TextTo::Provider {
            provider: openai_recipient(),
        }),
        ..Default::default()
    };
    let both = vec![
        LineRecipient::DanywhereService,
        LineRecipient::Provider {
            name: "OpenAI".to_string(),
        },
    ];
    let reason = crate::server_dictation::ServerNeeded::Unreachable;
    for down in [
        DictationPlace::LocalServerDown {
            model: "Parakeet Ultra".to_string(),
            reason,
        },
        DictationPlace::WaitsInHistory { reason },
    ] {
        assert_eq!(line_recipients(&down, &text), both, "{down:?}");
        // Named already, so the sentence one sees when pointing adds nothing.
        assert_eq!(line_fallback(&down, &text), None, "{down:?}");
    }
    // With the server there the line names it alone.
    let there = DictationPlace::Local {
        model: "Parakeet Ultra".to_string(),
    };
    assert_eq!(line_recipients(&there, &text), both[..1]);
    assert_eq!(line_fallback(&there, &text), Some(both[1].clone()));
}
