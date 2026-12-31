//! DanyWhere: whom History asks for a dictation that ended through an end a
//! person drew: the provider its step "Post-process" names itself
//! (`danywhere_core::entry_app_profile::ask_as_its_end`), on each of the
//! three ways, and where it names none, the one each way asks anyway.

use super::*;
use crate::transcription::testing::manager_with_recognition;
use crate::transcription_jobs::names_tests::{descriptor, ULTRA};
use danywhere_core::append_text::KeyPlatform;
use danywhere_core::profiles::values_of;
use danywhere_core::recognition::testing::{FakeHost, RecordingRuns};
use danywhere_core::recognition::{Loaded, RunText, SharplightRecognition};
use danywhere_core::workflow::edit::{Edit, Target};
use danywhere_core::workflow::stored::{edit_layer, settle};
use danywhere_core::workflow::{Action, On, Step, Workflow, REST};
use serde_json::json;

/// The provider the end names itself; neither Mail nor the profile in use asks it.
const OWN: &str = "groq";
/// The key of the dictation, and another one.
const HERE: &str = "ctrl+f9";
const ELSEWHERE: &str = "ctrl+f10";

/// What a person clicks in History.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Way {
    /// The item of the wand's menu that names the application's profile.
    WandInAppProfile,
    Wand,
    TranscribeAgain,
}

/// `settings` as the app reads them, everything of an older one brought up to date: a
/// workflow drawn before that would be made anew from the lists.
fn read(settings: &AppSettings) -> AppSettings {
    let dir = tempfile::tempdir().unwrap();
    let (_manager, fakes) = manager(dir.path());
    fakes
        .settings
        .write(serde_json::to_value(settings).unwrap());
    danywhere_core::settings::load(&*fakes.settings)
}

/// [`stored`], where holding `key` in Mail records and letting go of it is an end
/// drawn there by the rules of this system, whose step "Post-process" names [`OWN`]
/// with a model where `own`; and that end's number. Only Mail has [`OWN`]'s key.
fn drawn(key: &str, own: bool) -> (AppSettings, String) {
    let platform = KeyPlatform::current();
    let mut settings = stored_with(|values| {
        values.post_process_api_keys =
            serde_json::from_value(json!({ OWN: "mail-key" })).expect("keys");
    });
    settings.onboarding_completed = true;
    let mut settings = read(&settings);
    let mut asks = Step::of(Action::PostProcess);
    if own {
        let named = [
            ("post_process_provider_id", json!(OWN)),
            ("post_process_models", json!({ OWN: "own-model" })),
        ];
        asks.values = named.map(|(name, value)| (name.to_string(), value)).into();
    }
    let add = |from, on, to, steps| Edit::AddExit {
        from,
        on,
        keys: Some(key.to_string()),
        ms: None,
        to,
        steps,
        like: None,
    };
    let (rest, records) = (Target::Circle(REST), Target::New(0));
    let ends = vec![
        Step::of(Action::StopRecording),
        Step::of(Action::Recognize),
        asks,
        Step::of(Action::History),
        Step::of(Action::Insert),
    ];
    let edits = vec![
        add(
            rest,
            On::Press,
            records,
            vec![Step::of(Action::StartRecording)],
        ),
        add(records, On::Release, rest, ends),
    ];
    edit_layer(&mut settings, MAIL, &Edit::Several { edits }, platform).expect("it is drawn");
    settle(&mut settings, platform, None);
    let workflow = values_of(&settings, MAIL).and_then(|values| values.workflow);
    let workflow = Workflow::from_json(&workflow.expect("Mail's own")).expect("it reads");
    let mut exits = workflow.exits.into_iter();
    let end = exits.find(|exit| exit.on == On::Release && exit.keys.as_deref() == Some(key));
    (settings, end.expect("the end").id)
}

/// What History keeps of a dictation into Outlook that ended through `end`, and
/// the provider it asked.
fn dictated(settings: &AppSettings, end: &str) -> (DictationRecord, String) {
    dictated_by(settings, end, HERE)
}

/// The same, where `keys` went up.
fn dictated_by(settings: &AppSettings, end: &str, keys: &str) -> (DictationRecord, String) {
    let snapshot = build(SnapshotInputs {
        recording_began_ms: 0,
        stored: settings,
        own_profile: Some(DictationProfile {
            id: MAIL.to_string(),
            values: values_of(settings, MAIL).expect("Mail"),
        }),
        end: &EndChoice::OfBox(end.to_string()),
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &NoCollection,
    });
    let snapshot = snapshot.ended_by(keys, Default::default());
    assert!(snapshot.post_process, "the end post-processes");
    let end = snapshot.recorded_end();
    let record = DictationRecord::of_recorded_end(&settings.profiles, MAIL, end, None, None);
    (record, snapshot.settings.post_process_provider_id)
}

