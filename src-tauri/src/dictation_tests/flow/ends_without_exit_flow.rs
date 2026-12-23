//! DanyWhere: the two ways that end a recording as a press of its start
//! shortcut would, though no key does: "Copy Last Transcript" during a
//! recording, whose text goes onto the clipboard, and the macOS service
//! "End Dictation" (`start_keys::service_end`), which hands its text to the
//! application that called (`EndChoice::ByNoKey`). No exit of the workflow
//! stands for that end, so in a workflow a person changed whether the text
//! goes to a language model and what goes along is what the exit of the
//! start shortcut's own end says, else the first end or hold shortcut's
//! (`workflow::stored::no_exit`); where the text goes stays as it was, and
//! no key is pressed after it. Beside them the command from outside
//! `--toggle-transcription` where no key's box is left that says what it does.

use std::sync::Arc;

use super::changed_workflow::{
    as_held, changed, factory_keys, in_mode, without_context, without_end_boxes,
    without_post_processing,
};
use super::collected_context_flow::{collection_in, with_boxes};
use super::*;
use danywhere_core::settings::PostProcessMode;
use danywhere_core::workflow::{Action, Exit, On, Step};

/// Words of the two pieces [`collection_in`] holds.
const PIECES: [&str; 2] = ["Kranichzug", "Kleinbahn"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// "Copy Last Transcript" (`app_dictation_keys::copy_last_transcript`).
    Copy,
    /// The service "End Dictation" (`insert_service::answer_service`).
    Service,
    /// The service that names post-processing.
    ServiceWithPostProcess,
}

const PLAIN_WAYS: [Way; 2] = [Way::Copy, Way::Service];

/// What a dictation did.
struct Ended {
    /// The bodies of the requests that went out.
    requests: Vec<String>,
    /// The text that went onto the clipboard or to the service's caller.
    arrived: Vec<String>,
    /// Whether keys were pressed after it.
    pressed: bool,
}

/// Dictates with the settings `settings` makes for the test's server, held
/// as `held` holds them, the two pieces collected, and ends the recording by
/// `way`.
fn dictated(
    way: Way,
    settings: impl Fn(&str) -> AppSettings,
    held: impl Fn(AppSettings) -> AppSettings,
) -> Ended {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let settings = match way {
        Way::Copy => settings(&url),
        // The services answer without Accessibility only, which on macOS has
        // another keyboard library, so the workflow is changed after it.
        _ => Access::WithoutForService.settings(settings(&url)),
    };
    // macOS's built-in ends append a space.
    let mut settings = settings;
    for end in settings.end_keys.iter_mut().chain(&mut settings.hold_keys) {
        end.append_text = String::new();
    }
    let settings = held(settings);
    let values = ProfileValues::from_settings(&settings);
    let dir = tempfile::tempdir().unwrap();
    let collection = Arc::new(collection_in(dir.path()));
    let script = match way {
        Way::Copy => Script {
            copy_requested: true,
            clipboard_reason: Some(ClipboardReason::CopyLast),
            ..Script::default()
        },
        Way::Service | Way::ServiceWithPostProcess => Script {
            call_waiting: true,
            service_takes: true,
            input_simulation: false,
            ..Script::default()
        },
    };
    let ports = FakePorts::new(script).with_collection(collection.clone());
    let coordinator = coordinator_taking(&ports, settings, collection, false);
    toggle_press(&coordinator);
    std::thread::sleep(Duration::from_millis(60));
    match way {
        Way::Copy => coordinator.finish_recording(),
        Way::Service | Way::ServiceWithPostProcess => coordinator.finish_recording_as(
            danywhere_core::start_keys::service_end(&values, way == Way::ServiceWithPostProcess),
        ),
    }
    ports.expect_finished(Duration::from_secs(10), &format!("{way:?}"));
    let mut ended = Ended {
        requests: requests.try_iter().map(|body| body.to_string()).collect(),
        arrived: Vec::new(),
        pressed: false,
    };
    for event in ports.take_events() {
        match event {
            Event::PutOnClipboard(text) | Event::ServiceInserted(text) => ended.arrived.push(text),
            Event::Paste { .. } | Event::PressKeys(_) => ended.pressed = true,
            _ => {}
        }
    }
    ended
}

