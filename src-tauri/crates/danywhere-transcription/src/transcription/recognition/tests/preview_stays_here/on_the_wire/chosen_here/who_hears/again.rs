//! Who hears a recording once more, or not to its end: transcribed again from
//! History, also after a failure and after a restart; cancelled; and spoken on
//! after another application with another profile came to the front.
//!
//! A recording transcribed again goes where its text goes too
//! (`danywhere_core::entry_app_profile::ask_as_its_end`): by the transition it
//! ended through, as that one is set today, in the profile it was dictated with,
//! and by the model in use where that one names none. Where the transition is
//! gone it stays here as long as any box there recognizes here.

use super::*;
use crate::transcription_jobs::{JobHost, JobPostProcessing, TranscriptionJobManager};
use danywhere_core::app_profiles::{choose_at_end, settings_now, with_values, DictationProfile};
use danywhere_core::dictation_context::ContextQuery;
use danywhere_core::dictation_flow::in_progress::DictationNote;
use danywhere_core::dictation_record::DictationRecord;
use danywhere_core::dictation_snapshot::DictationSnapshot;
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::history_entry::SpokenInstruction;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::profiles::{profile_for_test, values_of, DEFAULT_PROFILE_ID};
use danywhere_core::settings::{RecordingStorageLimit, SettingsFile};
use danywhere_core::word_list_check::{Asker, CheckAnswer, CheckFailed, CheckNames};
use danywhere_core::workflow::edit::{Edit, Target};
use danywhere_core::workflow::stored::{edit_layer, settle};
use danywhere_core::workflow::Step;
use danywhere_storage::history::HistoryManager;
use std::path::Path;
use std::time::{Duration, Instant};

mod in_front;

const WORK: &str = "profile_1795300000001";
const WORKS_APP: &str = "com.example.work";
const OTHER_APP: &str = "com.example.other";
/// The key of a transition a person added; it starts there too, since Linux hears no
/// other key's end.
const ADDED: &str = "ctrl+f9";

/// A post-processing that changes nothing.
struct Unchanged;

impl CheckNames for Unchanged {
    fn check_names<'a>(
        &'a self,
        _settings: &'a AppSettings,
        _asker: &'a Asker,
        _text: &'a str,
        _candidates: &'a [danywhere_core::transcript_text::WordListMatch],
    ) -> CheckAnswer<'a> {
        let none = danywhere_core::failed_request::Reached::No;
        Box::pin(async move { Err(CheckFailed::new("no check here", none)) })
    }
}

impl JobPostProcessing for Unchanged {
    fn post_process(
        &self,
        _settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        _context: &ContextQuery,
        _prompt_ids: Option<&[String]>,
        _spoken_instruction: Option<&str>,
    ) -> ProcessedTranscription {
        ProcessedTranscription {
            final_text: transcription.to_string(),
            post_processed_text: post_process.then(|| transcription.to_string()),
            post_process_prompt: None,
            post_process_prompt_name: None,
            post_process_details: Default::default(),
            post_process_failure: None,
            post_process_sent: None,
            post_process_failed_step: None,
            let_go: false,
            post_process_effort_refused_by: None,
            post_process_server_fallback: false,
            context_entry_ids: Vec::new(),
            context_outcome: None,
            pieces_sent: Vec::new(),
        }
    }
}

/// The boxes of a new installation that recognize on this computer.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Here {
    None,
    /// Those of a key let go of.
    LetGo,
    Every,
}

/// A new installation with the server's model, and `here`.
fn installed(here: Here) -> AppSettings {
    let [(_, mut settings), _] = set_up();
    match here {
        Here::None => {}
        Here::LetGo => keys_here(&mut settings, |on| on == "release"),
        Here::Every => keys_here(&mut settings, |_| true),
    }
    settings.onboarding_completed = true;
    in_use(&settings)
}

/// `settings` with a profile for [`WORKS_APP`] whose boxes are `here`, and which
/// is not the one in use.
fn with_work(mut settings: AppSettings, here: Here) -> AppSettings {
    let values = installed(here).default_values.expect("its values");
    let mut work = profile_for_test(&settings, WORK, "Work", |_| {});
    work.values = values;
    work.own.insert("workflow".to_string());
    work.apps = vec![WORKS_APP.to_string()];
    settings.profiles.push(work);
    settings.profile_auto_by_app = true;
    settings
}

/// `settings` with a speech model of this computer, chosen in the profile in use.
fn with_this_computers_model(mut settings: AppSettings) -> AppSettings {
    let values = settings.default_values.as_mut().expect("its values");
    values.selected_model = on_this_computer(&id(TURBO));
    in_use(&settings)
}