/// The provider, its model and its key that `way` asks with `settings` stored, for
/// an entry of Outlook's that keeps `record`.
fn asked_by(way: Way, settings: &AppSettings, record: DictationRecord) -> [String; 3] {
    let dir = tempfile::tempdir().unwrap();
    let model = descriptor(ULTRA);
    let models = dir.path().join("models");
    std::fs::create_dir_all(&models).unwrap();
    let file = model.default_file().expect("a default file");
    std::fs::write(models.join(&file.filename), b"a model file").unwrap();
    let mut settings = settings.clone();
    settings.selected_model = model.id.clone();
    let runs = RecordingRuns::default();
    runs.answer_load(Ok(Loaded {
        provider: "fake".to_string(),
        device: "a test".to_string(),
        ..Default::default()
    }));
    runs.answer_run(Ok(RunText {
        text: "hallo Welt".to_string(),
        language: None,
        last: None,
    }));
    let recognition = SharplightRecognition::new(Arc::new(runs), Arc::new(FakeHost::default()));
    let (transcription, fakes) =
        manager_with_recognition(dir.path(), &settings, Arc::new(recognition));
    let loaded = danywhere_core::settings::load(&*fakes.settings);
    let mail = values_of(&loaded, MAIL).expect("Mail");
    let end = &record.end.as_ref().expect("its end").id;
    let there = danywhere_core::end_keys::find_end(&mail, end);
    assert!(there.is_some(), "{end} is gone once loaded");
    let history = HistoryManager::open(
        &dir.path().join("history"),
        Arc::new(RecordingSink::default()),
        Arc::new(|| RecordingStorageLimit::Unlimited),
    );
    let history = Arc::new(history.expect("open history"));
    let sound: Vec<f32> = (0..16_000).map(|i| 0.4 * (i as f32 * 0.05).sin()).collect();
    let recording = history.recordings_dir().join("a.opus");
    danywhere_storage::recording::save_recording(recording, &sound).unwrap();
    let (file, said) = ("a.opus".to_string(), "hallo Welt".to_string());
    let entry = history
        .save_entry_with_record(
            file,
            said,
            true,
            None,
            Default::default(),
            None,
            Some(record),
        )
        .expect("save");
    let window = CapturedApp {
        app_id: OUTLOOK.to_string(),
        app_name: "Outlook".to_string(),
        title: None,
    };
    history
        .record_entry_context(entry.id, Some(&window), &[], Some(&[]))
        .expect("its window");
    let post = Recorder::answering(Some("Hello world."));
    let jobs = TranscriptionJobManager::new(JobHost {
        history,
        transcription: Arc::new(transcription),
        settings: fakes.settings.clone(),
        events: Arc::new(RecordingSink::default()),
        surface: fakes.surface.clone(),
        notices: fakes.notices.clone(),
        post_processing: post.clone(),
        work: Default::default(),
    });
    match way {
        Way::WandInAppProfile => jobs.post_process_in_app_profile(entry.id, None, MAIL.to_string()),
        Way::Wand => jobs.reprocess(entry.id, ReprocessMode::PostProcess, None),
        Way::TranscribeAgain => jobs.retry(entry.id),
    }
    let until = Instant::now() + Duration::from_secs(30);
    while jobs.at_work() && Instant::now() < until {
        thread::sleep(Duration::from_millis(10));
    }
    let asked = post.asked();
    assert_eq!(asked.len(), 1, "{way:?}");
    assert!(asked[0].post_process, "{way:?}");
    let settings = &asked[0].settings;
    let provider = settings["post_process_provider_id"].as_str().expect("one");
    let of = |field: &str| settings[field][provider].as_str().unwrap_or_default();
    let (model, key) = (of("post_process_models"), of("post_process_api_keys"));
    [provider, model, key].map(str::to_string)
}

/// Whom `way` asks where the end names nobody: Mail's provider with Mail's
/// profile, else that of the profile in use.
fn as_ever(way: Way) -> [String; 3] {
    let whom = match way {
        Way::WandInAppProfile => ["anthropic", "claude-mail", ""],
        Way::Wand | Way::TranscribeAgain => ["openai", "gpt-in-use", ""],
    };
    whom.map(str::to_string)
}

/// `way` asks whom the dictation asked, with the model and the key it had there.
fn asks_as_the_dictation_did(way: Way) {
    let (settings, end) = drawn(HERE, true);
    let (record, asked) = dictated(&settings, &end);
    assert_eq!(asked, OWN, "the dictation");
    let own = [OWN, "own-model", "mail-key"];
    assert_eq!(asked_by(way, &settings, record), own);
}

#[test]
fn the_wand_in_the_application_s_profile_asks_the_provider_the_end_names() {
    asks_as_the_dictation_did(Way::WandInAppProfile);
}

#[test]
fn the_wand_asks_the_provider_the_end_names() {
    asks_as_the_dictation_did(Way::Wand);
}

#[test]
fn transcribing_again_asks_the_provider_the_end_names() {
    asks_as_the_dictation_did(Way::TranscribeAgain);
}

#[test]
fn an_end_that_names_no_provider_leaves_each_way_as_it_is() {
    let (settings, end) = drawn(HERE, false);
    let (record, asked) = dictated(&settings, &end);
    assert_eq!(asked, "anthropic", "the dictation");
    for way in [Way::WandInAppProfile, Way::Wand, Way::TranscribeAgain] {
        let found = asked_by(way, &settings, record.clone());
        assert_eq!(found, as_ever(way), "{way:?}");
    }
}

