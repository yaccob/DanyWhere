//! DanyWhere: the steps of a dictation's work tell what each may take by its
//! own limits (`Session::work_step`), so "Forward typed keys" holds what was
//! typed as long as the step under way may take and no longer
//! (`typed_keys::Keeper::on_step`).

use super::*;
use crate::dictation_tests::fakes::Gate;
use danywhere_core::delivery::insert_limit;
use danywhere_core::dictation_flow::ports::HOOK_LIMIT;
use danywhere_core::word_list_check::testing::way_cases;

/// The index of the first event `matches` takes, if any.
fn first(events: &[Event], matches: impl Fn(&Event) -> bool) -> Option<usize> {
    events.iter().position(matches)
}

/// The paste's text and appended text, and where it is among `events`.
fn pasted(events: &[Event]) -> (usize, String, String) {
    events
        .iter()
        .enumerate()
        .find_map(|(at, event)| match event {
            Event::Paste {
                text, append_text, ..
            } => Some((at, text.clone(), append_text.clone())),
            _ => None,
        })
        .expect("a paste")
}

#[test]
fn a_post_processing_tells_its_limit_before_it_asks_and_the_hook_its_own() {
    let (url, _requests) = llm_server(vec![("200 OK", POLISHED)]);
    let snapshot = snapshot_of(post_process_settings(&url), None, post_processing());
    assert!(snapshot.post_process);
    let least = danywhere_core::llm_timeouts::post_process_timeout(&snapshot.settings);
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let events = ports.take_events();
    let steps = ports.steps_told().at();
    assert_eq!(steps.len(), 3, "{steps:?}");
    let asks = first(&events, |event| {
        matches!(
            event,
            Event::PostProcess {
                post_process: true,
                ..
            }
        )
    })
    .expect("a post-processing");
    let hook = first(&events, |event| matches!(event, Event::Hook(_))).expect("the hook");
    let (paste, text, append) = pasted(&events);
    // The post-processing's step, before it asks.
    assert!(steps[0].0 >= least, "{steps:?}");
    assert!(steps[0].1 <= asks, "{steps:?} {events:?}");
    // The hook's, after the post-processing and before the hook runs.
    assert_eq!(steps[1].0, HOOK_LIMIT);
    assert!(
        asks < steps[1].1 && steps[1].1 <= hook,
        "{steps:?} {events:?}"
    );
    // The insertion's, by its text, after the hook and before the paste.
    assert_eq!(steps[2].0, insert_limit(&text, &append));
    assert!(
        hook < steps[2].1 && steps[2].1 <= paste,
        "{steps:?} {events:?}"
    );
}

#[test]
fn a_dictation_without_post_processing_tells_the_hook_and_the_insertion() {
    let snapshot = snapshot_with(get_default_settings());
    assert!(!snapshot.post_process);
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let events = ports.take_events();
    let (_, text, append) = pasted(&events);
    assert_eq!(
        ports.work_steps(),
        vec![HOOK_LIMIT, insert_limit(&text, &append)]
    );
}

// Typing a long text on Linux takes the typing tool up to its limit by the
// text's length (ydotool: some 32 ms a character): the insertion's step
// grows with the text, so what was typed meanwhile never goes out in the
// middle of it.
#[test]
fn a_long_text_s_insertion_holds_as_long_as_typing_it_may_take() {
    let long = "word ".repeat(300);
    let snapshot = snapshot_with(get_default_settings());
    let ports = FakePorts::new(Script {
        transcription: Ok(long.clone()),
        ..Script::default()
    });
    finish(&ports, snapshot);
    let events = ports.take_events();
    let (_, text, append) = pasted(&events);
    assert!(text.chars().count() >= 1400, "{}", text.len());
    let told = *ports.work_steps().last().unwrap();
    assert_eq!(told, insert_limit(&text, &append));
    // ydotool's pace, 20 ms pressed and 12 ms after, and its start.
    let typing = std::time::Duration::from_secs(10)
        + std::time::Duration::from_millis(32) * text.chars().count() as u32;
    assert!(told > typing, "{told:?} {typing:?}");
}