/// `settings` with one more end of the recording in the workflow of the profile
/// `layer`, on [`ADDED`], whose box recognizes on this computer.
fn with_an_end_added(mut settings: AppSettings, layer: &str) -> AppSettings {
    let (_, exit) = dictated(&settings, layer, By::Press, false);
    let mut steps = exit.steps.clone();
    for step in steps.iter_mut() {
        if step.action == Action::Recognize {
            let here = serde_json::json!(on_this_computer(&id(TURBO)));
            step.values.insert("selected_model".to_string(), here);
        }
    }
    let pressed = |[from, to]: [u32; 2], steps| Edit::AddExit {
        from: Target::Circle(from),
        on: On::Press,
        keys: Some(ADDED.to_string()),
        ms: None,
        to: Target::Circle(to),
        steps,
        like: None,
    };
    let starts = vec![Step::of(Action::StartRecording)];
    let edits = vec![
        pressed([REST, exit.from], starts),
        pressed([exit.from, REST], steps),
    ];
    let add = Edit::Several { edits };
    edit_layer(&mut settings, layer, &add, append_platform()).expect("they are added");
    settle(&mut settings, system_platform(), None);
    in_use(&settings)
}

fn append_platform() -> danywhere_core::append_text::KeyPlatform {
    danywhere_core::append_text::KeyPlatform::current()
}

/// What ended the dictation.
#[derive(Debug, Clone, Copy, PartialEq)]
enum By {
    Press,
    LetGo,
    Command,
    /// The press of [`ADDED`].
    Added,
}

/// A dictation in the profile `layer` that ended `by` that, after a `spoken`
/// instruction or without, and the transition it took.
fn dictated(
    settings: &AppSettings,
    layer: &str,
    by: By,
    spoken: bool,
) -> (DictationSnapshot, Exit) {
    let values = values_of(settings, layer).expect("the profile");
    let run = with_values(settings, Some(&values));
    let (platform, library) = (system_platform(), run.keyboard_implementation);
    let followed = Followed {
        layer: layer.to_string(),
        kept: KeptWorkflows::default().of(&run, platform, library),
    };
    let made = &followed.kept.made;
    let instruction = of_an_instruction(&made.workflow.exits);
    let on = match by {
        By::Press | By::Added => On::Press,
        By::LetGo => On::Release,
        By::Command => On::Command,
    };
    let taken = made.workflow.exits.iter().find_map(|exit| {
        let recognizes = exit.steps.iter().any(|one| one.action == Action::Recognize);
        let added = exit.keys.as_deref() == Some(ADDED);
        let it = exit.on == on && added == (by == By::Added) && recognizes;
        match made.origins.get(&exit.id) {
            Some(Origin::Ends(end)) if it && instruction.contains(&exit.from) == spoken => {
                Some((end.clone(), exit.clone()))
            }
            _ => None,
        }
    });
    let (end, exit) = taken.unwrap_or_else(|| panic!("no end by {by:?}"));
    let inputs = SnapshotInputs {
        stored: settings,
        own_profile: (layer != settings.active_profile_id).then(|| DictationProfile {
            id: layer.to_string(),
            values,
        }),
        end: &end,
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &NoCollection,
        recording_began_ms: 0,
    };
    let ended = Some((followed.clone(), exit.id.clone()));
    let snapshot = build_at_end(inputs, ended, None, spoken);
    let snapshot = match spoken {
        true => snapshot.with_spoken_instruction(false),
        false => snapshot,
    };
    (snapshot, exit)
}

/// What the dictation left in History.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Left {
    Text,
    /// An entry without a text: its transcription failed.
    NoText,
    /// A recording alone, which the next start gives an entry.
    Cut,
}

fn history_in(dir: &Path) -> Arc<HistoryManager> {
    let history = HistoryManager::open(
        &dir.join("history"),
        Arc::new(RecordingSink::default()),
        Arc::new(|| RecordingStorageLimit::Unlimited),
    );
    Arc::new(history.expect("open History"))
}

/// Who transcribed it again, by the recordings the server got and the text.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Heard {
    Here,
    /// The server, so many recordings.
    Server(usize),
    /// Neither of the two: the server got so many.
    Otherwise(usize),
}

