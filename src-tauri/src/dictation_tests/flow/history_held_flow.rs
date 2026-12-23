//! DanyWhere: a dictation while a clearing holds History's database
//! (`danywhere_storage::history_clear::write_turn`): its text goes where it
//! goes at once, on every way, and its entry follows, whole and once, when
//! the database is free, or at the next start where the app ends before
//! that. The test holds the clearing's step itself
//! (`HistoryManager::hold_as_a_clearing`), so nothing here depends on how
//! busy the machine is.

use super::input_method_flow::with_input_method;
use super::instruction_flow::{cut, end, script, slot, tone};
use super::*;
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::insertion::testing::inserted;
use danywhere_storage::history::HistoryManager;
use danywhere_storage::history_clear::held::Held;
use std::sync::Arc;

/// How long a text may take while History is held: far longer than one
/// takes, and far shorter than a dictation waits for a clearing's step
/// (`write_turn::STEP_AT_MOST`, 60 s).
const TEXT_WITHIN: Duration = Duration::from_secs(15);
/// The limit of every other wait here.
const LONG: Duration = Duration::from_secs(90);

/// A dictation to run through the ports.
type Run = Box<dyn FnOnce(&FakePorts) + Send>;

/// `script` for a test that holds History.
fn apart(script: Script) -> Script {
    Script {
        history_apart: true,
        window: script.window.or_else(|| Some(notes_window().into())),
        ..script
    }
}

/// Whether a dictation completed is among `events`.
fn completed(events: &[Event]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, Event::Complete(..)))
}

/// Runs `dictations` one after the other through `ports` while a clearing
/// keeps `held` of History from everybody else, and gives what each did by
/// the time it completed, which it must within [`TEXT_WITHIN`]. `meanwhile`
/// looks at what is there while History is still held.
fn while_held(
    ports: &FakePorts,
    held: Held,
    dictations: Vec<Run>,
    meanwhile: impl FnOnce(&FakePorts),
) -> Vec<Vec<Event>> {
    let clearing = ports.history().hold_as_a_clearing(held);
    let mut runs = Vec::new();
    let mut did = Vec::new();
    for dictation in dictations {
        let run = {
            let ports = ports.clone();
            std::thread::spawn(move || dictation(&ports))
        };
        let events = events_until(ports, TEXT_WITHIN, "while History was held", |events| {
            events.contains(&Event::Finished)
        });
        assert!(completed(&events), "{events:#?}");
        did.push(events);
        runs.push(run);
    }
    meanwhile(ports);
    drop(clearing);
    for run in runs {
        run.join().expect("a dictation failed");
    }
    did
}

