//! DanyWhere: the table every way to a transcript runs through
//! (`word_list_check::testing::way_cases`), here through a dictation; the
//! same table runs through "Transcribe Again"
//! (`danywhere_transcription::transcription_jobs`) and the redo for another
//! application's profile (`profile_redo`), and all three give the same
//! text.

use super::*;
use danywhere_core::word_list_check::testing::way_cases;

#[test]
fn a_dictation_gives_the_text_every_way_gives() {
    for case in way_cases() {
        // A dictation that post-processes asks a local server, which
        // answers whatever it is asked.
        let (url, _requests) = llm_server(vec![("200 OK", POLISHED), ("200 OK", POLISHED)]);
        let snapshot = snapshot_with(case.settings(&url));
        assert_eq!(
            snapshot.post_process,
            case.post_processed(),
            "{}",
            case.name
        );
        let ports = FakePorts::new(Script {
            transcription: Ok(case.heard.to_string()),
            takes_vocabulary: case.takes_vocabulary,
            check_answers: Some(case.answers()),
            ..Script::default()
        });
        finish(&ports, snapshot);
        let events = ports.take_events();
        assert_eq!(checked(&events), case.asked, "{}: {events:#?}", case.name);
        assert_eq!(
            ports.entries()[0].transcription_text,
            case.text,
            "{}",
            case.name
        );
    }
}

/// DanyWhere: the check sends the transcript to the provider, also without
/// post-processing, and no step keeps it: the entry's record does, so
/// History's line "Sent" names the provider (`RequestKind::WordCheck`).
#[test]
fn a_dictation_keeps_whom_its_word_list_check_asked() {
    use danywhere_core::failed_request::RequestKind;
    for case in way_cases() {
        let (url, _requests) = llm_server(vec![("200 OK", POLISHED), ("200 OK", POLISHED)]);
        let snapshot = snapshot_with(case.settings(&url));
        let ports = FakePorts::new(Script {
            transcription: Ok(case.heard.to_string()),
            takes_vocabulary: case.takes_vocabulary,
            check_answers: Some(case.answers()),
            ..Script::default()
        });
        finish(&ports, snapshot);
        let asked = checked(&ports.take_events());
        let kept: Vec<_> = ports.entries()[0]
            .dictation
            .as_ref()
            .map(|record| record.failed_requests.clone())
            .unwrap_or_default()
            .into_iter()
            .filter(|request| request.kind == RequestKind::WordCheck)
            .collect();
        assert_eq!(kept.len(), usize::from(asked), "{}: {kept:?}", case.name);
        for request in kept {
            assert!(request.left_this_computer(), "{}: {request:?}", case.name);
        }
    }
}