fn assert_arrived(ended: &Ended, text: &str, way: Way) {
    assert_eq!(ended.arrived, [text], "{way:?}");
    assert!(!ended.pressed, "{way:?}");
}

fn assert_pieces(ended: &Ended, along: bool, way: Way) {
    assert_eq!(ended.requests.len(), 1, "{way:?}");
    for word in PIECES {
        assert_eq!(ended.requests[0].contains(word), along, "{way:?}: {word}");
    }
}

/// Settings in a mode, with each of two installations' keys.
const KEYS: [fn(&str, PostProcessMode) -> AppSettings; 2] = [factory_keys, in_mode];

#[test]
fn no_text_goes_to_a_model_where_no_end_of_the_workflow_post_processes() {
    for way in PLAIN_WAYS {
        for keys in KEYS {
            let ended = dictated(
                way,
                |url| keys(url, PostProcessMode::Always),
                |settings| changed(settings, without_post_processing),
            );
            assert_eq!(ended.requests.len(), 0, "{way:?}: a request went out");
            assert_arrived(&ended, "hello", way);
        }
    }
}

/// The page offers no steps for the exit of a command from outside, so what
/// it shows of the keys is what counts.
#[test]
fn no_text_goes_to_a_model_where_no_key_of_the_workflow_post_processes() {
    let of_text = |step: &Step| step.action != Action::PostProcessWithInstruction;
    for way in PLAIN_WAYS {
        let ended = dictated(
            way,
            |url| in_mode(url, PostProcessMode::Always),
            |settings| {
                changed(settings, |exit| {
                    (exit.on != On::Command && exit.steps.iter().all(of_text))
                        .then(|| without_post_processing(exit))
                        .flatten()
                })
            },
        );
        assert_eq!(ended.requests.len(), 0, "{way:?}: a request went out");
        assert_arrived(&ended, "hello", way);
    }
}

#[test]
fn no_text_goes_to_a_model_where_no_end_shortcut_has_a_box_left() {
    for way in PLAIN_WAYS {
        for keys in KEYS {
            let ended = dictated(
                way,
                |url| keys(url, PostProcessMode::Always),
                |settings| changed(settings, without_end_boxes),
            );
            assert_eq!(ended.requests.len(), 0, "{way:?}: a request went out");
            assert_arrived(&ended, "hello", way);
        }
    }
}

/// The command starts and ends the recording as `--toggle-transcription`
/// does (`workflow::commands::remote`).
#[test]
fn the_command_sends_no_text_to_a_model_where_no_end_shortcut_has_a_box_left() {
    for keys in KEYS {
        for (boxes, asked) in [(true, 1), (false, 0)] {
            let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
            let settings = keys(&url, PostProcessMode::Always);
            let settings = if boxes {
                as_held(settings)
            } else {
                changed(settings, without_end_boxes)
            };
            let values = ProfileValues::from_settings(&settings);
            let kept = danywhere_core::workflow::make(
                &values,
                settings.hold_threshold_ms,
                danywhere_core::append_text::KeyPlatform::current(),
                settings.keyboard_implementation,
            );
            let toggle = danywhere_core::workflow::commands::remote(&kept, &values, false)
                .expect("the command toggles");
            let ports = FakePorts::new(Script::default());
            let coordinator = coordinator_with(&ports, settings);
            let send = || {
                coordinator.send_external_input(
                    &toggle.binding_id,
                    "--toggle-transcription",
                    toggle.end.clone(),
                );
            };
            send();
            std::thread::sleep(Duration::from_millis(60));
            send();
            ports.expect_finished(Duration::from_secs(10), "the command");
            assert_eq!(requests.try_iter().count(), asked, "boxes: {boxes}");
            let pasted: Vec<String> = ports
                .take_events()
                .into_iter()
                .filter_map(|event| match event {
                    Event::Paste { text, .. } => Some(text),
                    _ => None,
                })
                .collect();
            assert_eq!(pasted, [if boxes { "polished" } else { "hello" }]);
        }
    }
}

