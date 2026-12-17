//! DanyWhere: every way a text goes to a provider while the overlay shows
//! signs, through the app's fakes: a dictation, a redo at its end, a redo
//! outside one and a redo beside one that runs, also once that one's end
//! decided its text, which stays here or goes to a provider; a redo that only
//! post-processes again and one that transcribes again; a model here and
//! one only the server has; a link that holds, breaks before the transcript
//! and breaks after it. Wherever a request with text goes to a provider,
//! ➤ named that provider before and still stands: a missing sign is worse
//! than one too many. Only where the dictation beside the redo sends its
//! own text out too, once its end decided it, ➤ names the dictation's
//! provider rather than the redo's: the overlay shows the dictation then.

use crate::profile_redo::testing::FakeRedo;

use super::sign::{
    board, dictating, into_mail, names_openai, on_server, to_openai, transcribed_with,
    written_by_server, HERE,
};
use super::*;
use crate::server_sign::told::testing::SignBoard;
use crate::server_sign::{Holder, SignRun};
use crate::speech_server::ServerDown;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    Dictation,
    RedoAtEnd,
    RedoOutside,
    RedoBeside,
    /// Beside a dictation whose end decided that its text stays here.
    RedoBesideDecidedHere,
    /// Beside a dictation whose end decided that its text goes to
    /// Anthropic.
    RedoBesideDecidedSent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plan {
    PostProcessOnly,
    Transcribe,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Model {
    Here,
    ServerOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Link {
    Holds,
    BreaksBeforeTranscript,
    BreaksAfterTranscript,
}

fn model_id(model: Model) -> String {
    match model {
        Model::Here => HERE.to_string(),
        Model::ServerOnly => on_server(),
    }
}

fn other(model: Model) -> Model {
    match model {
        Model::Here => Model::ServerOnly,
        Model::ServerOnly => Model::Here,
    }
}

/// The link breaks, and the tray looks at the signs.
fn breaks(board: &SignBoard, ports: &FakeRedo) {
    board.link.down_for(ServerDown::Unreachable);
    ports.surface.look_at_sign();
}

/// The signs told last when each request with text went to OpenAI.
type Requests = Vec<Option<crate::server_sign::Signs>>;

/// A dictation with `model`, post-processed with OpenAI from this
/// computer: its request goes out once its transcript is in.
fn dictation(model: Model, link: Link) -> Requests {
    let settings = to_openai(&model_id(model), &model_id(model));
    let board = board();
    if model == Model::ServerOnly {
        board.held_by(Holder::Server {
            model_id: model_id(model),
            name: Some(crate::speech_server::testing::SERVER_NAME.to_string()),
            runs_here: false,
        });
    }
    let (ports, _) = into_mail(&settings, &board);
    ports.surface.set_dictation_profile(
        &settings,
        None,
        Some(SignRun::dictation(&settings, Some(true))),
    );
    let told = ports.surface.state().server_sign();
    let session = ports.surface.state().sessions().current();
    told.decide_text(session, true, &*board);
    if link == Link::BreaksBeforeTranscript {
        breaks(&board, &ports);
        if model == Model::ServerOnly {
            // No transcript: the recording waits in History, and nothing
            // goes to a provider.
            return Vec::new();
        }
    }
    let written = (model == Model::ServerOnly).then(written_by_server);
    told.decide_name_check(session, false, written.as_ref(), &*board);
    if link == Link::BreaksAfterTranscript {
        breaks(&board, &ports);
    }
    vec![board.signs().last().cloned()]
}

/// A redo `way` into Mail, whose profile post-processes with OpenAI from
/// this computer and transcribes with `model`; `plan`: whether the last
/// dictation was made with the same model (only post-processing again) or
/// with the other one (transcribing again).
fn redo(way: Way, plan: Plan, model: Model, link: Link) -> Requests {
    let made_with = match plan {
        Plan::PostProcessOnly => model,
        Plan::Transcribe => other(model),
    };
    let mut settings = to_openai(&model_id(made_with), &model_id(model));
    if way == Way::RedoBesideDecidedSent {
        // The dictation, in the defaults, post-processes with Anthropic;
        // Mail keeps OpenAI.
        settings.post_process_provider_id = "anthropic".to_string();
        settings
            .post_process_models
            .insert("anthropic".to_string(), "claude-haiku-5-5".to_string());
        settings
            .post_process_api_keys
            .insert("anthropic".to_string(), "sk-test".to_string());
    }
    let board = board();
    let (mut ports, e) = into_mail(&settings, &board);
    match way {
        Way::RedoAtEnd => {
            // The dictation it ends, whose transcript is in.
            ports.surface.set_dictation_profile(
                &settings,
                None,
                Some(SignRun::dictation(&settings, Some(true))),
            );
            let written = (made_with == Model::ServerOnly).then(written_by_server);
            ports.surface.state().server_sign().decide_name_check(
                ports.surface.state().sessions().current(),
                false,
                written.as_ref(),
                &*board,
            );
        }
        Way::RedoBeside => dictating(&ports, &settings),
        Way::RedoBesideDecidedHere | Way::RedoBesideDecidedSent => {
            dictating(&ports, &settings);
            ports.surface.state().server_sign().decide_text(
                ports.surface.state().sessions().current(),
                way == Way::RedoBesideDecidedSent,
                &*board,
            );
        }
        Way::Dictation | Way::RedoOutside => {}
    }
    match link {
        Link::Holds => {}
        Link::BreaksBeforeTranscript => {
            breaks(&board, &ports);
            if plan == Plan::Transcribe && model == Model::ServerOnly {
                ports.transcription_fails = true;
            }
        }
        Link::BreaksAfterTranscript => {
            let board = board.clone();
            *ports.before_post_process.lock().unwrap() =
                Some(Box::new(move |ports: &FakeRedo| breaks(&board, ports)));
        }
    }
    if plan == Plan::Transcribe
        && model == Model::ServerOnly
        && link != Link::BreaksBeforeTranscript
    {
        ports.heard_by = Some(written_by_server());
    }
    let inserted = match way {
        Way::RedoAtEnd => for_insert(&ports, &e, &settings, &|_| {}),
        _ => for_insert_outside_dictation(&ports, &e),
    };
    assert!(inserted.is_some(), "choosing by application");
    let transcribed = transcribed_with(&ports);
    match plan {
        Plan::PostProcessOnly => assert_eq!(transcribed, Vec::<String>::new()),
        Plan::Transcribe => assert_eq!(transcribed, [model_id(model)]),
    }
    ports.signs_at_requests()
}

#[test]
fn every_request_to_a_provider_has_its_arrow() {
    let mut cases = 0;
    for way in [
        Way::Dictation,
        Way::RedoAtEnd,
        Way::RedoOutside,
        Way::RedoBeside,
        Way::RedoBesideDecidedHere,
        Way::RedoBesideDecidedSent,
    ] {
        for plan in [Plan::PostProcessOnly, Plan::Transcribe] {
            if way == Way::Dictation && plan == Plan::Transcribe {
                // A dictation transcribes once.
                continue;
            }
            for model in [Model::Here, Model::ServerOnly] {
                for link in [
                    Link::Holds,
                    Link::BreaksBeforeTranscript,
                    Link::BreaksAfterTranscript,
                ] {
                    let requests = match way {
                        Way::Dictation => dictation(model, link),
                        _ => redo(way, plan, model, link),
                    };
                    let case = format!("{way:?}, {plan:?}, {model:?}, {link:?}");
                    // Only a recording that has no transcript sends nothing.
                    let transcript_lost = model == Model::ServerOnly
                        && link == Link::BreaksBeforeTranscript
                        && (way == Way::Dictation || plan == Plan::Transcribe);
                    assert_eq!(requests.is_empty(), transcript_lost, "{case}");
                    for signs in requests {
                        let sent = signs.as_ref().and_then(|signs| signs.text.sent.as_ref());
                        // The dictation beside the redo was made with
                        // the model it ran (`plan`); one only the server
                        // has waits in History once the link broke, and
                        // its text goes nowhere then.
                        let made_with = match plan {
                            Plan::PostProcessOnly => model,
                            Plan::Transcribe => other(model),
                        };
                        let dictation_waits = made_with == Model::ServerOnly && link != Link::Holds;
                        if way == Way::RedoBesideDecidedSent && !dictation_waits {
                            // The dictation's text goes out as well, and
                            // its end decided it: the dictation's ➤ stands.
                            assert!(
                                sent.is_some_and(names_anthropic),
                                "{case}: the dictation's ➤ isn't shown under {signs:?}"
                            );
                        } else {
                            assert!(
                                sent.is_some_and(names_openai),
                                "{case}: a request to OpenAI went out under {signs:?}"
                            );
                        }
                    }
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 66);
}

fn names_anthropic(sent: &crate::words_go::SentText) -> bool {
    matches!(&sent.receiver.to, crate::words_go::Recipient::Provider { id, .. } if id == "anthropic")
}