/// A dictation with `then`, and a click on "Re-transcribe" with `now`.
fn heard_again(
    wire: &Wire,
    [then, now]: [&AppSettings; 2],
    layer: &str,
    (by, spoken): (By, bool),
    left: Left,
) -> Heard {
    let (snapshot, _) = dictated(then, layer, by, spoken);
    let dir = tempfile::tempdir().expect("a folder");
    let (_, fakes) = crate::transcription::testing::manager(dir.path());
    fakes.settings.write(serde_json::to_value(now).unwrap());
    let loaded = danywhere_core::settings::load(&*fakes.settings);
    let stays = danywhere_core::step_models::stays_while_spoken;
    assert_eq!(stays(&loaded), stays(now), "the workflow as it is read");

    let mut history = history_in(dir.path());
    let sound: Vec<f32> = (0..16_000).map(|i| 0.4 * (i as f32 * 0.05).sin()).collect();
    let recordings = history.recordings_dir().to_path_buf();
    let entry = if left == Left::Cut {
        let note = DictationNote::of_dictation(&snapshot);
        danywhere_storage::dictation_history::save_recording_now(&recordings, &sound, &note)
            .expect("saved");
        // Only what is from before a start counts as left behind.
        std::thread::sleep(Duration::from_millis(1100));
        history = history_in(dir.path());
        let mut made = history.keep_recordings_without_entry().expect("entries");
        assert_eq!(made.len(), 1);
        made.remove(0).id
    } else {
        danywhere_storage::recording::save_recording(recordings.join("a.opus"), &sound).unwrap();
        let end = snapshot.recorded_end();
        let record = DictationRecord::of_recorded_end(&then.profiles, layer, end, None, None);
        let text = if left == Left::Text { "hallo" } else { "" };
        let instruction = spoken.then(|| SpokenInstruction {
            text: "kurz".to_string(),
            samples: sound.clone(),
        });
        let saved = history.save_entry_with_record(
            "a.opus".to_string(),
            text.to_string(),
            false,
            None,
            Default::default(),
            instruction,
            Some(record),
        );
        saved.expect("saved").id
    };

    let jobs = TranscriptionJobManager::new(JobHost {
        history: history.clone(),
        transcription: Arc::new(wire.test.manager.clone()),
        settings: fakes.settings.clone(),
        events: Arc::new(RecordingSink::default()),
        surface: fakes.surface.clone(),
        notices: fakes.notices.clone(),
        post_processing: Arc::new(Unchanged),
        work: Default::default(),
    });
    let before = wire.arrived();
    jobs.retry(entry);
    let until = Instant::now() + Duration::from_secs(20);
    while jobs.at_work() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    let posted = wire.arrived().1 - before.1;
    let entry = danywhere_core::job_history::JobHistory::entry(&*history, entry);
    let text = entry.expect("read").expect("the entry").transcription_text;
    match (posted, text.as_str()) {
        (0, RecordingRuns::TEXT) => Heard::Here,
        (posted, FROM_THE_STUB) if posted > 0 => Heard::Server(posted),
        (posted, _) => Heard::Otherwise(posted),
    }
}

/// The server, which still holds its model from the dictation before. One for each
/// row: a job goes on with a model that is loaded on this computer, whatever the
/// next one's is (`needs_model_load`).
fn after_a_dictation() -> Wire {
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    let servers = installed(Here::None).selected_model;
    wire.test.manager.initiate_model_load(&servers, false);
    wire
}

