//! DanyWhere: a dictation's end carries out the steps of the exit it ended
//! through, not those of the entry of the lists the exit stands for:
//! whether its text is post-processed, whether it goes in, and what is
//! typed and pressed after it. A workflow the lists make has the entry's
//! steps in its exits, so nothing changes for it
//! (`end_steps_flow.golden.txt`); a workflow a person changed has others.
//!
//! The tests hand the recording a workflow changed as a person could
//! change it once the page offers it, kept as the recording kept it
//! (`workflow::Followed`), and run the dictation's end with fakes and real
//! post-processing against a local server, a DanyWhere server's session or
//! the local model's place.

use super::*;
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::post_process_job::JobDone;
use danywhere_core::post_process_place::testing::FakeServer;
use danywhere_core::post_process_place::ServerPostProcessing;
use danywhere_core::server_protocol::{OfferedLlm, PostProcessOffer};
use danywhere_core::workflow::{Action, Followed, Origin, Step};
use std::sync::Arc;

/// The workflow the lists of `stored`'s profile in use make, with every
/// exit of a text recording that stands for `choice` changed by
/// `change`, kept for the recording as a changed workflow that runs.
///
/// The test makes it itself, past the check that keeps a person from
/// storing such a change until the end carries it out
/// (`workflow::edit::carried_out`).
fn changed_for(
    stored: &AppSettings,
    choice: &EndChoice,
    change: impl Fn(&mut Vec<Step>),
) -> Followed {
    changed_where(stored, choice, false, change)
}

/// [`changed_for`] with the exits out of a circle where a spoken
/// instruction is recorded (`after_instruction`) or a text recording's.
pub(super) fn changed_where(
    stored: &AppSettings,
    choice: &EndChoice,
    after_instruction: bool,
    change: impl Fn(&mut Vec<Step>),
) -> Followed {
    let values = ProfileValues::from_settings(stored);
    let hold_ms = stored.hold_threshold_ms;
    let platform = KeyPlatform::current();
    let library = stored.keyboard_implementation;
    let mut kept = danywhere_core::workflow::make(&values, hold_ms, platform, library);
    let mut workflow =
        danywhere_core::workflow::edit::with_origins(&kept.made.workflow, &kept.made);
    let mut changed = 0;
    for exit in &mut workflow.exits {
        let stands_for = kept.made.origins.get(&exit.id) == Some(&Origin::Ends(choice.clone()));
        let in_instruction = exit
            .steps
            .iter()
            .any(|step| step.action == Action::PostProcessWithInstruction);
        if stands_for && in_instruction == after_instruction {
            change(&mut exit.steps);
            changed += 1;
        }
    }
    assert!(
        changed > 0,
        "no exit stands for {choice:?} (after an instruction: {after_instruction})"
    );
    let sha = danywhere_core::workflow::stored::checksum(&values, hold_ms, platform, library);
    kept.values.workflow = Some(danywhere_core::workflow::stored::stored_form(
        &workflow, &sha, false,
    ));
    kept.made.workflow = workflow;
    kept.runs = true;
    Followed {
        layer: stored.active_profile_id.clone(),
        kept: Arc::new(kept),
    }
}

/// The snapshot of a dictation with `settings` that ended as `choice`
/// after its recording followed the workflow `change` makes of the lists'.
fn ended_through(
    settings: AppSettings,
    choice: EndChoice,
    change: impl Fn(&mut Vec<Step>),
) -> DictationSnapshot {
    let mut stored = settings;
    ensure_profiles(&mut stored);
    let followed = changed_for(&stored, &choice, change);
    danywhere_core::dictation_snapshot::build_followed(
        SnapshotInputs {
            recording_began_ms: 0,
            stored: &stored,
            own_profile: None,
            end: &choice,
            binding_id: START,
            transcribed_with_end_values: false,
            streaming: false,
            session: 1,
            cancel_generation: 0,
            collected: &danywhere_core::context_collection::NoCollection,
        },
        Some(&followed),
    )
}

/// `settings` whose end [`PLAIN`] has the box "Post-process": its entry
/// post-processes every dictation it ends.
pub(super) fn plain_post_processes(mut settings: AppSettings) -> AppSettings {
    settings
        .end_keys
        .iter_mut()
        .find(|end| end.id == PLAIN)
        .expect("the plain end")
        .post_processes = true;
    settings
}

pub(super) fn without(action: Action) -> impl Fn(&mut Vec<Step>) {
    move |steps| steps.retain(|step| step.action != action)
}

fn post_process_inserted(steps: &mut Vec<Step>) {
    let after = steps
        .iter()
        .position(|step| step.action == Action::Recognize)
        .expect("an end recognizes");
    steps.insert(after + 1, Step::of(Action::PostProcess));
}