#[test]
fn the_context_stays_behind_where_every_end_of_the_workflow_leaves_it() {
    for way in PLAIN_WAYS {
        for keys in KEYS {
            let ended = dictated(
                way,
                |url| keys(url, PostProcessMode::Always),
                |settings| changed(settings, without_context),
            );
            assert_pieces(&ended, false, way);
            assert_arrived(&ended, "polished", way);
        }
    }
}

#[test]
fn the_context_stays_behind_where_every_end_shortcut_leaves_it() {
    for way in PLAIN_WAYS {
        for keys in KEYS {
            let ended = dictated(
                way,
                |url| keys(url, PostProcessMode::Always),
                |settings| as_held(with_boxes(settings, false, false)),
            );
            assert_pieces(&ended, false, way);
            assert_arrived(&ended, "polished", way);
        }
    }
}

#[test]
fn with_the_lists_workflow_they_do_as_before_in_every_mode() {
    for way in PLAIN_WAYS {
        for (keys, asks) in KEYS.into_iter().zip([true, false]) {
            for (mode, post_processes) in [
                (PostProcessMode::Never, false),
                // As a tap of the start shortcut's key.
                (PostProcessMode::WithInstructionKey, asks),
                (PostProcessMode::Always, true),
            ] {
                let ended = dictated(way, |url| keys(url, mode), as_held);
                if post_processes {
                    assert_pieces(&ended, true, way);
                    assert_arrived(&ended, "polished", way);
                } else {
                    assert_eq!(ended.requests.len(), 0, "{way:?} {mode:?}");
                    assert_arrived(&ended, "hello", way);
                }
            }
        }
    }
}

/// What the start shortcut's end appends goes with the text as before, its
/// key doesn't, also where the workflow was changed.
#[test]
fn the_text_goes_where_it_went_with_no_key_after_it() {
    for way in PLAIN_WAYS {
        for (append, arrives) in [(" (sent)", "hello (sent)"), ("{Enter}", "hello")] {
            let appending = |mut settings: AppSettings| {
                for end in &mut settings.end_keys {
                    end.append_text = append.to_string();
                }
                settings
            };
            let always = |url: &str| factory_keys(url, PostProcessMode::Always);
            let ended = dictated(way, always, |settings| {
                changed(appending(settings), without_post_processing)
            });
            assert_eq!(ended.requests.len(), 0, "{way:?}");
            assert_arrived(&ended, arrives, way);
            // The lists' workflow, post-processed by the mode.
            let ended = dictated(way, always, |settings| as_held(appending(settings)));
            assert_arrived(&ended, &arrives.replace("hello", "polished"), way);
        }
    }
}

/// The service that names post-processing keeps its meaning.
#[test]
fn the_service_with_post_processing_post_processes_all_the_same() {
    let way = Way::ServiceWithPostProcess;
    let always = KEYS.map(|keys| (keys, PostProcessMode::Always));
    let on_request = (KEYS[0], PostProcessMode::WithInstructionKey);
    // Every end of a text but the command that names it too.
    let named = |exit: &Exit| {
        exit.keys.as_deref() == Some(danywhere_core::workflow::TOGGLE_POST_PROCESS)
            || exit
                .steps
                .iter()
                .any(|step| step.action == Action::PostProcessWithInstruction)
    };
    for (keys, mode) in always.into_iter().chain([on_request]) {
        let ended = dictated(
            way,
            |url| keys(url, mode),
            |settings| {
                changed(settings, |exit| {
                    (!named(exit))
                        .then(|| without_post_processing(exit))
                        .flatten()
                })
            },
        );
        assert_eq!(ended.requests.len(), 1, "{mode:?}");
        assert_arrived(&ended, "polished", way);
    }
}