#[rustfmt::skip]
#[test]
fn a_recording_transcribed_again_goes_where_the_transition_it_ended_through_says_today() {
    let [none, let_go, every] = [Here::None, Here::LetGo, Here::Every].map(installed);
    let (defaults, server) = (DEFAULT_PROFILE_ID, Heard::Server(1));
    let [work, work_let_go, mut work_own] = [Here::Every, Here::LetGo, Here::None].map(|here| with_work(none.clone(), here));
    let (added, work_added) = (with_an_end_added(none.clone(), defaults), with_an_end_added(work_let_go.clone(), WORK));
    let picked = with_this_computers_model(none.clone());
    work_own.profiles.last_mut().expect("Work").values.selected_model = on_this_computer(&id(TURBO));
    let rows = [
        ([&every, &every], defaults, (By::Press, false), Left::Text, Heard::Here, "every box is here: pressed"),
        ([&every, &every], defaults, (By::LetGo, false), Left::Text, Heard::Here, "every box is here: let go of"),
        ([&every, &every], defaults, (By::Command, false), Left::Text, Heard::Here, "every box is here: a command"),
        ([&every, &every], defaults, (By::Press, true), Left::Text, Heard::Here, "every box is here: with an instruction"),
        ([&every, &every], defaults, (By::Press, false), Left::NoText, Heard::Here, "every box is here: after a failure"),
        ([&every, &every], defaults, (By::Press, false), Left::Cut, Heard::Here, "every box is here: after a restart"),
        ([&let_go, &let_go], defaults, (By::LetGo, false), Left::Text, Heard::Here, "only letting go is here: let go of"),
        ([&let_go, &let_go], defaults, (By::Press, false), Left::Text, server, "only letting go is here: pressed"),
        ([&none, &none], defaults, (By::Press, false), Left::Text, server, "no box is here"),
        ([&none, &none], defaults, (By::Press, true), Left::Text, Heard::Server(2), "no box is here: with an instruction"),
        ([&work, &work], WORK, (By::Press, false), Left::Text, Heard::Here, "dictated in a profile that is all here, another is in use"),
        ([&none, &every], defaults, (By::Press, false), Left::Text, Heard::Here, "its box is here only since"),
        ([&every, &none], defaults, (By::Press, false), Left::Text, server, "its box is here no more"),
        ([&added, &added], defaults, (By::Added, false), Left::Text, Heard::Here, "an end added to the workflow"),
        // The model in use counts where no box names one, as it always did.
        ([&none, &picked], defaults, (By::Press, false), Left::Text, Heard::Here, "no box names one: a model of this computer chosen since"),
        ([&picked, &none], defaults, (By::Press, true), Left::Text, Heard::Server(2), "no box names one: a server's chosen since"),
        ([&work_own, &work_own], WORK, (By::Press, false), Left::Text, server, "no box names one: the model in use, not its profile's"),
        // Its transition is gone.
        ([&added, &every], defaults, (By::Added, false), Left::Text, Heard::Here, "gone since, every box is here"),
        ([&added, &let_go], defaults, (By::Added, false), Left::Text, Heard::Here, "gone since, only letting go is here"),
        ([&added, &none], defaults, (By::Added, false), Left::Text, server, "gone since, no box is here"),
        ([&work_added, &work_let_go], WORK, (By::Added, false), Left::Text, Heard::Here, "gone since from a profile where only letting go is here, another is in use"),
        // Its profile is gone: the one in use counts.
        ([&work, &every], WORK, (By::Press, false), Left::Text, Heard::Here, "its profile is gone, every box in use is here"),
        ([&work, &let_go], WORK, (By::Press, false), Left::Text, Heard::Here, "its profile is gone, only letting go is here in the one in use"),
        ([&work, &none], WORK, (By::Press, false), Left::Text, server, "its profile is gone, no box in use is here"),
    ];
    let mut wrong = Vec::new();
    for (settings, layer, end, left, said, why) in &rows {
        let found = heard_again(&after_a_dictation(), *settings, layer, *end, *left);
        if found != *said {
            wrong.push(format!("{why}: {found:?}, not {said:?}"));
        }
    }
    let (all, no) = (rows.len(), wrong.len());
    assert!(wrong.is_empty(), "{no} of {all}:\n{}", wrong.join("\n"));
}

/// The box of a key let go of is deleted since, while the key stands in the list of
/// keys as before: its transition is gone all the same, and another box recognizes
/// here.
#[test]
fn a_recording_whose_box_alone_was_deleted_since_stays_here_where_any_box_does() {
    let then = with_an_end_added(installed(Here::None), DEFAULT_PROFILE_ID);
    let (_, exit) = dictated(&then, DEFAULT_PROFILE_ID, By::LetGo, false);
    let mut now = then.clone();
    let remove = Edit::RemoveExit { exit: exit.id };
    edit_layer(&mut now, DEFAULT_PROFILE_ID, &remove, append_platform()).expect("it goes");
    settle(&mut now, system_platform(), None);
    let now = in_use(&now);
    let end = (By::LetGo, false);
    let wire = after_a_dictation();
    let found = heard_again(&wire, [&then, &now], DEFAULT_PROFILE_ID, end, Left::Text);
    assert_eq!(found, Heard::Here);
}

/// What reached the server so far, once nothing more came for a while; of a
/// stream that is still open too.
fn come_to_rest(wire: &Wire) -> (usize, usize) {
    let now = || (streamed(&wire.stub), posted(&wire.stub));
    let mut last = now();
    let mut since = Instant::now();
    while since.elapsed() < Duration::from_millis(400) {
        std::thread::sleep(Duration::from_millis(20));
        if now() != last {
            (last, since) = (now(), Instant::now());
        }
    }
    last
}

