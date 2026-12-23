//! DanyWhere: the two ways that end a recording while another app holds
//! the keys, the overlay's button "Insert" and a press of the start
//! shortcut (`EndChoice::InsertOnly`): the text goes in with nothing after
//! it. In a workflow a person changed, it goes to a language model only
//! where the first end shortcut's exit says so, without one a hold
//! shortcut's, and only with what goes along there
//! (`workflow::stored::no_exit`); with the workflow the
//! lists make the mode decides as before.
//!
//! The workflow is changed as the page "Workflow" changes it
//! (`stored::edit_layer`), the recording runs through the real coordinator
//! and ends with what each way sends it, and the request is the one a
//! local server gets.

use std::sync::Arc;

use super::changed_workflow::{
    as_held, changed, factory_keys, in_mode, without_context, without_end_boxes,
    without_post_processing,
};
use super::collected_context_flow::{collection_in, with_boxes};
use super::*;
use danywhere_core::settings::PostProcessMode;

/// Words of the two pieces [`collection_in`] holds.
const PIECES: [&str; 2] = ["Kranichzug", "Kleinbahn"];

/// The two ways that only insert while another app holds the keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// The overlay's button (`end_recording_inserting_only`).
    Button,
    /// A press of the start shortcut (`key_lock::way_out`).
    StartKey,
}

const WAYS: [Way; 2] = [Way::Button, Way::StartKey];

/// What a dictation did.
struct Ended {
    /// The bodies of the requests that went out.
    requests: Vec<String>,
    /// What was pasted: the text, and what was appended.
    pasted: Vec<(String, String)>,
    /// The end its History entry keeps.
    end_id: Option<String>,
}

/// Dictates with the settings `settings` makes for the test's server, the
/// two pieces collected, and ends the recording by `way`.
fn dictated(way: Way, settings: impl Fn(&str) -> AppSettings) -> Ended {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let dir = tempfile::tempdir().unwrap();
    let collection = Arc::new(collection_in(dir.path()));
    let ports = FakePorts::new(Script::default()).with_collection(collection.clone());
    let coordinator = coordinator_taking(&ports, settings(&url), collection, way == Way::StartKey);
    toggle_press(&coordinator);
    // Longer than the coordinator's debounce, so a second press counts.
    std::thread::sleep(Duration::from_millis(60));
    match way {
        Way::Button => coordinator.finish_recording_as(Some(EndChoice::InsertOnly)),
        Way::StartKey => toggle_press(&coordinator),
    }
    ports.expect_finished(Duration::from_secs(10), &format!("{way:?}"));
    let mut ended = Ended {
        requests: requests.try_iter().map(|body| body.to_string()).collect(),
        pasted: Vec::new(),
        end_id: None,
    };
    for event in ports.take_events() {
        match event {
            Event::Paste {
                text, append_text, ..
            } => ended.pasted.push((text, append_text)),
            Event::Remember { end_id, .. } => ended.end_id = Some(end_id),
            _ => {}
        }
    }
    ended
}

/// Only the text went in, nothing after it, under the end's own id.
fn assert_only_inserted(ended: &Ended, text: &str, way: Way) {
    assert_eq!(
        ended.pasted,
        vec![(text.to_string(), String::new())],
        "{way:?}"
    );
    assert_eq!(ended.end_id.as_deref(), Some("insert_only"), "{way:?}");
}

fn assert_pieces(ended: &Ended, along: bool, way: Way) {
    assert_eq!(ended.requests.len(), 1, "{way:?}");
    for word in PIECES {
        assert_eq!(ended.requests[0].contains(word), along, "{way:?}: {word}");
    }
}

#[test]
fn no_text_goes_to_a_model_where_no_end_of_the_workflow_post_processes() {
    for way in WAYS {
        let ended = dictated(way, |url| {
            changed(
                in_mode(url, PostProcessMode::Always),
                without_post_processing,
            )
        });
        assert_eq!(ended.requests.len(), 0, "{way:?}: a request went out");
        assert_only_inserted(&ended, "hello", way);
    }
}

/// No end shortcut has a box left, and no hold shortcut's post-processes: the
/// command from outside, which still does by the mode, isn't the button's.
#[test]
fn no_text_goes_to_a_model_where_no_end_shortcut_has_a_box_left() {
    for way in WAYS {
        for keys in [factory_keys, in_mode] {
            let ended = dictated(way, |url| {
                changed(keys(url, PostProcessMode::Always), without_end_boxes)
            });
            assert_eq!(ended.requests.len(), 0, "{way:?}: a request went out");
            assert_only_inserted(&ended, "hello", way);
        }
    }
}

#[test]
fn the_context_stays_behind_where_every_end_of_the_workflow_leaves_it() {
    for way in WAYS {
        let ended = dictated(way, |url| {
            changed(in_mode(url, PostProcessMode::Always), without_context)
        });
        assert_pieces(&ended, false, way);
        assert_only_inserted(&ended, "polished", way);
    }
}

#[test]
fn the_context_stays_behind_where_every_end_shortcut_leaves_it() {
    // The boxes of the shortcuts, without a change of the diagram.
    for way in WAYS {
        let ended = dictated(way, |url| {
            as_held(with_boxes(
                in_mode(url, PostProcessMode::Always),
                false,
                false,
            ))
        });
        assert_pieces(&ended, false, way);
        assert_only_inserted(&ended, "polished", way);
    }
}

#[test]
fn nothing_is_sent_after_the_text_though_the_first_end_shortcut_presses_enter() {
    let with_enter = |url: &str| {
        with_end(
            in_mode(url, PostProcessMode::Always),
            PLAIN,
            "{Enter}",
            false,
        )
    };
    for way in WAYS {
        let ended = dictated(way, |url| as_held(with_enter(url)));
        assert_only_inserted(&ended, "polished", way);
        // Also where the workflow was changed.
        let ended = dictated(way, |url| changed(with_enter(url), without_context));
        assert_only_inserted(&ended, "polished", way);
    }
}

#[test]
fn with_the_lists_workflow_it_does_as_before_in_every_mode() {
    for way in WAYS {
        for (mode, post_processes) in [
            (PostProcessMode::Never, false),
            (PostProcessMode::WithInstructionKey, false),
            (PostProcessMode::Always, true),
        ] {
            let ended = dictated(way, |url| as_held(in_mode(url, mode)));
            if post_processes {
                assert_pieces(&ended, true, way);
                assert_only_inserted(&ended, "polished", way);
            } else {
                assert_eq!(ended.requests.len(), 0, "{way:?} {mode:?}");
                assert_only_inserted(&ended, "hello", way);
            }
        }
    }
}