fn enter_after_the_text(steps: &mut Vec<Step>) {
    let at = steps
        .iter()
        .position(|step| step.action == Action::Insert)
        .expect("an end inserts");
    steps.insert(at + 1, Step::with_key(Action::SendKey, "Enter"));
}

/// What a dictation pasted: its text and what it appended.
fn pastes(events: &[Event]) -> Vec<(String, String)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Paste {
                text, append_text, ..
            } => Some((text.clone(), append_text.clone())),
            _ => None,
        })
        .collect()
}

/// Whether the flow asked for post-processing.
fn asked_to_post_process(events: &[Event]) -> bool {
    events.iter().any(|event| {
        matches!(
            event,
            Event::PostProcess {
                post_process: true,
                ..
            }
        )
    })
}

// ---- 1: the end follows the exit, not its entry --------------------------

#[test]
fn an_exit_without_post_processing_sends_no_text_though_its_entry_post_processes() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let snapshot = ended_through(
        plain_post_processes(post_process_settings(&url)),
        EndChoice::Key(PLAIN.to_string()),
        without(Action::PostProcess),
    );
    assert!(snapshot.end.post_processes, "the entry post-processes");
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let events = ports.take_events();
    assert_eq!(requests.try_iter().count(), 0, "a request went out");
    assert!(!asked_to_post_process(&events));
    let pasted = pastes(&events);
    assert_eq!(pasted.len(), 1, "{pasted:?}");
    assert_ne!(pasted[0].0, "polished");
}

#[test]
fn an_exit_with_post_processing_post_processes_though_its_entry_does_not() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let choice = EndChoice::Key(PLAIN.to_string());
    let snapshot = ended_through(post_process_settings(&url), choice, post_process_inserted);
    assert!(
        !snapshot.end.post_processes,
        "the entry doesn't post-process"
    );
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let events = ports.take_events();
    assert_eq!(requests.try_iter().count(), 1);
    assert_eq!(
        pastes(&events).first().map(|(text, _)| text.as_str()),
        Some("polished")
    );
}

#[test]
fn an_exit_without_insert_keeps_the_text_in_history_only() {
    let (url, _requests) = llm_server(vec![]);
    let snapshot = ended_through(
        with_end(post_process_settings(&url), PLAIN, "{Enter}", false),
        EndChoice::Key(PLAIN.to_string()),
        |steps| {
            steps.retain(|step| {
                !matches!(
                    step.action,
                    Action::Insert | Action::TypeText | Action::SendKey
                )
            })
        },
    );
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let events = ports.take_events();
    assert_eq!(pastes(&events), Vec::<(String, String)>::new());
    assert!(!events
        .iter()
        .any(|event| matches!(event, Event::PressKeys(_) | Event::LeftOnClipboard(_))));
    assert_eq!(ports.entries().len(), 1);
}

#[test]
fn an_exit_with_enter_presses_it_after_the_text_though_its_entry_appends_nothing() {
    let (url, _requests) = llm_server(vec![]);
    let snapshot = ended_through(
        with_end(post_process_settings(&url), PLAIN, "", false),
        EndChoice::Key(PLAIN.to_string()),
        enter_after_the_text,
    );
    assert_eq!(snapshot.end.append_text, "");
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let pasted = pastes(&ports.take_events());
    assert_eq!(pasted.len(), 1, "{pasted:?}");
    assert_eq!(pasted[0].1, "{Enter}");
}

#[test]
fn an_exit_without_enter_presses_none_though_its_entry_appends_it() {
    let (url, _requests) = llm_server(vec![]);
    let snapshot = ended_through(
        with_end(post_process_settings(&url), PLAIN, "{Enter}", false),
        EndChoice::Key(PLAIN.to_string()),
        without(Action::SendKey),
    );
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let pasted = pastes(&ports.take_events());
    assert_eq!(pasted.len(), 1, "{pasted:?}");
    assert_eq!(pasted[0].1, "");
}

/// What the redo for the application in front gives where that
/// application's profile is the dictation's own (choosing the profile by
/// application on, an application assigned): nothing redone, the text as
/// it was, with the dictation's own values and end
/// (`profile_redo::for_insert`).
fn redo_in_the_same_profile(snapshot: &DictationSnapshot) -> ForInsert {
    ForInsert {
        text: None,
        values: snapshot.values.clone(),
        end: snapshot.end.clone(),
        post_process_failure: None,
        other_profile: false,
        carried: None,
    }
}