/// Takes the events of `ports` until `enough` says so, `within` at most.
fn events_until(
    ports: &FakePorts,
    within: Duration,
    about: &str,
    enough: impl Fn(&[Event]) -> bool,
) -> Vec<Event> {
    let started = Instant::now();
    let mut events = Vec::new();
    loop {
        events.extend(ports.take_events());
        if enough(&events) {
            return events;
        }
        assert!(
            started.elapsed() < within,
            "{about}, not within {within:?}: {events:#?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// History's entries, `count`, once nothing of them is still to come, nor a
/// note beside their recordings still to go; each says how its text went.
fn entries_once_there(ports: &FakePorts, count: usize) -> Vec<HistoryEntry> {
    assert!(ports.history().save_queue().wait_until_done(LONG));
    let entries = ports.entries();
    assert_eq!(entries.len(), count, "{entries:#?}");
    let whole = |entry: &HistoryEntry| {
        let record = entry.dictation.as_ref();
        record.is_some_and(|record| record.delivered.is_some())
    };
    assert!(entries.iter().all(whole), "{entries:#?}");
    entries
}

/// One dictation with `settings` in the profile in use, ending as `end`.
fn dictation(settings: AppSettings, end: EndChoice) -> Run {
    let snapshot = snapshot_of(settings, None, end);
    Box::new(move |ports| finish(ports, snapshot))
}

fn plain() -> EndChoice {
    EndChoice::Start(FACTORY_START_ID.to_string())
}

/// The texts that went in among `events`, however they did.
fn texts(events: &[Event]) -> Vec<String> {
    use danywhere_core::insertion::testing::ImCall;
    events
        .iter()
        .filter_map(|event| match event {
            Event::Paste { text, .. } => Some(text.clone()),
            Event::LeftOnClipboard(text) | Event::ServiceInserted(text) => Some(text.clone()),
            Event::InputMethod(ImCall::Insert(text)) => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// Nothing of a dictation is left beside its recording.
fn no_note_left(ports: &FakePorts) {
    let left: Vec<String> = ports
        .recordings()
        .into_iter()
        .filter(|name| !name.ends_with(".opus"))
        .collect();
    assert_eq!(left, Vec::<String>::new());
}

/// Pasted, inserted by a waiting service call, put on the clipboard, and
/// through the input method, with Accessibility and without: the text is
/// there while a clearing holds the database, and the entry follows.
#[test]
fn the_text_goes_in_at_once_on_every_way_while_a_clearing_holds_history() {
    let ways = [
        ("pasted", Access::With, Script::default()),
        (
            "service",
            Access::WithoutForService,
            Script {
                call_waiting: true,
                service_takes: true,
                ..Script::default()
            },
        ),
        ("clipboard", Access::WithoutOnClipboard, Script::default()),
        (
            "input method",
            Access::With,
            with_input_method(Script::default(), inserted()),
        ),
        (
            "input method without Accessibility",
            Access::WithoutForService,
            with_input_method(Script::default(), inserted()),
        ),
    ];
    for (way, access, script) in ways {
        for held in [Held::Writes, Held::Everything] {
            let ports = FakePorts::new(apart(access.script(script.clone())));
            let settings = access.settings(pasting_with_keys(access, ""));
            let did = while_held(&ports, held, vec![dictation(settings, plain())], |_| ());
            assert_eq!(texts(&did[0]), ["hello"], "{way}, {held:?}");
            let entries = entries_once_there(&ports, 1);
            assert_eq!(entries[0].transcription_text, "hello", "{way}, {held:?}");
            assert_eq!(
                entries[0].window_context.window(),
                Some(notes_window()),
                "{way}, {held:?}"
            );
            no_note_left(&ports);
        }
    }
}

/// Post-processed by the profile's provider or by a server: as without.
#[test]
fn a_post_processed_text_goes_in_at_once_whoever_made_it() {
    for held in [Held::Writes, Held::Everything] {
        // The profile's provider.
        let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
        let settings = with_end(post_process_settings(&url), POST_PROCESS_ID, "", false);
        let ports = FakePorts::new(apart(Script::default()));
        let did = while_held(
            &ports,
            held,
            vec![dictation(settings, post_processing())],
            |_| (),
        );
        assert_eq!(texts(&did[0]), ["polished"], "{held:?}");
        let entry = &entries_once_there(&ports, 1)[0];
        assert_eq!(entry.post_processed_text.as_deref(), Some("polished"));

        // A server's own model.
        let server = server_with_a_session();
        server.answers(Ok(danywhere_core::post_process_job::JobDone {
            text: "Server text.".to_string(),
            ..Default::default()
        }));
        let ports = FakePorts::new(apart(Script {
            server_session: Some(server),
            ..Script::default()
        }));
        let settings = server_model_settings(&no_server());
        let did = while_held(
            &ports,
            held,
            vec![dictation(settings, post_processing())],
            |_| (),
        );
        assert_eq!(texts(&did[0]), ["Server text."], "{held:?}");
        let entry = &entries_once_there(&ports, 1)[0];
        assert_eq!(entry.post_processed_text.as_deref(), Some("Server text."));
    }
}

/// A dictation that takes earlier ones along: where they can be read they
/// go along, and that they did is noted once the database is free; where
/// they can't, the text goes without them.
#[test]
fn earlier_dictations_never_hold_the_text_up() {
    for held in [Held::Writes, Held::Everything] {
        let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
        let settings = with_end(post_process_settings(&url), POST_PROCESS_ID, "", true);
        let ports = FakePorts::new(Script {
            transcription: Ok("the first one".to_string()),
            window: Some(notes_window().into()),
            ..Script::default()
        });
        finish(&ports, snapshot_with(settings.clone()));
        ports.take_events();
        ports.set_script(apart(Script::default()));
        let did = while_held(
            &ports,
            held,
            vec![dictation(settings, post_processing())],
            |_| (),
        );
        assert_eq!(texts(&did[0]), ["polished"], "{held:?}");
        let request = requests.recv_timeout(LONG).expect("a request").to_string();
        let went = held == Held::Writes;
        assert_eq!(request.contains("the first one"), went, "{held:?}");
        let entries = entries_once_there(&ports, 2);
        let context = |entry: &HistoryEntry| entry.window_context.clone();
        assert_eq!(
            context(&entries[0]).sent_as_context_at.is_some(),
            went,
            "{held:?}"
        );
        assert_eq!(
            context(&entries[1]).context_entry_ids,
            if went { vec![entries[0].id] } else { vec![] },
            "{held:?}"
        );
    }
}

/// With a spoken instruction, whose audio is kept beside the recording.
#[test]
fn a_dictation_with_a_spoken_instruction_goes_in_at_once() {
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let settings = with_end(post_process_settings(&url), PLAIN, "", false);
    let snapshot = snapshot_of(settings, None, EndChoice::Key(PLAIN.to_string()));
    let ports = FakePorts::new(apart(script(
        tone(SAMPLES),
        tone(8_000),
        "translate it into Polish",
    )));
    let slot = slot();
    cut(&ports, slot);
    let did = while_held(
        &ports,
        Held::Everything,
        vec![Box::new(move |ports: &FakePorts| {
            end(ports, slot, snapshot)
        })],
        |_| (),
    );
    assert_eq!(texts(&did[0]), ["polished"]);
    let entry = &entries_once_there(&ports, 1)[0];
    assert_eq!(
        entry.spoken_instruction.as_deref(),
        Some("translate it into Polish")
    );
    let audio = entry.spoken_instruction_file.clone().expect("its audio");
    assert!(ports.recordings().contains(&audio));
}

/// The application in front has another profile: the text is redone for it
/// and goes in as that profile says, also while the entry isn't saved.
#[test]
fn a_text_for_an_application_of_another_profile_is_looked_at_as_ever() {
    let settings = pasting_with_keys(Access::With, "");
    let snapshot = snapshot_with(settings);
    let redo = redo_into_other(&snapshot.values, Some("redone"), None);
    let ports = FakePorts::new(apart(Script {
        redo: Some(redo),
        ..Script::default()
    }));
    let did = while_held(
        &ports,
        Held::Everything,
        vec![Box::new(move |ports: &FakePorts| finish(ports, snapshot))],
        |_| (),
    );
    assert_eq!(texts(&did[0]), ["redone"]);
    let entry = &entries_once_there(&ports, 1)[0];
    let delivered = entry.dictation.clone().and_then(|record| record.delivered);
    assert_eq!(
        delivered.map(|delivered| (delivered.text, delivered.append_text)),
        Some(("redone".to_string(), " (other)".to_string()))
    );
}

/// Two dictations while History is held: both texts go in, and their
/// entries follow in the order they were dictated, so "Paste Last
/// Transcript" and the next dictation's context meet the second as the
/// newest.
#[test]
fn two_dictations_in_a_row_keep_their_order() {
    let ports = FakePorts::new(apart(Script {
        transcription: Ok("the first one".to_string()),
        ..Script::default()
    }));
    let settings = pasting_with_keys(Access::With, "");
    let second = {
        let run = dictation(settings.clone(), plain());
        Box::new(move |ports: &FakePorts| {
            ports.set_script(apart(Script {
                transcription: Ok("the second one".to_string()),
                ..Script::default()
            }));
            run(ports)
        })
    };
    let did = while_held(
        &ports,
        Held::Everything,
        vec![dictation(settings, plain()), second],
        |_| (),
    );
    assert_eq!(texts(&did[0]), ["the first one"]);
    assert_eq!(texts(&did[1]), ["the second one"]);
    let entries = entries_once_there(&ports, 2);
    let heard: Vec<&str> = entries
        .iter()
        .map(|entry| entry.transcription_text.as_str())
        .collect();
    assert_eq!(heard, ["the first one", "the second one"]);
    let (_, last) = danywhere_storage::latest_dictation::latest_entry_and_text_in(ports.history())
        .expect("a last dictation");
    assert_eq!(last, "the second one");
}

/// A dictation whose transcription failed says so at once, and the next one
/// can start; its recording waits in History once the database is free.
#[test]
fn a_failed_transcription_is_said_at_once() {
    let ports = FakePorts::new(apart(Script {
        transcription: Err("the model failed".to_string()),
        ..Script::default()
    }));
    let settings = pasting_with_keys(Access::With, "");
    let did = while_held(
        &ports,
        Held::Everything,
        vec![dictation(settings, plain())],
        |_| (),
    );
    let raised = |event: &&Event| matches!(event, Event::Raise(notice) if notice.code == NoticeCode::TranscriptionFailed);
    assert_eq!(did[0].iter().filter(raised).count(), 1, "{did:#?}");
    let started = Instant::now();
    while ports.entries().is_empty() {
        assert!(started.elapsed() < LONG, "its entry never came");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(ports.entries()[0].transcription_text, "");
}

/// The app ends (a crash, a Quit) after the text went in and before its
/// entry is saved: the next start saves the entry with all it had, and
/// where the app didn't end after all, there is still one entry.
#[test]
fn the_next_start_saves_what_the_app_s_end_left_unsaved() {
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let settings = with_end(post_process_settings(&url), POST_PROCESS_ID, "", false);
    let ports = FakePorts::new(apart(Script::default()));
    // The folder as the app's end leaves it.
    let left = tempfile::tempdir().expect("a folder");
    while_held(
        &ports,
        Held::Everything,
        vec![dictation(settings, post_processing())],
        |ports| copy_data(ports.history(), left.path()),
    );
    let saved = &entries_once_there(&ports, 1)[0];

    // The next start, in another second than the recording's.
    std::thread::sleep(Duration::from_millis(1_100));
    let start = || start_in(left.path());
    let made = start().keep_recordings_without_entry().expect("made");
    assert_eq!(made.len(), 1);
    let history = start();
    assert!(history
        .keep_recordings_without_entry()
        .expect("nothing more")
        .is_empty());
    let kept = danywhere_core::runtime::block_on(history.get_entry_by_id(made[0].id))
        .expect("read")
        .expect("the entry");
    let of = |entry: &HistoryEntry| HistoryEntry {
        id: 0,
        ..entry.clone()
    };
    assert_eq!(of(&kept), of(saved), "all the dictation's entry has");
}

/// History of the data folder `data` as the app's start opens it.
fn start_in(data: &std::path::Path) -> HistoryManager {
    HistoryManager::open_without_flushes(
        data,
        Arc::new(danywhere_core::events::testing::RecordingSink::default()),
        Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
    )
    .expect("the next start")
}

/// What a dictation's entry has, whatever its number.
fn all_of(history: &HistoryManager, id: i64) -> impl PartialEq + std::fmt::Debug {
    let entry = danywhere_core::runtime::block_on(history.get_entry_by_id(id))
        .expect("read")
        .expect("the entry");
    (
        HistoryEntry { id: 0, ..entry },
        history.entry_pieces(id).expect("its context"),
        history.entry_text_pieces(id).expect("its text pieces"),
    )
}

/// The app ends the very moment the entry is stored, its text long in: the
/// entry has its window, its context, its pieces and how its text went
/// already, and the next start makes no second one.
#[test]
fn an_app_that_ends_once_the_entry_is_stored_leaves_it_whole() {
    use super::text_pieces_flow::{collection_with, taking};
    use danywhere_core::context_collection::Role;
    let collected = tempfile::tempdir().expect("a folder");
    let collection = collection_with(
        collected.path(),
        &[
            ("a paragraph", Role::Text, 1_000),
            ("a mail it is about", Role::Context, 2_000),
        ],
    );
    let answer = r#"{"choices":[{"message":{"content":"a paragraph\n\npolished"}}]}"#;
    let (url, _requests) = llm_server(vec![("200 OK", answer)]);
    let ports = FakePorts::new(apart(Script::default())).with_collection(collection.clone());
    let snapshot = taking(
        post_process_settings(&url),
        post_processing(),
        collection.as_ref(),
    );
    // The folder as the app's end leaves it.
    let left = tempfile::tempdir().expect("a folder");
    let (to, data) = (left.path().to_path_buf(), data_of(ports.history()));
    ports.when_an_entry_is_there(move || copy_folder(&data, &to));

    let go_on = hold_the_queue(&ports);
    finish(&ports, snapshot);
    assert_eq!(texts(&ports.take_events()), ["a paragraph\n\npolished"]);
    drop(go_on);
    assert!(ports.history().save_queue().wait_until_done(LONG));
    let saved = entries_once_there(&ports, 1)[0].id;
    let whole = all_of(ports.history(), saved);

    std::thread::sleep(Duration::from_millis(1_100));
    let next = start_in(left.path());
    assert_eq!(next.keep_recordings_without_entry().expect("a start"), []);
    assert_eq!(all_of(&next, saved), whole);
    let (_, context, text) = {
        let of = |id| (id, next.entry_pieces(id), next.entry_text_pieces(id));
        of(saved)
    };
    assert_eq!(context.expect("read").len(), 1);
    assert_eq!(text.expect("read").pieces.len(), 1);
}

/// The data folder of `history`.
fn data_of(history: &HistoryManager) -> std::path::PathBuf {
    let data = history.recordings_dir().parent();
    data.expect("the data folder").to_path_buf()
}

/// History's database, its recordings and notes, copied to `to`.
fn copy_data(history: &HistoryManager, to: &std::path::Path) {
    copy_folder(&data_of(history), to);
}

fn copy_folder(data: &std::path::Path, to: &std::path::Path) {
    let from = data.join("recordings");
    std::fs::copy(data.join("history.db"), to.join("history.db")).expect("the database");
    std::fs::create_dir(to.join("recordings")).expect("a folder");
    for file in std::fs::read_dir(&from).expect("the recordings") {
        let file = file.expect("a file");
        std::fs::copy(file.path(), to.join("recordings").join(file.file_name())).expect("a copy");
    }
}

/// Holds what the flow hands over for History, without holding the
/// database, until the sender is dropped.
fn hold_the_queue(ports: &FakePorts) -> std::sync::mpsc::Sender<()> {
    let (go_on, may_go_on) = std::sync::mpsc::channel::<()>();
    ports.history().save_queue().push(Box::new(move || {
        let _ = may_go_on.recv_timeout(LONG);
    }));
    go_on
}

/// What History couldn't save after the text went in is said once it is
/// known, unless the dictation had a notice of its own.
#[test]
fn what_history_could_not_save_is_said_once_it_is_known() {
    let not_saved = Event::Raise(
        notice(NoticeCode::HistoryNotSaved).with_detail("database or disk is full".to_string()),
    );
    for (transcription, said) in [
        (Ok("hello".to_string()), true),
        (Err("no".to_string()), false),
    ] {
        let ports = FakePorts::new(apart(Script {
            transcription,
            entry_save_fails: Some("database or disk is full"),
            ..Script::default()
        }));
        let go_on = hold_the_queue(&ports);
        finish(&ports, snapshot_with(pasting_with_keys(Access::With, "")));
        let events = ports.take_events();
        assert!(completed(&events), "{events:#?}");
        assert!(!events.contains(&not_saved), "not known yet: {events:#?}");
        drop(go_on);
        assert!(ports.history().save_queue().wait_until_done(LONG));
        let events = ports.take_events();
        assert_eq!(events.contains(&not_saved), said, "{events:#?}");
        assert!(ports.entries().is_empty());
        // The next start saves it.
        let recordings = ports.recordings();
        let recording = recordings.iter().find(|name| name.ends_with(".opus"));
        let note = recording.and_then(|name| ports.history().read_note(name));
        assert!(note.expect("its note").unsaved.is_some());
    }
}

/// History refuses the entry only after the text went in: its note, from
/// which the next start saves it, still says how the text went.
#[test]
fn an_entry_that_fails_late_keeps_how_its_text_went() {
    let ports = FakePorts::new(apart(Script::default()));
    let go_on = hold_the_queue(&ports);
    finish(&ports, snapshot_with(pasting_with_keys(Access::With, "")));
    refuse_entries(&ports);
    drop(go_on);
    assert!(ports.history().save_queue().wait_until_done(LONG));
    assert!(ports.entries().is_empty());
    let recordings = ports.recordings();
    let recording = recordings.iter().find(|name| name.ends_with(".opus"));
    let note = recording.and_then(|name| ports.history().read_note(name));
    let entry = note.and_then(|note| note.unsaved).expect("its entry");
    let delivered = entry.dictation.and_then(|record| record.delivered);
    assert_eq!(delivered.expect("how it went").text, "hello");
}

/// Has every new entry of `ports`' History refused, as a full disk does.
fn refuse_entries(ports: &FakePorts) {
    let conn = ports
        .history()
        .connection_for_a_test()
        .expect("a connection");
    conn.execute_batch(
        "CREATE TRIGGER refused BEFORE INSERT ON transcription_history
         BEGIN SELECT RAISE(ABORT, 'refused'); END;",
    )
    .expect("the trigger");
}

/// Escape once the entry was handed over and before it is in History: the
/// text doesn't go in, and nothing of the dictation stays, neither in
/// History nor beside it, so no later start brings it back, whether the
/// app ends right then, History would take the entry or refuses it.
#[test]
fn a_cancel_while_the_entry_is_on_its_way_leaves_nothing() {
    for at in [CancelAt::Hook, CancelAt::PasteThread] {
        for refused in [false, true] {
            let case = format!("cancelled at {at:?}, refused: {refused}");
            let ports = FakePorts::new(apart(Script {
                cancel_at: Some(at),
                ..Script::default()
            }));
            let go_on = hold_the_queue(&ports);
            finish(&ports, snapshot_with(pasting_with_keys(Access::With, "")));
            let events = ports.take_events();
            assert_eq!(texts(&events), Vec::<String>::new(), "{case}");
            assert!(events.contains(&Event::Overlay(Overlay::Hide)), "{case}");
            // The app ends here.
            assert_eq!(ports.recordings(), Vec::<String>::new(), "{case}");
            if refused {
                refuse_entries(&ports);
            }
            drop(go_on);
            assert!(ports.history().save_queue().wait_until_done(LONG));
            assert_eq!(ports.entries(), [], "{case}");
            assert_eq!(ports.recordings(), Vec::<String>::new(), "{case}");
            assert!(
                !ports
                    .take_events()
                    .iter()
                    .any(|e| matches!(e, Event::Raise(_))),
                "nothing is missing: {case}"
            );
        }
    }
}

/// Escape once the entry is in History: it stays there, as ever.
#[test]
fn a_cancel_after_the_entry_was_saved_keeps_it() {
    let ports = FakePorts::new(Script {
        cancel_at: Some(CancelAt::PasteThread),
        ..Script::default()
    });
    finish(&ports, snapshot_with(pasting_with_keys(Access::With, "")));
    assert_eq!(texts(&ports.take_events()), Vec::<String>::new());
    let entries = ports.entries();
    assert_eq!(entries.len(), 1);
    assert_eq!(ports.recordings(), [entries[0].file_name.clone()]);
}

/// The text doesn't get into the application in front, since the paste
/// failed or the application runs as administrator: that is said at once,
/// and once the database is free the text is the last dictation, for
/// "Paste Last Transcript", with how it went.
#[test]
fn a_text_that_could_not_go_in_is_the_last_dictation_all_the_same() {
    use danywhere_core::dictation_record::DeliveryWay;
    for (paste, code, way) in [
        (
            Err("no keyboard".into()),
            NoticeCode::PasteFailed,
            DeliveryWay::Failed,
        ),
        (
            Ok(PasteOutcome::Blocked),
            NoticeCode::PasteBlockedElevated,
            DeliveryWay::Blocked,
        ),
    ] {
        let ports = FakePorts::new(apart(Script {
            paste,
            ..Script::default()
        }));
        let settings = pasting_with_keys(Access::With, "");
        let did = while_held(
            &ports,
            Held::Everything,
            vec![dictation(settings, plain())],
            |_| (),
        );
        assert_eq!(times_raised(&did[0], code), 1, "{did:#?}");
        let entries = entries_once_there(&ports, 1);
        let delivered = entries[0].dictation.clone().and_then(|made| made.delivered);
        assert_eq!(
            delivered.map(|delivered| (delivered.way, delivered.text)),
            Some((way, "hello".to_string()))
        );
        let last = danywhere_storage::latest_dictation::latest_dictation_in(ports.history());
        assert_eq!(last.expect("a last dictation").text, "hello");
        no_note_left(&ports);
    }
}

/// How often a notice with `code` was raised among `events`.
fn times_raised(events: &[Event], code: NoticeCode) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, Event::Raise(notice) if notice.code == code))
        .count()
}

/// Recognized on this computer or by a server, the text goes in at once and
/// the entry says who did it; where a server was needed and didn't take it,
/// that is said at once, and the entry keeps the reason and the recording.
#[test]
fn it_is_the_same_whoever_recognized_the_dictation() {
    use danywhere_core::history_versions::StepServer;
    use danywhere_core::server_dictation::ServerNeeded;
    let settings = pasting_with_keys(Access::With, "");
    for server in [None, Some(StepServer::ran(Some("the office".to_string())))] {
        let ports = FakePorts::new(apart(Script {
            server: server.clone(),
            ..Script::default()
        }));
        let did = while_held(
            &ports,
            Held::Everything,
            vec![dictation(settings.clone(), plain())],
            |_| (),
        );
        assert_eq!(texts(&did[0]), ["hello"], "{server:?}");
        let entry = &entries_once_there(&ports, 1)[0];
        assert_eq!(entry.versions[0].steps[0].server, server);
        no_note_left(&ports);
    }

    let reason = ServerNeeded::ALL[0];
    let ports = FakePorts::new(apart(Script {
        needs_server: Some(reason),
        ..Script::default()
    }));
    let did = while_held(
        &ports,
        Held::Everything,
        vec![dictation(settings, plain())],
        |_| (),
    );
    let said = times_raised(&did[0], NoticeCode::ServerNeededForDictation);
    assert_eq!(said, 1, "{did:#?}");
    assert!(ports.history().save_queue().wait_until_done(LONG));
    let entries = ports.entries();
    assert_eq!(entries.len(), 1);
    let kept = entries[0].dictation.as_ref();
    assert_eq!(kept.and_then(|made| made.server_needed), Some(reason));
    assert_eq!(ports.recordings(), [entries[0].file_name.clone()]);
}

/// A spoken instruction alone right after a dictation that isn't in History
/// yet: it works on the text piece that dictation took, which is the
/// collection's, and never waits for the dictation's entry.
#[test]
fn an_instruction_right_after_a_dictation_works_on_the_text_piece_it_took() {
    use super::text_pieces_flow::{collection_with, taking};
    use danywhere_core::context_collection::Role;
    let collected = tempfile::tempdir().expect("a folder");
    let collection = collection_with(collected.path(), &[("a paragraph", Role::Text, 1_000)]);
    let answer = r#"{"choices":[{"message":{"content":"a paragraph\n\npolished"}}]}"#;
    let (url, requests) = llm_server(vec![("200 OK", answer), ("200 OK", POLISHED)]);
    let settings = post_process_settings(&url);
    let ports = FakePorts::new(apart(Script::default())).with_collection(collection.clone());
    let first: Run = {
        let snapshot = taking(settings.clone(), post_processing(), collection.as_ref());
        Box::new(move |ports| finish(ports, snapshot))
    };
    let instruction: Run = Box::new(move |ports| {
        ports.set_script(apart(script(tone(0), tone(8_000), "translate it")));
        let slot = slot();
        cut(ports, slot);
        let snapshot = taking(settings, post_processing(), collection.as_ref());
        end(ports, slot, snapshot);
    });
    let did = while_held(&ports, Held::Everything, vec![first, instruction], |_| ());
    assert_eq!(texts(&did[0]), ["a paragraph\n\npolished"]);
    assert_eq!(texts(&did[1]), ["polished"]);
    let _first = requests.recv_timeout(LONG).expect("the first request");
    let second = requests.recv_timeout(LONG).expect("the second request");
    let second = second.to_string();
    assert!(second.contains("a paragraph"), "{second}");
    assert!(second.contains("translate it"), "{second}");
    let entries = entries_once_there(&ports, 2);
    let spoken = |entry: &HistoryEntry| entry.spoken_instruction.clone();
    assert_eq!(spoken(&entries[0]), None);
    assert_eq!(spoken(&entries[1]).as_deref(), Some("translate it"));
}

/// The person deletes the entry, or clears History, the moment the entry is
/// there: before its text is in, or once it is. It stays deleted, nothing of
/// it is left beside it, and no later start brings it back.
#[test]
fn an_entry_deleted_as_soon_as_it_is_there_stays_deleted() {
    use danywhere_core::history_clear::{ClearRequest, ClearScope};
    type Delete = fn(&HistoryManager);
    let one = |history: &HistoryManager| {
        let last = danywhere_storage::latest_dictation::latest_dictation_in(history);
        let id = last.expect("the entry").entry.id;
        danywhere_core::runtime::block_on(history.delete_entry(id)).expect("deleted");
    };
    let all = |history: &HistoryManager| {
        let request = ClearRequest {
            scope: ClearScope::All,
            include_saved: true,
            recordings_only: false,
            counted_up_to: None,
        };
        let hidden = history.hide_for_clearing(&request).expect("hidden");
        let batch = hidden.expect("the entry").batch;
        history.finish_clearing(batch).expect("cleared");
    };
    for (how, delete) in [("deleted", one as Delete), ("cleared", all)] {
        for text_first in [true, false] {
            let case = format!("{how}, the text in first: {text_first}");
            let paste = Gate::default();
            let ports = FakePorts::new(apart(Script {
                hold_paste: Some(paste.clone()),
                ..Script::default()
            }));
            let data = data_of(ports.history());
            // As History's page does it, on another thread than the save's.
            let page = start_in(&data);
            ports.when_an_entry_is_there(move || delete(&page));
            let go_on = hold_the_queue(&ports);
            finish(&ports, snapshot_with(pasting_with_keys(Access::With, "")));
            if text_first {
                paste.open();
                ports.join_paste();
                drop(go_on);
            } else {
                drop(go_on);
                assert!(ports.history().save_queue().wait_until_done(LONG));
                paste.open();
                ports.join_paste();
            }
            assert!(ports.history().save_queue().wait_until_done(LONG));
            assert_eq!(texts(&ports.take_events()), ["hello"], "{case}");
            assert_eq!(ports.entries(), [], "{case}");
            assert_eq!(ports.recordings(), Vec::<String>::new(), "{case}");
            std::thread::sleep(Duration::from_millis(1_100));
            let made = start_in(&data).keep_recordings_without_entry();
            assert_eq!(made.expect("a start"), [], "{case}");
        }
    }
}
