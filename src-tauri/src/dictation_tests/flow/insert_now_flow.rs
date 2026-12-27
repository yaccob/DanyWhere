//! DanyWhere: "Insert" while a dictation waits for a language model's answer
//! (`danywhere_core::insert_now`), as a whole: the text as it was recognized
//! goes in at once, once, History keeps it with whom the request was for,
//! and the next dictation waits as ever.

use super::changed_workflow::in_mode;
use super::collected_context_flow::{collection_in, taking};
use super::*;
use crate::dictation_tests::fakes::InsertSide;
use danywhere_core::context_collection::{NewPiece, Outcome, Role};
use danywhere_core::failed_request::Reached;
use danywhere_core::llm_test_server::{http_server, http_server_answering, Reply};
use danywhere_core::settings::PostProcessMode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Far longer than a text may take once it was asked for, and than any
/// machine needs.
const LONG: Duration = Duration::from_secs(20);

/// A provider that takes a request and never answers it.
fn silent_provider() -> String {
    http_server(vec![Reply::silent_for(3 * LONG)]).0
}

/// "Insert" offered as soon as a dictation waits.
fn at_once() -> InsertSide {
    InsertSide::offering_after(Duration::ZERO)
}

/// How long a request that was to come after all would need at most.
const SETTLED: Duration = Duration::from_millis(300);

const UNSUPPORTED: &str = r#"{"error":{"message":"response_format is not supported"}}"#;

/// A chat completion with `content` that ended for `finish_reason`.
fn chat(content: &str, finish_reason: &str) -> Reply {
    let body = serde_json::json!({
        "choices": [{
            "message": { "content": content },
            "finish_reason": finish_reason,
        }],
    });
    Reply::whole("200 OK", "application/json", &body.to_string())
}

/// A provider that answers its nth request (from 0) with `answer`, and how
/// many it got.
fn counting_provider(
    answer: impl Fn(usize) -> Option<Reply> + Send + Sync + 'static,
) -> (String, Arc<AtomicUsize>) {
    let requests = Arc::new(AtomicUsize::new(0));
    let counted = requests.clone();
    let url = http_server_answering(move |_| answer(counted.fetch_add(1, Ordering::SeqCst)));
    (url, requests)
}

fn always(url: &str) -> AppSettings {
    in_mode(url, PostProcessMode::Always)
}

/// [`always`], asked with a schema first.
fn with_schema(url: &str) -> AppSettings {
    let mut settings = always(url);
    let provider_id = settings.post_process_provider_id.clone();
    settings
        .post_process_providers
        .iter_mut()
        .find(|provider| provider.id == provider_id)
        .expect("the provider")
        .supports_structured_output = true;
    settings
}

/// Finishes `snapshot`'s dictation while somebody clicks "Insert" as soon as
/// it is offered; its events.
fn finish_clicking(ports: &FakePorts, snapshot: DictationSnapshot) -> Vec<Event> {
    let clicks = std::thread::spawn({
        let side = ports.insert().clone();
        move || side.click_once_offered(LONG)
    });
    let started = Instant::now();
    finish(ports, snapshot);
    assert!(clicks.join().unwrap(), "Insert was offered");
    assert!(started.elapsed() < LONG, "{:?}", started.elapsed());
    assert!(!ports.insert().board.offer().stands);
    ports.take_events()
}

