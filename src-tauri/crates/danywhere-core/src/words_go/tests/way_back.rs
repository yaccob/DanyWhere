//! The way back and a server that can't: the line leaves the provider of
//! the way back to the sentence one sees when pointing at it, and the page
//! says when nobody post-processes now, and why.

use super::*;

/// The way back is no recipient the line names: OpenAI gets the text
/// only where the server can't. The sentence one sees when pointing at the
/// line adds it ([`line_fallback`]), unless the line names it already.
#[test]
fn words_go_the_line_leaves_the_way_back_to_the_sentence_when_pointing() {
    let local = || DictationPlace::Local {
        model: "Parakeet".to_string(),
    };
    let openai_named = || LineRecipient::Provider {
        name: "OpenAI".to_string(),
    };
    let with_service = and_back_to(
        post_processing(TextTo::Server { server: service() }),
        openai_recipient(),
    );
    let cases: Vec<(&str, DictationPlace, TextGoes, Option<LineRecipient>)> = vec![
        (
            "speech here, the service's model, the way back on: OpenAI if it can't",
            local(),
            with_service.clone(),
            Some(openai_named()),
        ),
        (
            "speech at the service, its model, the way back on: OpenAI if it can't",
            DictationPlace::DanywhereServer,
            with_service.clone(),
            Some(openai_named()),
        ),
        (
            "the way back off: nothing to add",
            local(),
            post_processing(TextTo::Server { server: service() }),
            None,
        ),
        (
            "the check goes to OpenAI in any case: the line names it already",
            local(),
            TextGoes {
                name_check: Some(TextTo::Provider {
                    provider: openai_recipient(),
                }),
                ..with_service.clone()
            },
            None,
        ),
        (
            "the way back on request: on request too",
            local(),
            on_request(with_service.clone()),
            Some(LineRecipient::OnRequest {
                to: Box::new(openai_named()),
            }),
        ),
        (
            "OpenAI from here, no server: nothing to add",
            local(),
            from_here(openai_recipient()),
            None,
        ),
    ];
    let mut failed = Vec::new();
    for (name, place, text, expected) in &cases {
        let actual = line_fallback(place, text);
        if &actual != expected {
            failed.push(format!("{name}: expected {expected:?}, actual {actual:?}"));
        }
        // And the line itself never names the way back's provider for it.
        if let Some(back) = &text.post_processing_fallback {
            let back = line_recipient(back, false);
            let line = line_recipients(place, text);
            if text.name_check.is_none() && line.iter().any(|named| Some(named) == back.as_ref()) {
                failed.push(format!("{name}: the line names the way back {line:?}"));
            }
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

/// Where the server was to post-process and nobody can now, the sentence
/// below the choice of the provider says that the dictation isn't
/// post-processed now, and why, never that it stays here for
/// post-processing.
#[test]
fn words_go_the_page_says_when_nothing_post_processes_and_why() {
    let service_server = || service();
    let cases: Vec<(
        &str,
        AppSettings,
        Option<ServerOffer>,
        bool,
        PostProcessGoes,
    )> = vec![
        (
            "the service doesn't offer the model, the way back off",
            server_model(on_service(openai())),
            Some(offers_nothing("api.danywhere.net")),
            false,
            PostProcessGoes {
                not_now: Some(NotPostProcessed::NotOffered {
                    server: service_server(),
                }),
                ..Default::default()
            },
        ),
        (
            "another server hands nothing on, the way back off",
            forwarded(on_danywhere_server(openai())),
            Some(offers_nothing("trooper-frankfurt")),
            false,
            PostProcessGoes {
                not_now: Some(NotPostProcessed::NotHandedOn {
                    server: Recipient::Server {
                        name: "trooper-frankfurt".to_string(),
                    },
                }),
                ..Default::default()
            },
        ),
        (
            "the service doesn't offer the model, the way back on: OpenAI",
            way_back(server_model(on_service(openai()))),
            Some(offers_nothing("api.danywhere.net")),
            false,
            PostProcessGoes {
                to: Some(TextTo::Provider {
                    provider: openai_recipient(),
                }),
                ..Default::default()
            },
        ),
        (
            "signed out, the way back off: not until the sign-in",
            server_model(on_service(openai())),
            None,
            true,
            PostProcessGoes {
                not_now: Some(NotPostProcessed::ShutOut {
                    server: service_server(),
                }),
                ..Default::default()
            },
        ),
        (
            "signed out, the way back on: OpenAI from here",
            way_back(server_model(on_service(openai()))),
            None,
            true,
            PostProcessGoes {
                to: Some(TextTo::Provider {
                    provider: openai_recipient(),
                }),
                ..Default::default()
            },
        ),
        (
            "away for a moment (no session, not shut out): the service, it waits",
            server_model(on_service(openai())),
            None,
            false,
            PostProcessGoes {
                to: Some(TextTo::Server {
                    server: service_server(),
                }),
                ..Default::default()
            },
        ),
        (
            "the local model, no server: stays, and is post-processed",
            with_provider(
                openai(),
                LOCAL_MODEL_PROVIDER_ID,
                crate::settings::LOCAL_MODEL_BASE_URL,
            ),
            None,
            false,
            PostProcessGoes::default(),
        ),
        (
            "no server in use, shut out means nothing: OpenAI",
            openai(),
            None,
            true,
            PostProcessGoes {
                to: Some(TextTo::Provider {
                    provider: openai_recipient(),
                }),
                ..Default::default()
            },
        ),
    ];
    let mut failed = Vec::new();
    for (name, settings, offer, shut_out, expected) in &cases {
        let actual = post_process_goes(settings, offer.as_ref(), *shut_out);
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