/// "The recording is gone: nothing recognized, nothing in History."
#[test]
fn after_a_cancel_nothing_of_the_recording_goes_out() {
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    for (here, hears) in [(Here::LetGo, false), (Here::None, true)] {
        let before = wire.arrived();
        wire.speak(&installed(here));
        if hears {
            assert!(wait_until(|| streamed(&wire.stub) > before.0), "spoken");
        }
        wire.test.manager.cancel_stream();
        let (bytes, recordings) = wire.arrived();
        assert_eq!(bytes > before.0, hears, "while it was spoken, {here:?}");
        assert_eq!(recordings, before.1, "no recording, {here:?}");
        assert_eq!(come_to_rest(&wire), (bytes, recordings), "after it");
    }
}

/// Cancelled while the server is at the recording, or while DanyWhere waits to
/// ask a busy one again: it isn't asked again.
#[test]
fn a_cancel_while_it_is_recognized_asks_the_server_no_second_time() {
    for status in [200, 503] {
        let wire = Wire::open(&RecordingPreview::default(), &[]);
        let slow = Duration::from_millis(if status == 200 { 1500 } else { 0 });
        wire.stub.handle(
            AUDIO,
            Arc::new(move |request| match request.method.as_str() {
                "POST" => Answer::json(status, r#"{"text":"zu spät"}"#)
                    .with_header("Retry-After", "1")
                    .after(slow),
                _ => Answer::live(&[(0, CREATED)]),
            }),
        );
        let settings = installed(Here::None);
        wire.speak(&settings);
        let manager = wire.test.manager.clone();
        let before = posted(&wire.stub);
        let run = std::thread::spawn(move || {
            manager.transcribe_recording(vec![0.25; RECORDED], &settings)
        });
        assert!(wait_until(|| posted(&wire.stub) > before), "{status}");
        wire.test.manager.cancel_transcription();
        assert!(run.join().expect("it ends").is_err(), "{status}: no text");
        std::thread::sleep(Duration::from_millis(2500));
        assert_eq!(posted(&wire.stub), before + 1, "{status}");
    }
}

/// The application `front` comes to the front while a recording of the defaults'
/// runs: the app re-registers its keys then, for the profile a recording would end
/// with (`shortcut::profile_sync`), the overlay names that one, and who carries
/// the live sound hears of it.
fn comes_to_the_front(wire: &Wire, settings: &AppSettings, front: &str) {
    let change = choose_at_end(settings, None, Some(front));
    let ends_in = change.and_then(|change| change.own).map(|own| own.id);
    let work = (front == WORKS_APP).then(|| WORK.to_string());
    assert_eq!(ends_in, work, "the profile it would end with now");
    let ends_with = settings_now(settings, Some(front));
    wire.test.manager.profile_in_front(&ends_with);
}

/// As long as a profile is in front in which the recording may end on this
/// computer, nothing more of it goes out while it is spoken. What was spoken
/// before is the server's already; what follows in the first profile goes there
/// again.
#[test]
fn nothing_more_goes_out_while_the_profile_in_front_may_end_it_here() {
    let wire = Wire::open(&RecordingPreview::default(), &[]);
    let work = |here| with_work(installed(Here::None), here);
    let mut by_its_model = work(Here::None);
    by_its_model.profiles[0].values.selected_model = on_this_computer(&id(ULTRA));
    let mut wrong = Vec::new();
    for (in_front, settings, hears) in [
        ("no end is here", work(Here::None), true),
        ("letting go is here", work(Here::LetGo), false),
        ("every end is here", work(Here::Every), false),
        ("its own model is here", by_its_model, false),
    ] {
        let started = wire.arrived();
        // The first part is spoken in the defaults.
        wire.speak(&settings);
        assert!(wait_until(|| streamed(&wire.stub) > started.0), "spoken");
        let before = come_to_rest(&wire);
        comes_to_the_front(&wire, &settings, WORKS_APP);
        speak(&wire.test.manager, RECORDED / FRAME);
        let there = come_to_rest(&wire);
        comes_to_the_front(&wire, &settings, OTHER_APP);
        speak(&wire.test.manager, RECORDED / FRAME);
        let back = come_to_rest(&wire);
        wire.test.manager.cancel_stream();
        wire.arrived();
        let went = [before.0 - started.0, there.0 - before.0, back.0 - there.0];
        println!("{in_front}: {went:?} bytes before, in front of it and after it");
        let heard = went.map(|bytes| bytes > 0);
        if (heard, back.1) != ([true, hears, true], started.1) {
            wrong.push(format!("{in_front}: {went:?}, not {hears} in between"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of 4:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