#[test]
fn the_word_lists_check_tells_its_limit_before_it_asks() {
    for case in way_cases() {
        let (url, _requests) = llm_server(vec![("200 OK", POLISHED), ("200 OK", POLISHED)]);
        let snapshot = snapshot_with(case.settings(&url));
        // Whom the case's check asks: the provider, or the server, which
        // never starts the local model.
        let asker = match &case.server {
            None => danywhere_core::word_list_check::Asker::Provider,
            Some(_) => danywhere_core::word_list_check::Asker::Server {
                name: String::new(),
                model: danywhere_core::post_process_job::JobModel::Own { id: String::new() },
            },
        };
        let check =
            danywhere_core::word_list_check::step_limit(&snapshot.settings, &asker, case.heard);
        let post_processes = snapshot.post_process;
        let ports = FakePorts::new(Script {
            transcription: Ok(case.heard.to_string()),
            takes_vocabulary: case.takes_vocabulary,
            check_answers: Some(case.answers()),
            server: case.heard_by(),
            server_session: Some(case.checker().server),
            ..Script::default()
        });
        finish(&ports, snapshot);
        let events = ports.take_events();
        let asked = checked(&events);
        let steps = ports.steps_told().at();
        // The check, if it asks, then the post-processing, if any, then
        // the hook and the insertion.
        let told = usize::from(asked) + usize::from(post_processes) + 2;
        assert_eq!(steps.len(), told, "{}: {steps:?}", case.name);
        if asked {
            let asks = first(&events, |event| matches!(event, Event::CheckWordList(_)))
                .expect("the check");
            assert_eq!(steps[0].0, check, "{}", case.name);
            assert!(steps[0].1 <= asks, "{}: {steps:?} {events:?}", case.name);
        }
        assert_eq!(steps[told - 2].0, HOOK_LIMIT, "{}", case.name);
    }
}

// Two dictations whose work overlaps:
// the last one's paste thread tells its insertion for its own recording
// session while the next one already runs and tells its own, so neither
// takes the other's limit.
#[test]
fn a_paste_thread_tells_its_steps_for_its_own_dictation_while_the_next_runs() {
    let paste = Gate::default();
    let ports = FakePorts::new(Script {
        hold_paste: Some(paste.clone()),
        ..Script::default()
    });
    let mut last = snapshot_with(get_default_settings());
    last.session = 1;
    finish(&ports, last);
    assert_eq!(
        ports.steps_told().sessions(),
        vec![1],
        "its hook; its paste thread waits"
    );
    ports.set_script(Script::default());
    let mut next = snapshot_with(get_default_settings());
    next.session = 2;
    finish(&ports, next);
    assert_eq!(ports.steps_told().sessions(), vec![1, 2, 2]);
    paste.open();
    ports.join_paste();
    assert_eq!(
        ports.steps_told().sessions(),
        vec![1, 2, 2, 1],
        "the last one's insertion is its own"
    );
}

// The insertion's step is told once the dictation may insert, in the
// deliveries' turn: while an earlier dictation's delivery holds the turn,
// the step isn't told, so its limit never runs out while it waits (the
// keys wait meanwhile with the earlier one's, `Keeper::on_step`).
#[test]
fn the_insertion_s_step_is_told_once_the_turn_is_taken() {
    let snapshot = snapshot_with(get_default_settings());
    let ports = FakePorts::new(Script::default());
    let (taken, turn_taken) = std::sync::mpsc::channel();
    let holder = {
        let ports = ports.clone();
        std::thread::spawn(move || {
            ports.delivery_turn().unwrap().take(|| {
                taken.send(()).unwrap();
                // Until the paste thread told its hook and waits for the
                // turn, and a while longer.
                let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
                while ports.work_steps().is_empty() && std::time::Instant::now() < until {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                std::thread::sleep(std::time::Duration::from_millis(300));
                ports.work_steps()
            })
        })
    };
    turn_taken.recv().unwrap();
    finish(&ports, snapshot);
    let while_held = holder.join().unwrap();
    assert_eq!(
        while_held,
        vec![HOOK_LIMIT],
        "told before the turn was taken"
    );
    let events = ports.take_events();
    let (_, text, append) = pasted(&events);
    assert_eq!(
        ports.work_steps(),
        vec![HOOK_LIMIT, insert_limit(&text, &append)]
    );
}