/// An end on several keys is found again by the one that was pressed, with ⇧ too
/// where the release is drawn without it; the entry names that one.
#[test]
fn an_end_on_several_keys_asks_its_provider_whichever_ended_the_dictation() {
    let (mut settings, end) = drawn(HERE, true);
    let platform = KeyPlatform::current();
    let edit = Edit::SetKeys {
        exit: Some(end.clone()),
        keys: vec![HERE.to_string(), ELSEWHERE.to_string()],
    };
    edit_layer(&mut settings, MAIL, &edit, platform).expect("it takes another key");
    settle(&mut settings, platform, None);
    for keys in [HERE, ELSEWHERE, "ctrl+shift+f10"] {
        let (record, asked) = dictated_by(&settings, &end, keys);
        assert_eq!(asked, OWN, "the dictation");
        assert_eq!(record.end.as_ref().expect("its end").shortcut, keys);
        for way in [Way::WandInAppProfile, Way::Wand, Way::TranscribeAgain] {
            let found = asked_by(way, &settings, record.clone());
            assert_eq!(found, [OWN, "own-model", "mail-key"], "{way:?}, {keys}");
        }
    }
}

/// An end on any other key names none in the entry, and is found again all the
/// same: a text it keeps on this computer goes nowhere else.
#[test]
fn an_end_on_any_other_key_asks_its_provider_too() {
    let (mut settings, end) = drawn(HERE, true);
    let platform = KeyPlatform::current();
    let edit = Edit::SetEvent {
        exit: end.clone(),
        on: On::Press,
        keys: Some(danywhere_core::workflow::OTHER_KEY.to_string()),
    };
    edit_layer(&mut settings, MAIL, &edit, platform).expect("it takes any other key");
    settle(&mut settings, platform, None);
    let (record, asked) = dictated_by(&settings, &end, "g");
    assert_eq!(asked, OWN, "the dictation");
    assert_eq!(record.end.as_ref().expect("its end").shortcut, "");
    for way in [Way::WandInAppProfile, Way::Wand, Way::TranscribeAgain] {
        let found = asked_by(way, &settings, record.clone());
        assert_eq!(found, [OWN, "own-model", "mail-key"], "{way:?}");
    }
}

/// The end the entry was made with is gone, and one on another key has its number:
/// what that one names isn't the entry's.
#[test]
fn an_end_drawn_since_under_the_same_number_names_nobody_for_the_entry() {
    let (before, end) = drawn(HERE, false);
    let (record, _) = dictated(&before, &end);
    let (settings, since) = drawn(ELSEWHERE, true);
    assert_eq!(end, since, "the same number");
    for way in [Way::WandInAppProfile, Way::Wand, Way::TranscribeAgain] {
        let found = asked_by(way, &settings, record.clone());
        assert_eq!(found, as_ever(way), "{way:?}");
    }
}

/// Mail, the profile of the entry's application today, its end drawn on [`HERE`]
/// and naming [`OWN`] where `mail`; and an entry dictated with another profile,
/// whose end is the same one but for that and names [`OWN`] where `then`.
fn dictated_with_another_profile(mail: bool, then: bool) -> (AppSettings, DictationRecord) {
    let ((mut settings, end), (before, same)) = (drawn(HERE, mail), drawn(HERE, then));
    assert_eq!(end, same, "the same number");
    let mut other = before.profiles.iter().find(|one| one.id == MAIL).cloned();
    let other = other.as_mut().expect("Mail");
    (other.id, other.name) = ("another".to_string(), "Another".to_string());
    settings.profiles.push(other.clone());
    let (mut record, _) = dictated(&before, &end);
    record.profile.as_mut().expect("its profile").id = other.id.clone();
    (settings, record)
}

/// The person picks the application's profile of today: whom the end named in the
/// one it was dictated with doesn't count there.
#[test]
fn the_application_s_profile_isn_t_asked_with_the_provider_of_the_one_dictated_with() {
    let (settings, record) = dictated_with_another_profile(false, true);
    let way = Way::WandInAppProfile;
    assert_eq!(asked_by(way, &settings, record.clone()), as_ever(way));
    for way in [Way::Wand, Way::TranscribeAgain] {
        let found = asked_by(way, &settings, record.clone());
        assert_eq!(found, [OWN, "own-model", "mail-key"], "{way:?}");
    }
}

#[test]
fn the_application_s_profile_asks_the_provider_its_own_end_names() {
    let (settings, record) = dictated_with_another_profile(true, false);
    let found = asked_by(Way::WandInAppProfile, &settings, record.clone());
    assert_eq!(found, [OWN, "own-model", "mail-key"]);
    for way in [Way::Wand, Way::TranscribeAgain] {
        let found = asked_by(way, &settings, record.clone());
        assert_eq!(found, as_ever(way), "{way:?}");
    }
}