#[test]
fn a_redo_look_in_the_dictation_s_own_profile_keeps_the_exit_s_steps() {
    // Enter added to the exit: the application in front has the
    // dictation's own profile, so nothing is redone, and the text goes as
    // its exit says.
    let (url, _requests) = llm_server(vec![]);
    let snapshot = ended_through(
        with_end(post_process_settings(&url), PLAIN, "", false),
        EndChoice::Key(PLAIN.to_string()),
        enter_after_the_text,
    );
    let ports = FakePorts::new(Script {
        redo: Some(redo_in_the_same_profile(&snapshot)),
        ..Script::default()
    });
    finish(&ports, snapshot);
    let events = ports.take_events();
    assert!(events
        .iter()
        .any(|event| matches!(event, Event::RedoLookedAt(_))));
    let pasted = pastes(&events);
    assert_eq!(pasted.len(), 1, "{pasted:?}");
    assert_eq!(pasted[0].1, "{Enter}");
}

#[test]
fn a_redo_look_in_the_dictation_s_own_profile_inserts_nothing_the_exit_doesnt() {
    let (url, _requests) = llm_server(vec![]);
    let snapshot = ended_through(
        with_end(post_process_settings(&url), PLAIN, "{Enter}", false),
        EndChoice::Key(PLAIN.to_string()),
        |steps| {
            steps.retain(|step| {
                !matches!(
                    step.action,
                    Action::Insert | Action::TypeText | Action::SendKey
                )
            })
        },
    );
    let ports = FakePorts::new(Script {
        redo: Some(redo_in_the_same_profile(&snapshot)),
        ..Script::default()
    });
    finish(&ports, snapshot);
    let events = ports.take_events();
    assert_eq!(pastes(&events), Vec::<(String, String)>::new());
    assert!(!events
        .iter()
        .any(|event| matches!(event, Event::PressKeys(_) | Event::LeftOnClipboard(_))));
}

// ---- 3: no text to anybody the exit doesn't name, on every way ---------

/// A DanyWhere server's session that offers its own model and hands on to
/// OpenAI, and answers every job.
fn serving() -> FakeServer {
    let server = FakeServer::default();
    server.connected(
        "trooper-frankfurt",
        PostProcessOffer {
            models: vec![OfferedLlm {
                id: SERVER_MODEL.to_string(),
            }],
            forwards: vec!["openai".to_string()],
            knows: PostProcessOffer::known_requirements(),
            ..Default::default()
        },
    );
    server.answers(Ok(JobDone {
        text: "Server text.".to_string(),
        ..Default::default()
    }));
    server
}

/// Runs a dictation with `settings` that ends through the end [`PLAIN`],
/// whose entry post-processes and whose exit lost its post-processing step, with `server`; gives how
/// many jobs the server ran.
fn without_post_processing_on(settings: AppSettings, server: Option<FakeServer>) -> usize {
    let snapshot = ended_through(
        plain_post_processes(settings),
        EndChoice::Key(PLAIN.to_string()),
        without(Action::PostProcess),
    );
    assert!(snapshot.end.post_processes, "the entry post-processes");
    assert!(!snapshot.post_process);
    let ports = FakePorts::new(Script {
        server_session: server.clone(),
        ..Script::default()
    });
    finish(&ports, snapshot);
    let events = ports.take_events();
    assert!(!asked_to_post_process(&events));
    assert_eq!(pastes(&events).len(), 1);
    server.map(|server| server.ran().len()).unwrap_or_default()
}

#[test]
fn no_text_goes_to_the_provider_from_here() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let jobs = without_post_processing_on(post_process_settings(&url), None);
    assert_eq!(jobs, 0);
    assert_eq!(requests.try_iter().count(), 0);
}

#[test]
fn no_text_goes_to_the_server_s_own_model() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let jobs = without_post_processing_on(server_model_settings(&url), Some(serving()));
    assert_eq!(jobs, 0);
    assert_eq!(requests.try_iter().count(), 0);
}

#[test]
fn no_text_goes_to_the_server_to_hand_on() {
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut settings = post_process_settings(&url);
    settings.server_address = "wss://server.example:8443".to_string();
    settings.server_post_processing = ServerPostProcessing::Forward;
    let jobs = without_post_processing_on(settings, Some(serving()));
    assert_eq!(jobs, 0);
    assert_eq!(requests.try_iter().count(), 0);
}