fn pasted(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Paste { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn raised(events: &[Event]) -> bool {
    events.iter().any(|event| matches!(event, Event::Raise(_)))
}

#[test]
fn the_text_as_recognized_goes_in_at_once_and_history_keeps_it() {
    let snapshot = snapshot_with(always(&silent_provider()));
    assert!(snapshot.post_process);
    let append_text = snapshot.end.append_text.clone();
    let values = snapshot.values.clone();
    let ports = FakePorts::new(Script {
        insert: at_once(),
        ..Script::default()
    });
    let events = finish_clicking(&ports, snapshot);
    // With what its end appends, as without post-processing.
    assert!(
        events.contains(&paste("hello", &values, &append_text)),
        "{events:#?}"
    );
    assert_eq!(pasted(&events), ["hello"]);
    // Nothing failed: no notice.
    assert!(!raised(&events), "{events:#?}");
    assert!(events.contains(&Event::Complete(TranscriptionOutcome::Typed, SAMPLES)));
    assert_eq!(*ports.insert().told.lock().unwrap(), [true, false]);

    let entries = ports.entries();
    assert_eq!(entries.len(), 1);
    let entry = &entries[0];
    assert_eq!(entry.transcription_text, "hello");
    assert_eq!(entry.post_processed_text, None);
    // As one without post-processing, which ✨ makes up for; its line "Sent"
    // still says that the provider may have the text.
    assert!(!entry.post_process_requested);
    let record = entry.dictation.as_ref().expect("a record");
    assert_eq!(record.post_process_failure, None);
    assert_eq!(record.failed_step, None);
    let sent = &record.failed_requests;
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(
        sent[0].provider.as_ref().map(|provider| provider.reached),
        Some(Reached::Maybe)
    );
    assert_eq!(
        record.delivered.as_ref().map(|went| went.text.as_str()),
        Some("hello")
    );
}

/// The names' check of a dictation without post-processing waits for a
/// language model too.
#[test]
fn asked_for_during_the_names_check_the_text_goes_in_as_heard() {
    let insert = at_once();
    insert.check_waits.store(true, Ordering::SeqCst);
    let ports = FakePorts::new(Script {
        insert,
        transcription: Ok(HEARD.to_string()),
        word_list_check: Ok(vec!["Deniware"]),
        ..Script::default()
    });
    let events = finish_clicking(&ports, snapshot_with(word_list_settings("", true)));
    assert_eq!(pasted(&events), [HEARD]);
    assert!(!raised(&events), "{events:#?}");
    let entry = &ports.entries()[0];
    assert_eq!(entry.transcription_text, HEARD);
    assert!(entry.window_context.word_replacements.is_empty());
}

/// The provider refuses the first request in its form, and the second request never gets one: a click ends that one too,
/// the text as recognized goes in, and no third request goes out.
#[test]
fn asked_for_during_a_second_request_the_text_as_recognized_goes_in() {
    let firsts: [fn() -> Reply; 2] = [
        || Reply::whole("400 Bad Request", "application/json", UNSUPPORTED),
        || Reply::whole("422 Unprocessable Entity", "application/json", UNSUPPORTED),
    ];
    for (index, first) in firsts.into_iter().enumerate() {
        let (url, requests) = counting_provider(move |nth| {
            Some(if nth == 0 {
                first()
            } else {
                Reply::silent_for(3 * LONG)
            })
        });
        // Offered at once: the wait for the first answer counts too.
        let ports = FakePorts::new(Script {
            insert: at_once(),
            ..Script::default()
        });
        let clicks = std::thread::spawn({
            let (ports, requests) = (ports.clone(), requests.clone());
            move || {
                let started = Instant::now();
                while requests.load(Ordering::SeqCst) < 2 && started.elapsed() < LONG {
                    std::thread::sleep(Duration::from_millis(1));
                }
                ports.insert().click_once_offered(LONG)
            }
        });
        finish(&ports, snapshot_with(with_schema(&url)));
        assert!(clicks.join().unwrap(), "case {index}");
        assert_eq!(pasted(&ports.take_events()), ["hello"], "case {index}");
        assert_eq!(ports.entries()[0].post_processed_text, None);
        std::thread::sleep(SETTLED);
        assert_eq!(requests.load(Ordering::SeqCst), 2, "case {index}");
    }
}

/// An answer cut off at the model's limit would be cut off again: nobody is
/// asked a second time, the text as recognized goes in, and the notice says
/// why.
#[test]
fn an_answer_cut_off_is_not_asked_for_again() {
    let (url, requests) = counting_provider(|_| Some(chat("hel", "length")));
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot_with(with_schema(&url)));
    let events = ports.take_events();
    assert_eq!(pasted(&events), ["hello"]);
    assert!(raised(&events), "{events:#?}");
    let record = ports.entries()[0].dictation.clone().expect("a record");
    assert!(record.post_process_failure.is_some());
    assert_eq!(requests.load(Ordering::SeqCst), 1);
}

/// A dictation whose redo at its end waits, on a thread of its own, once
/// its wait is on the board.
fn waits_at_its_end(
    side: InsertSide,
    text: &'static str,
) -> (FakePorts, std::thread::JoinHandle<()>) {
    side.redo_waits.store(true, Ordering::SeqCst);
    let ports = FakePorts::new(Script {
        insert: side,
        transcription: Ok(text.to_string()),
        ..Script::default()
    });
    let runs = std::thread::spawn({
        let ports = ports.clone();
        move || finish(&ports, snapshot_with(get_default_settings()))
    });
    (ports, runs)
}

fn once(what: &str, holds: impl Fn() -> bool) {
    let started = Instant::now();
    while !holds() {
        assert!(started.elapsed() < LONG, "{what}");
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Three dictations overlap, the newest is done: "Insert" is the oldest
/// one's, then the next one's, and a click made for the first never ends the
/// second's wait.
#[test]
fn once_the_newest_is_done_the_older_ones_are_offered_one_after_the_other() {
    let first = at_once();
    let (one, runs_one) = waits_at_its_end(first.clone(), "one");
    once("the first alone", || first.board.offer().stands);
    let second = first.next_begins();
    second.newest_is_through();
    let (two, runs_two) = waits_at_its_end(second.clone(), "two");
    let third = second.next_begins();
    once("a third records", || !first.board.offer().stands);
    let three = FakePorts::new(Script {
        insert: third.clone(),
        transcription: Ok("three".to_string()),
        ..Script::default()
    });
    finish(&three, snapshot_with(get_default_settings()));
    third.newest_is_through();
    assert_eq!(pasted(&three.take_events()), ["three"]);

    once("the first again", || first.board.offer().stands);
    let seen = first.board.offer();
    assert!(first.board.ask(seen.turn));
    runs_one.join().unwrap();
    assert_eq!(pasted(&one.take_events()), ["one"]);
    assert!(!first.board.ask(seen.turn), "a click too late");
    assert!(pasted(&two.take_events()).is_empty(), "it waits on");

    once("the second", || first.board.offer().stands);
    assert!(!first.board.ask(seen.turn), "a click for the first");
    assert!(first.click());
    runs_two.join().unwrap();
    assert_eq!(pasted(&two.take_events()), ["two"]);
    assert!(!first.board.offer().stands);
}

/// A cancel while the redo at its end runs: its text doesn't go in after it.
#[test]
fn a_cancel_during_the_redo_at_its_end_leaves_nothing_to_come() {
    let side = at_once();
    let (ports, runs) = waits_at_its_end(side.clone(), "hello");
    once("offered", || side.board.offer().stands);
    ports.cancel();
    runs.join().unwrap();
    assert!(pasted(&ports.take_events()).is_empty());
    assert!(!side.board.offer().stands);
}

/// The redo for the profile of the application in front waits as well: what
/// the dictation came to, here its post-processed text, goes in.
#[test]
fn asked_for_during_the_redo_at_its_end_the_finished_text_goes_in() {
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    // The dictation's own answer comes at once; a click that came before it
    // all the same would be a machine of seconds.
    let insert = InsertSide::offering_after(Duration::from_secs(2));
    insert.redo_waits.store(true, Ordering::SeqCst);
    let ports = FakePorts::new(Script {
        insert,
        ..Script::default()
    });
    let events = finish_clicking(&ports, snapshot_with(always(&url)));
    assert_eq!(pasted(&events), ["polished"]);
    assert_eq!(
        ports.entries()[0].post_processed_text.as_deref(),
        Some("polished")
    );
}

/// The text pieces go in with what was spoken, as without post-processing,
/// and the exit's rule applies to them; the context pieces stay collected.
#[test]
fn text_pieces_go_in_and_context_pieces_stay() {
    let dir = tempfile::tempdir().unwrap();
    let collection = Arc::new(collection_in(dir.path()));
    collection
        .add_as(
            NewPiece {
                text: "Gesammelter Absatz.".to_string(),
                app_name: None,
                app_id: None,
                window_title: None,
            },
            Role::Text,
            1,
        )
        .expect("added");
    let ports = FakePorts::new(Script {
        insert: at_once(),
        ..Script::default()
    })
    .with_collection(collection.clone());
    let end = EndChoice::Start(FACTORY_START_ID.to_string());
    let snapshot = taking(always(&silent_provider()), end, collection.as_ref());
    let events = finish_clicking(&ports, snapshot);
    let texts = pasted(&events);
    assert_eq!(texts.len(), 1);
    assert!(
        texts[0].contains("Gesammelter Absatz.") && texts[0].contains("hello"),
        "{texts:?}"
    );
    assert_eq!(ports.pieces_over(), [Outcome::Inserted]);
    assert_eq!(
        collection
            .pieces()
            .iter()
            .filter(|piece| piece.role == Role::Context)
            .count(),
        2
    );
}

/// A short dictation's answer comes before anything is offered.
#[test]
fn a_quick_answer_is_never_offered_and_goes_in() {
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot_with(always(&url)));
    assert_eq!(pasted(&ports.take_events()), ["polished"]);
    assert!(ports.insert().told.lock().unwrap().is_empty());
}

/// A cancel still leaves nothing, and takes the button with it.
#[test]
fn a_cancel_while_it_is_offered_leaves_nothing() {
    let ports = FakePorts::new(Script {
        insert: at_once(),
        ..Script::default()
    });
    let cancels = std::thread::spawn({
        let ports = ports.clone();
        move || {
            while !ports.insert().board.offer().stands {
                std::thread::sleep(Duration::from_millis(1));
            }
            ports.cancel();
        }
    });
    finish(&ports, snapshot_with(always(&silent_provider())));
    cancels.join().unwrap();
    assert!(pasted(&ports.take_events()).is_empty());
    assert!(ports.entries().is_empty());
    assert_eq!(ports.recordings(), Vec::<String>::new());
    assert!(!ports.insert().click());
    assert_eq!(*ports.insert().told.lock().unwrap(), [true, false]);
}

/// The answer, a click, a cancel and a newer dictation in random orders,
/// close together, against the rule said on its own: without a cancel one
/// text goes in, the recognized one only after a click that counted; with
/// one at most one. Whenever the app ended meanwhile, the text would be
/// there: in History, or in the note beside its recording. The next
/// dictation waits for its answer as ever.
#[test]
fn random_orders_put_in_one_text_and_lose_none() {
    const RUNS: u64 = 40;
    let (mut raw, mut answered, mut cancelled) = (0, 0, 0);
    for seed in 1..=RUNS {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut below = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let answer_after = Duration::from_millis(below(90));
        let click_at = Duration::from_millis(below(120));
        let cancel_at = (below(4) == 0).then(|| Duration::from_millis(below(120)));
        let newer_at = (below(4) == 0).then(|| Duration::from_millis(below(120)));
        let said = format!(
            "seed {seed}: answer {answer_after:?}, click {click_at:?}, cancel {cancel_at:?}, newer {newer_at:?}"
        );
        let url = http_server_answering(move |_| {
            std::thread::sleep(answer_after);
            Some(Reply::whole("200 OK", "application/json", POLISHED))
        });
        let ports = FakePorts::new(Script {
            insert: at_once(),
            ..Script::default()
        });
        let started = Instant::now();
        let at = |ports: &FakePorts, after: Duration, does: fn(&FakePorts) -> bool| {
            let ports = ports.clone();
            std::thread::spawn(move || {
                std::thread::sleep(after.saturating_sub(started.elapsed()));
                does(&ports)
            })
        };
        let click = at(&ports, click_at, |ports| {
            // Somebody aiming at a button that isn't there yet.
            let within = Duration::from_millis(60);
            ports.insert().click_once_offered(within)
        });
        let cancel = cancel_at.map(|after| {
            at(&ports, after, |ports| {
                ports.cancel();
                true
            })
        });
        let newer = newer_at.map(|after| {
            at(&ports, after, |ports| {
                ports.insert().next_begins();
                true
            })
        });
        // The app may end at any moment: from the first note on, the text is
        // on the disk until a cancel.
        let watch = std::thread::spawn({
            let ports = ports.clone();
            move || {
                let kept = |ports: &FakePorts| {
                    let noted = || {
                        let names = ports.recordings();
                        names.iter().any(|name| !name.ends_with(".opus"))
                    };
                    // The entry is there before its note goes.
                    noted() || !ports.entries().is_empty()
                };
                let noted = |ports: &FakePorts| {
                    let notes = ports.notes_kept();
                    notes.iter().any(|(note, _)| note.text.is_some())
                };
                // A cancel before the first note leaves none to wait for.
                while !noted(&ports) && !ports.insert().is_over() {
                    std::thread::sleep(Duration::from_millis(1));
                }
                while !ports.insert().is_over() {
                    if !kept(&ports) && !ports.was_cancelled() {
                        return false;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
                true
            }
        });
        finish(&ports, snapshot_with(always(&url)));
        ports.insert().over();
        assert!(watch.join().unwrap(), "the text was nowhere; {said}");
        let counted = click.join().unwrap();
        let was_cancelled = cancel.is_some_and(|cancel| {
            // One that comes after the end cancels nothing.
            let before_the_end = ports.was_cancelled();
            cancel.join().unwrap() && before_the_end
        });
        if let Some(newer) = newer {
            newer.join().unwrap();
        }

        let texts = pasted(&ports.take_events());
        if was_cancelled {
            cancelled += 1;
            assert!(texts.len() <= 1, "{texts:?}; {said}");
        } else {
            assert_eq!(texts.len(), 1, "{texts:?}; {said}");
        }
        if let [text] = texts.as_slice() {
            assert!(text == "hello" || text == "polished", "{text}; {said}");
            if text == "hello" {
                raw += 1;
                assert!(counted, "nobody asked for it; {said}");
            } else {
                answered += 1;
            }
            let entries = ports.entries();
            assert_eq!(entries.len(), 1, "{said}");
            let shown = entries[0].post_processed_text.as_deref();
            assert_eq!(shown, (text == "polished").then_some("polished"), "{said}");
            assert_eq!(entries[0].transcription_text, "hello", "{said}");
        }
        assert!(!ports.insert().board.offer().stands, "{said}");

        // The next dictation isn't the one that was asked for.
        let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
        ports.set_script(Script::default());
        finish(&ports, snapshot_with(always(&url)));
        assert_eq!(pasted(&ports.take_events()), ["polished"], "next; {said}");
    }
    // Which orders came up is the machine's to say, so nothing is asserted of
    // it; the tests above have each of them alone.
    println!("as recognized {raw}, answered {answered}, cancelled {cancelled}");
}

/// Four dictations that overlap, each redone at its end while a model takes
/// its time, clicks that name the offer seen a moment before, the newest
/// cancelled now and then, against the rule said on its own: every text
/// goes in exactly once, only those of cancelled ones don't.
#[test]
fn random_overlaps_put_in_every_text_exactly_once() {
    const TEXTS: [&str; 4] = ["one", "two", "three", "four"];
    let (mut clicked, mut late, mut cancelled) = (0, 0, 0);
    for seed in 1..=25u64 {
        let mut state = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut below = |n: u64| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state % n
        };
        let mut side = at_once();
        let board = side.board.clone();
        let mut runs = Vec::new();
        for text in TEXTS {
            if !runs.is_empty() {
                side = side.next_begins();
            }
            std::thread::sleep(Duration::from_millis(below(60)));
            if below(5) == 0 {
                // Its recording is dropped: the older ones go on.
                cancelled += 1;
                side.newest_is_through();
                continue;
            }
            side.redo_answers_after(Duration::from_millis(below(250)));
            let (ports, run) = waits_at_its_end(side.clone(), text);
            // Its flow ends before the next one may record.
            once("its text on its way", || ports.text_on_its_way());
            side.newest_is_through();
            runs.push((text, ports, run));
            let seen = board.offer();
            std::thread::sleep(Duration::from_millis(below(60)));
            if seen.stands {
                if board.ask(seen.turn) {
                    clicked += 1;
                } else {
                    late += 1;
                }
            }
        }
        for (text, ports, run) in runs {
            run.join().unwrap();
            assert_eq!(pasted(&ports.take_events()), [text], "seed {seed}");
        }
        assert!(!board.offer().stands, "seed {seed}");
    }
    println!("clicked {clicked}, too late {late}, dropped {cancelled}");
}
