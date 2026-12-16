//! DanyWhere: a dictation with the live overlay says when its live text is
//! complete (`danywhere_core::live_text_end`), so the overlay can let its
//! last words stay a moment, and nothing of the dictation waits for that:
//! the recording's stop, its transcription, the request to the language
//! model and the text's way in come in the same order as without the live
//! overlay. Compared by the order of the calls, never by a clock.

use super::*;

/// A dictation with `settings` (the live overlay's style) ended through
/// `script`; `live`: the recording showed its words in the live overlay.
fn dictate(settings: &AppSettings, end: EndChoice, script: Script, live: bool) -> Vec<Event> {
    let mut stored = settings.clone();
    stored.overlay_style = danywhere_core::settings::OverlayStyle::Live;
    ensure_profiles(&mut stored);
    let snapshot = build(SnapshotInputs {
        recording_began_ms: 0,
        stored: &stored,
        own_profile: None,
        end: &end,
        binding_id: START,
        transcribed_with_end_values: false,
        streaming: live,
        session: 1,
        cancel_generation: 0,
        collected: &danywhere_core::context_collection::NoCollection,
    });
    assert_eq!(snapshot.use_streaming_overlay, live);
    let ports = FakePorts::new(script);
    finish(&ports, snapshot);
    ports.take_events()
}

/// `events` as the compact pill would have had them: every working state
/// on the pill, and nothing said of a live text.
fn as_without_live_text(events: &[Event]) -> Vec<Event> {
    events
        .iter()
        .filter(|event| **event != Event::Overlay(Overlay::TextComplete))
        .map(|event| match event {
            Event::Overlay(Overlay::Working { working, .. }) => Event::Overlay(Overlay::Working {
                working: *working,
                streaming: false,
            }),
            other => other.clone(),
        })
        .collect()
}

/// What `script`'s dictation does with and without the live overlay; the
/// live one's events.
fn same_as_without_live_text(settings: &AppSettings, end: EndChoice, script: Script) -> Vec<Event> {
    let live = dictate(settings, end.clone(), script.clone(), true);
    let compact = dictate(settings, end, script, false);
    assert_eq!(
        as_without_live_text(&live),
        compact,
        "the dictation does the same, in the same order, live or not"
    );
    live
}

fn told_complete(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|event| **event == Event::Overlay(Overlay::TextComplete))
        .count()
}

#[test]
fn a_live_text_is_complete_once_transcribed_and_nothing_waits_for_it() {
    let events = same_as_without_live_text(
        &get_default_settings(),
        EndChoice::Start(FACTORY_START_ID.to_string()),
        Script::default(),
    );
    assert_eq!(told_complete(&events), 1);
    // Right after the transcription, before History, the hook and the
    // paste thread.
    assert_eq!(
        after(
            &events,
            &Event::Transcribe {
                samples: SAMPLES,
                load_end_model: false,
            }
        )[0],
        Event::Overlay(Overlay::TextComplete)
    );
    // The overlay's end is the last thing it is told, as before.
    let overlays: Vec<_> = events
        .iter()
        .filter(|event| matches!(event, Event::Overlay(_)))
        .collect();
    assert_eq!(
        overlays.last(),
        Some(&&Event::Overlay(Overlay::AfterDictation(None)))
    );
}

#[test]
fn a_live_text_is_complete_before_the_request_to_the_language_model() {
    let events = same_as_without_live_text(
        &post_process_settings(&no_server()),
        post_processing(),
        Script::default(),
    );
    assert_eq!(told_complete(&events), 1);
    let complete = events
        .iter()
        .position(|event| *event == Event::Overlay(Overlay::TextComplete))
        .unwrap();
    let request = events
        .iter()
        .position(|event| matches!(event, Event::PostProcess { .. }))
        .expect("a post-processing request");
    assert!(complete < request, "{events:#?}");
}

#[test]
fn an_empty_final_text_is_never_complete() {
    for text in ["", "   "] {
        let events = same_as_without_live_text(
            &get_default_settings(),
            EndChoice::Start(FACTORY_START_ID.to_string()),
            Script {
                transcription: Ok(text.to_string()),
                ..Script::default()
            },
        );
        assert_eq!(told_complete(&events), 0, "{text:?}");
    }
}

#[test]
fn a_failed_transcription_is_never_complete() {
    let events = same_as_without_live_text(
        &get_default_settings(),
        EndChoice::Start(FACTORY_START_ID.to_string()),
        Script {
            transcription: Err("the model crashed".to_string()),
            ..Script::default()
        },
    );
    assert_eq!(told_complete(&events), 0);
    assert!(
        events.iter().any(|event| matches!(event, Event::Raise(_))),
        "the error takes the overlay: {events:#?}"
    );
}

#[test]
fn a_dictation_cancelled_while_it_is_transcribed_is_never_complete() {
    let events = same_as_without_live_text(
        &get_default_settings(),
        EndChoice::Start(FACTORY_START_ID.to_string()),
        Script {
            cancel_at: Some(CancelAt::Transcribing),
            ..Script::default()
        },
    );
    assert_eq!(told_complete(&events), 0);
    assert!(
        events.contains(&Event::Overlay(Overlay::Hide)),
        "{events:#?}"
    );
}

#[test]
fn a_dictation_cancelled_after_its_text_was_complete_hides_the_overlay_at_once() {
    let events = same_as_without_live_text(
        &post_process_settings(&no_server()),
        post_processing(),
        Script {
            cancel_at: Some(CancelAt::PostProcessing),
            ..Script::default()
        },
    );
    assert_eq!(told_complete(&events), 1);
    assert_eq!(
        after(&events, &Event::Overlay(Overlay::TextComplete))
            .iter()
            .rfind(|event| matches!(event, Event::Overlay(_))),
        Some(&Event::Overlay(Overlay::Hide)),
        "{events:#?}"
    );
}

#[test]
fn a_notice_after_a_complete_text_takes_the_overlay_as_before() {
    // The paste fails: its notice takes the overlay, not a later hide.
    let events = same_as_without_live_text(
        &get_default_settings(),
        EndChoice::Start(FACTORY_START_ID.to_string()),
        Script {
            paste: Err("no paste".to_string()),
            ..Script::default()
        },
    );
    assert_eq!(told_complete(&events), 1);
    let rest = after(&events, &Event::Overlay(Overlay::TextComplete));
    assert!(
        rest.iter().any(|event| matches!(event, Event::Raise(_))),
        "{events:#?}"
    );
    assert!(
        !rest
            .iter()
            .any(|event| matches!(event, Event::Overlay(Overlay::AfterDictation(_)))),
        "{events:#?}"
    );
}