#[test]
fn no_text_goes_to_the_local_model() {
    // The local model's place: a request would start its helper, which
    // isn't there in a test; asked, the dictation would fail its
    // post-processing and say so.
    let (url, requests) = llm_server(vec![("200 OK", POLISHED)]);
    let mut settings = post_process_settings(&url);
    settings.post_process_provider_id =
        danywhere_core::settings::LOCAL_MODEL_PROVIDER_ID.to_string();
    let snapshot = ended_through(
        plain_post_processes(settings),
        EndChoice::Key(PLAIN.to_string()),
        without(Action::PostProcess),
    );
    assert!(snapshot.end.post_processes, "the entry post-processes");
    assert!(!snapshot.post_process);
    let ports = FakePorts::new(Script::default());
    finish(&ports, snapshot);
    let events = ports.take_events();
    assert!(!asked_to_post_process(&events));
    assert!(!events
        .iter()
        .any(|event| matches!(event, Event::Raise(_) | Event::RaiseWithoutOverlay(_))));
    assert_eq!(requests.try_iter().count(), 0);
}

#[test]
fn a_text_redone_for_another_profile_goes_in_as_that_profile_s_changed_exit_says() {
    // The dictation's own exit is the lists'; the application in front
    // has another profile, whose exit of the same end a person changed to
    // press Enter after the text, which its entry doesn't append.
    let (url, _requests) = llm_server(vec![]);
    let snapshot = snapshot_of(
        with_end(post_process_settings(&url), PLAIN, "", false),
        None,
        EndChoice::Key(PLAIN.to_string()),
    );
    assert!(snapshot.carried.is_none());
    let mut steps = danywhere_core::end_steps::ExitSteps::of_end(
        &snapshot.end,
        snapshot.values.post_process_mode,
    )
    .steps;
    enter_after_the_text(&mut steps);
    let ports = FakePorts::new(Script {
        redo: Some(ForInsert {
            text: None,
            values: snapshot.values.clone(),
            end: snapshot.end.clone(),
            post_process_failure: None,
            other_profile: true,
            carried: Some(steps),
        }),
        ..Script::default()
    });
    finish(&ports, snapshot);
    let pasted = pastes(&ports.take_events());
    assert_eq!(pasted.len(), 1, "{pasted:?}");
    assert_eq!(pasted[0].1, "{Enter}");
}

// ---- The keys of a dictation follow its end's work ---------------------------

type WentOut = Vec<(&'static str, Vec<danywhere_core::append_text::AppendKey>)>;

/// What left the app at the end of a dictation that puts its text where
/// `goes` says (`None`: only into History), in order: where its text went and
/// the keys right after it, or keys on their own.
fn went_out(goes: Option<Action>, ended_by: &str, kept: &[&str], script: Script) -> WentOut {
    let its_key = Step::with_key(Action::SendKey, danywhere_core::workflow::PRESSED_KEY);
    let last: Vec<Step> = goes.map(Step::of).into_iter().chain([its_key]).collect();
    went_out_by(&last, ended_by, kept, script)
}

/// The same at an end whose last steps are `last`.
fn went_out_by(last: &[Step], ended_by: &str, kept: &[&str], script: Script) -> WentOut {
    let (url, _requests) = llm_server(vec![]);
    let at = Some(std::time::Instant::now());
    let kept = danywhere_core::workflow::orders::KeptKeys {
        keys: kept.iter().map(|key| (Some(key.to_string()), at)).collect(),
        since: at,
        until: at,
    };
    let snapshot = ended_through(
        with_end(post_process_settings(&url), PLAIN, "", false),
        EndChoice::Key(PLAIN.to_string()),
        |steps| {
            steps.retain(|step| ![Action::Insert, Action::AppendTyped].contains(&step.action));
            steps.extend_from_slice(last);
        },
    );
    let ports = FakePorts::new(script);
    finish(&ports, snapshot.ended_by(ended_by, kept));
    let events = ports.take_events().into_iter();
    events
        .filter_map(|event| match event {
            Event::Paste { append_text, .. } => {
                let keys = danywhere_core::append_text::for_value(&append_text).keys;
                Some(("pasted", keys))
            }
            Event::LeftOnClipboard(_) => Some(("on the clipboard", Vec::new())),
            Event::PressKeys(keys) => Some(("pressed", keys)),
            Event::AskedForTyped => Some(("asked", Vec::new())),
            Event::LetTypedOut => Some(("typed", Vec::new())),
            _ => None,
        })
        .collect()
}

#[test]
fn the_keys_of_a_dictation_go_out_once_its_end_is_done_and_without_a_text_not_at_all() {
    let [f9, tab, space] =
        ["f9", "tab", "space"].map(|key| danywhere_core::end_run::key_of(key).expect("a key"));
    let played = |goes: Option<Action>, ended_by: &str, kept: &[&str]| {
        went_out(goes, ended_by, kept, Script::default())
    };
    let inserts = Some(Action::Insert);
    let own = played(inserts.clone(), "space", &[]);
    assert_eq!(own, [("pasted", vec![space])]);
    // A command names no key, and its text goes in all the same.
    let by_command = played(inserts.clone(), "toggle", &[]);
    assert_eq!(by_command, [("pasted", vec![])]);

    // Those pressed during the recording come first; nothing was typed.
    let kept = ["f9", "tab"];
    let all = vec![f9, tab, space];
    let asked = ("asked", vec![]);
    let pasted = played(inserts.clone(), "space", &kept);
    assert_eq!(pasted, [asked.clone(), ("pasted", all.clone())]);
    let copied = played(Some(Action::Clipboard), "space", &kept);
    let then_pressed = [
        asked.clone(),
        ("on the clipboard", vec![]),
        ("pressed", all.clone()),
    ];
    assert_eq!(copied, then_pressed);
    assert_eq!(played(None, "space", &kept), [asked, ("pressed", all)]);

    for goes in [inserts, Some(Action::Clipboard), None] {
        let nothing_said = Script {
            recording: None,
            ..Script::default()
        };
        let went = went_out(goes.clone(), "space", &kept, nothing_said);
        assert_eq!(went, [], "{goes:?}");
    }
}

/// The text goes in, and the key is handed on where it is refused and told of
/// (`OwnKeys::send`), once, whatever else would follow.
#[test]
fn a_key_that_cant_be_sent_follows_the_text_to_where_that_is_told() {
    // Modifiers alone go out on no system.
    let cant = danywhere_core::append_text::AppendKey::named("option").expect("modifiers");
    assert!(danywhere_core::end_run::cant_send_here(cant));
    let asked = ("asked", vec![]);
    for (ended_by, kept) in [("option", vec![]), ("space", vec!["option", "option"])] {
        let said = |went: WentOut| went.into_iter().filter(|one| *one != asked);
        let inserts = went_out(Some(Action::Insert), ended_by, &kept, Script::default());
        assert!(said(inserts).eq([("pasted", vec![cant])]), "{ended_by}");
        let history = went_out(None, ended_by, &kept, Script::default());
        assert!(said(history).eq([("pressed", vec![cant])]), "{ended_by}");
    }
}

/// What its end throws away is gone as the recording stops, before anything of
/// the dictation goes out.
#[test]
fn what_an_end_throws_away_goes_first() {
    let (url, _requests) = llm_server(vec![]);
    let (since, until) = (std::time::Instant::now(), std::time::Instant::now());
    let kept = danywhere_core::workflow::orders::KeptKeys {
        since: Some(since),
        until: Some(until),
        ..Default::default()
    };
    for drops_typed in [false, true] {
        let snapshot = ended_through(
            post_process_settings(&url),
            EndChoice::Key(PLAIN.to_string()),
            without(Action::AppendTyped),
        );
        let ports = FakePorts::new(Script::default());
        let snapshot = DictationSnapshot {
            drops_typed,
            ..snapshot.ended_by("space", kept.clone())
        };
        finish(&ports, snapshot);
        let events = ports.take_events();
        let dropped = Event::DroppedTyped(since, until);
        let at = events.iter().position(|event| *event == dropped);
        assert_eq!(at, drops_typed.then_some(0), "{events:?}");
        assert_eq!(pastes(&events).len(), 1);
    }
}

/// An end as every one is out of the box, whatever was typed: one insertion,
/// and nothing is asked for it. Only a key behind the typed ones waits for them.
#[test]
fn what_was_typed_goes_out_between_only_where_a_step_follows_it() {
    let [insert, typed] = [Action::Insert, Action::AppendTyped].map(Step::of);
    let enter = Step::with_key(Action::SendKey, "Enter");
    let key = danywhere_core::end_run::key_of("Enter").expect("a key");
    let played = |last: &[&Step], typed_waits| {
        let last: Vec<Step> = last.iter().map(|step| (*step).clone()).collect();
        let script = Script {
            typed_waits,
            ..Script::default()
        };
        went_out_by(&last, "Enter", &[], script)
    };
    let at_once = ("pasted", vec![key]);
    for waits in [false, true] {
        let ordinary = played(&[&insert, &enter, &typed], waits);
        assert_eq!(ordinary, std::slice::from_ref(&at_once), "typed: {waits}");
    }
    let asked = ("asked", vec![]);
    let nothing_typed = played(&[&insert, &typed, &enter], false);
    assert_eq!(nothing_typed, [asked.clone(), at_once.clone()]);
    let between = [asked, ("pasted", vec![]), ("typed", vec![]), at_once];
    assert_eq!(played(&[&insert, &typed, &enter], true), between);
}
