//! DanyWhere: History's wand with the profile the entry's application has
//! today (`danywhere_core::entry_app_profile`), from the job's side: what
//! goes to the post-processing, what History keeps, what the person is
//! told.

use super::*;
use crate::transcription::testing::{manager, Fakes};
use danywhere_core::app_profiles::{dictation_profile, DictationProfile};
use danywhere_core::collected_context::ContextPiece;
use danywhere_core::context_collection::NoCollection;
use danywhere_core::dictation_context::CapturedApp;
use danywhere_core::dictation_record::{DictationRecord, RecordedEnd};
use danywhere_core::dictation_snapshot::{build, SnapshotInputs};
use danywhere_core::end_keys::{EndChoice, EndKey};
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::notice_board::testing::NoticeCall;
use danywhere_core::profiles::{ensure_profiles, profile_for_test, DEFAULT_PROFILE_ID};
use danywhere_core::prompt_library::PromptOrderEntry;
use danywhere_core::settings::{RecordingStorageLimit, SettingsFile};
use danywhere_storage::history::HistoryManager;
use std::path::Path;
use std::time::Instant;
use TranscriptionJobStatus::{Finished, PostProcessing, Queued};

mod own_provider;

const OUTLOOK: &str = "com.microsoft.Outlook";
const MAIL: &str = "profile_1795300000001";
const FORMAL: &str = "prompt_1797000000001";
const ENGLISH: &str = "prompt_1797000000002";
const MADE_END: &str = "end_1797000000003";

/// One call of the post-processing, as it was given.
#[derive(Clone, Debug)]
struct Asked {
    settings: serde_json::Value,
    transcription: String,
    post_process: bool,
    with_window: bool,
    pieces: Vec<ContextPiece>,
    prompt_ids: Option<Vec<String>>,
    instruction: Option<String>,
}

/// A post-processing that keeps what it was asked and answers `answer`
/// (`None`: it fails).
struct Recorder {
    answer: Option<String>,
    asked: Mutex<Vec<Asked>>,
}

impl Recorder {
    fn answering(answer: Option<&str>) -> Arc<Self> {
        Arc::new(Self {
            answer: answer.map(str::to_string),
            asked: Mutex::default(),
        })
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
}

impl danywhere_core::word_list_check::CheckNames for Recorder {
    fn check_names<'a>(
        &'a self,
        _settings: &'a AppSettings,
        _asker: &'a danywhere_core::word_list_check::Asker,
        _text: &'a str,
        _candidates: &'a [danywhere_core::transcript_text::WordListMatch],
    ) -> danywhere_core::word_list_check::CheckAnswer<'a> {
        Box::pin(async {
            Err(danywhere_core::word_list_check::CheckFailed::new(
                "no word list check in these tests",
                danywhere_core::failed_request::Reached::No,
            ))
        })
    }
}

impl JobPostProcessing for Recorder {
    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        context: &ContextQuery,
        prompt_ids: Option<&[String]>,
        spoken_instruction: Option<&str>,
    ) -> ProcessedTranscription {
        self.asked.lock().unwrap().push(Asked {
            settings: serde_json::to_value(settings).unwrap(),
            transcription: transcription.to_string(),
            post_process,
            with_window: context.window.is_some(),
            pieces: context.pieces.clone(),
            prompt_ids: prompt_ids.map(<[String]>::to_vec),
            instruction: spoken_instruction.map(str::to_string),
        });
        let failure = self
            .answer
            .is_none()
            .then(|| PostProcessFailure::new(settings, FailureReason::Unreachable));
        ProcessedTranscription {
            final_text: self
                .answer
                .clone()
                .unwrap_or_else(|| transcription.to_string()),
            post_processed_text: self.answer.clone(),
            post_process_prompt: self.answer.as_ref().map(|_| "Fix it.".to_string()),
            post_process_prompt_name: self.answer.as_ref().map(|_| "Fix".to_string()),
            post_process_details: Default::default(),
            post_process_sent: None,
            post_process_failed_step: failure.as_ref().map(|failure| {
                danywhere_core::failed_step::FailedStep::new(
                    1_795_300_000_000,
                    &danywhere_core::history_versions::AiStepDetails {
                        provider: Some("anthropic".to_string()),
                        took_ms: Some(31),
                        ..Default::default()
                    },
                    failure,
                    None,
                    danywhere_core::failed_request::Reached::No,
                )
            }),
            post_process_failure: failure,
            let_go: false,
            post_process_effort_refused_by: None,
            post_process_server_fallback: false,
            context_entry_ids: Vec::new(),
            context_outcome: None,
            pieces_sent: Vec::new(),
        }
    }
}

use danywhere_core::post_process_failure::FailureReason;

/// The end `id` of `values`, changed by `change`.
fn change_end(
    values: &mut danywhere_core::profiles::ProfileValues,
    id: &str,
    change: impl FnOnce(&mut EndKey),
) {
    let end = values
        .end_keys
        .iter_mut()
        .find(|end| end.id == id)
        .expect("the end");
    change(end);
}

/// The defaults in use, post-processing "Formal" with OpenAI; "Mail" for
/// Outlook with Anthropic, prompt "Auf Englisch" on its end `MADE_END`,
/// which sends context and no collected pieces, and context limits of its
/// own.
fn stored() -> AppSettings {
    stored_with(|_| {})
}

/// [`stored`] with Mail's values changed by `change` as well.
fn stored_with(change: impl FnOnce(&mut danywhere_core::profiles::ProfileValues)) -> AppSettings {
    let mut settings = danywhere_core::end_keys::with_builtin_ends(
        danywhere_core::settings::get_default_settings(),
    );
    settings.post_process_prompts.extend([
        LLMPrompt {
            id: FORMAL.to_string(),
            name: "Formal".to_string(),
            prompt: "Write it formally.".to_string(),
        },
        LLMPrompt {
            id: ENGLISH.to_string(),
            name: "Auf Englisch".to_string(),
            prompt: "Translate into English.".to_string(),
        },
    ]);
    settings.end_keys.push(EndKey {
        id: MADE_END.to_string(),
        shortcut: "ctrl+e".to_string(),
        ..EndKey::default()
    });
    settings.post_process_mode = PostProcessMode::Always;
    settings.post_process_provider_id = "openai".to_string();
    settings
        .post_process_models
        .insert("openai".to_string(), "gpt-in-use".to_string());
    ensure_profiles(&mut settings);
    settings.profile_auto_by_app = true;
    let mut mail = profile_for_test(&settings, MAIL, "Mail", |values| {
        values.post_process_mode = PostProcessMode::Always;
        values.post_process_provider_id = "anthropic".to_string();
        values
            .post_process_models
            .insert("anthropic".to_string(), "claude-mail".to_string());
        values.post_process_prompt_order = vec![PromptOrderEntry {
            id: FORMAL.to_string(),
            active: true,
        }];
        values.context_max_entries = 7;
        change_end(values, MADE_END, |end| {
            end.post_processes = true;
            end.prompt_id = ENGLISH.to_string();
            end.send_context = true;
            end.send_collected_context = false;
        });
        change(values);
    });
    mail.apps = vec![OUTLOOK.to_string()];
    settings.profiles.push(mail);
    settings
}

struct Built {
    jobs: Arc<TranscriptionJobManager>,
    history: Arc<HistoryManager>,
    entry_id: i64,
    events: Arc<RecordingSink>,
    fakes: Fakes,
}

/// A job manager over `settings` and a History whose one entry, "hallo
/// Welt", was dictated into Outlook's window "Inbox", ended with
/// `MADE_END`, asked for context and kept a collected piece.
fn built(dir: &Path, settings: &AppSettings, post: Arc<Recorder>) -> Built {
    built_ending(dir, settings, post, MADE_END)
}

/// [`built`] whose entry ended with the end `end_id`.
fn built_ending(dir: &Path, settings: &AppSettings, post: Arc<Recorder>, end_id: &str) -> Built {
    let events = Arc::new(RecordingSink::default());
    let history = Arc::new(
        HistoryManager::open(
            &dir.join("history"),
            Arc::new(RecordingSink::default()),
            Arc::new(|| RecordingStorageLimit::Unlimited),
        )
        .expect("open history"),
    );
    let entry = history
        .save_entry_with_record(
            "a.opus".to_string(),
            "hallo Welt".to_string(),
            true,
            None,
            Default::default(),
            None,
            Some(DictationRecord {
                end: Some(RecordedEnd {
                    id: end_id.to_string(),
                    name: String::new(),
                    shortcut: "ctrl+e".to_string(),
                    prompt_id: String::new(),
                    ended_through: None,
                }),
                ..Default::default()
            }),
        )
        .expect("save");
    history
        .record_entry_context(
            entry.id,
            Some(&CapturedApp {
                app_id: OUTLOOK.to_string(),
                app_name: "Outlook".to_string(),
                title: Some("Inbox".to_string()),
            }),
            &[],
            Some(&[]),
        )
        .expect("its window");
    history
        .record_entry_pieces(
            entry.id,
            &[ContextPiece {
                text: "Abholung Paket 4711".to_string(),
                app: Some("Paketdienst".to_string()),
            }],
        )
        .expect("its piece");
    let (transcription, fakes) = manager(&dir.join("app"));
    fakes
        .settings
        .write(serde_json::to_value(settings).unwrap());
    let jobs = TranscriptionJobManager::new(JobHost {
        history: history.clone(),
        transcription: Arc::new(transcription),
        settings: fakes.settings.clone(),
        events: events.clone(),
        surface: fakes.surface.clone(),
        notices: fakes.notices.clone(),
        post_processing: post,
        work: Default::default(),
    });
    Built {
        jobs,
        history,
        entry_id: entry.id,
        events,
        fakes,
    }
}

fn states_until_done(events: &RecordingSink, entry_id: i64) -> Vec<TranscriptionJobStatus> {
    let mut states = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(10);
    while Instant::now() < deadline {
        for event in events.take() {
            if let CoreEvent::TranscriptionJob {
                entry_id: id,
                status,
            } = event
            {
                if id == entry_id {
                    states.push(status);
                }
            }
        }
        if states
            .last()
            .is_some_and(|state| !matches!(state, Queued | PostProcessing))
        {
            return states;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("the job didn't end: {states:?}");
}

fn entry(history: &HistoryManager, id: i64) -> HistoryEntry {
    danywhere_core::runtime::block_on(history.get_entry_by_id(id))
        .expect("read")
        .expect("the entry")
}

/// The profile the top version's post-processing step names.
fn top_profile(history: &HistoryManager, id: i64) -> Option<(String, String)> {
    let entry = entry(history, id);
    let step = entry.versions.last()?.steps.last()?.clone();
    step.profile.map(|profile| (profile.id, profile.name))
}

/// The notices' details raised, as JSON.
fn raised_details(fakes: &Fakes) -> Vec<(NoticeCode, serde_json::Value)> {
    fakes
        .notices
        .take()
        .into_iter()
        .filter_map(|call| match call {
            NoticeCall::Raise(notice) => Some((
                notice.code,
                notice
                    .detail
                    .as_deref()
                    .map(|detail| serde_json::from_str(detail).expect("a JSON detail"))
                    .unwrap_or(serde_json::Value::Null),
            )),
            _ => None,
        })
        .collect()
}

#[test]
fn the_job_asks_as_a_dictation_into_the_application_asks_today() {
    let dir = tempfile::tempdir().unwrap();
    let settings = stored();
    let post = Recorder::answering(Some("Hello world."));
    let built = built(dir.path(), &settings, post.clone());
    // The settings as a dictation reads them.
    let settings = danywhere_core::settings::load(&*built.fakes.settings);
    let writes = built.fakes.settings.writes();

    built
        .jobs
        .post_process_in_app_profile(built.entry_id, None, MAIL.to_string());
    assert_eq!(
        states_until_done(&built.events, built.entry_id),
        vec![Queued, PostProcessing, Finished]
    );

    // What a dictation into Outlook gets today, ended with the same end.
    let own = dictation_profile(&settings, Some(OUTLOOK)).map(|profile| DictationProfile {
        id: profile.id.clone(),
        values: profile.values.clone(),
    });
    let dictation = build(SnapshotInputs {
        recording_began_ms: 0,
        stored: &settings,
        own_profile: own,
        end: &EndChoice::Key(MADE_END.to_string()),
        binding_id: "start_key:start",
        transcribed_with_end_values: false,
        streaming: false,
        session: 1,
        cancel_generation: 0,
        collected: &NoCollection,
    });
    let asked = post.asked();
    assert_eq!(asked.len(), 1);
    let asked = &asked[0];
    assert_eq!(
        asked.settings,
        serde_json::to_value(&dictation.settings).unwrap()
    );
    assert_eq!(asked.transcription, "hallo Welt");
    assert!(asked.post_process);
    assert_eq!(asked.prompt_ids, None);
    assert_eq!(
        asked.instruction,
        danywhere_core::end_steps::request_instruction(
            &dictation.end,
            &settings.post_process_prompts,
            "hallo Welt",
            None,
        )
    );
    assert_eq!(
        asked.instruction.as_deref(),
        Some("Translate into English.")
    );
    // Mail's end sends earlier dictations and the window, and no pieces.
    assert_eq!(asked.with_window, dictation.with_context);
    assert!(asked.with_window);
    assert!(asked.pieces.is_empty());
    assert_eq!(asked.settings["post_process_provider_id"], "anthropic");
    assert_eq!(asked.settings["dictation_context"]["max_entries"], 7);

    // The new version names Mail; the settings stay as they were.
    assert_eq!(
        top_profile(&built.history, built.entry_id),
        Some((MAIL.to_string(), "Mail".to_string()))
    );
    assert_eq!(
        entry(&built.history, built.entry_id)
            .versions
            .last()
            .unwrap()
            .text,
        "Hello world."
    );
    assert_eq!(built.fakes.settings.writes(), writes, "nothing is stored");
    assert_eq!(
        danywhere_core::settings::load(&*built.fakes.settings).active_profile_id,
        DEFAULT_PROFILE_ID
    );
}

#[test]
fn the_plain_wand_still_asks_with_the_profile_in_use() {
    let dir = tempfile::tempdir().unwrap();
    let settings = stored();
    let post = Recorder::answering(Some("Hello world."));
    let built = built(dir.path(), &settings, post.clone());

    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
    assert_eq!(
        states_until_done(&built.events, built.entry_id),
        vec![Queued, PostProcessing, Finished]
    );

    let asked = post.asked();
    assert_eq!(asked.len(), 1);
    // As the job reads them back.
    let loaded = danywhere_core::settings::load(&*built.fakes.settings);
    assert_eq!(asked[0].settings, serde_json::to_value(&loaded).unwrap());
    assert_eq!(asked[0].settings["post_process_provider_id"], "openai");
    // The entry kept no prompt of its end; its piece goes along, and its
    // window, since it asked for context.
    assert_eq!(asked[0].instruction, None);
    assert_eq!(asked[0].pieces.len(), 1);
    assert!(asked[0].with_window);
    assert_eq!(
        top_profile(&built.history, built.entry_id),
        Some((DEFAULT_PROFILE_ID.to_string(), String::new()))
    );
}

#[test]
fn without_the_end_in_that_profile_the_entry_keeps_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let settings = stored();
    let post = Recorder::answering(Some("Hello world."));
    // An end deleted since: no profile has it.
    let built = built_ending(dir.path(), &settings, post.clone(), "end_1797000000099");

    built
        .jobs
        .post_process_in_app_profile(built.entry_id, None, MAIL.to_string());
    states_until_done(&built.events, built.entry_id);

    let asked = post.asked();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].settings["post_process_provider_id"], "anthropic");
    assert_eq!(asked[0].instruction, None);
    assert_eq!(asked[0].pieces.len(), 1);
    assert!(asked[0].with_window);
}

#[test]
fn a_profile_deleted_before_the_job_sends_nothing_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let settings = stored();
    let post = Recorder::answering(Some("Hello world."));
    let built = built(dir.path(), &settings, post.clone());
    let mut gone = settings.clone();
    gone.profiles.retain(|profile| profile.id != MAIL);
    built
        .fakes
        .settings
        .write(serde_json::to_value(&gone).unwrap());

    built
        .jobs
        .post_process_in_app_profile(built.entry_id, None, MAIL.to_string());
    states_until_done(&built.events, built.entry_id);

    assert!(post.asked().is_empty());
    assert_eq!(
        entry(&built.history, built.entry_id).versions.len(),
        1,
        "the entry is unchanged"
    );
    let raised = raised_details(&built.fakes);
    assert_eq!(raised.len(), 1);
    assert_eq!(raised[0].0, NoticeCode::HistoryPostProcessFailed);
    assert_eq!(raised[0].1["reason"], "profile-gone");
}

#[test]
fn a_profile_that_never_post_processes_sends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let settings = stored_with(|values| values.post_process_mode = PostProcessMode::Never);
    let post = Recorder::answering(Some("Hello world."));
    let built = built(dir.path(), &settings, post.clone());

    built
        .jobs
        .post_process_in_app_profile(built.entry_id, None, MAIL.to_string());
    states_until_done(&built.events, built.entry_id);

    assert!(post.asked().is_empty());
    assert_eq!(entry(&built.history, built.entry_id).versions.len(), 1);
}

#[test]
fn a_failure_with_that_profile_names_it_in_the_notice() {
    let dir = tempfile::tempdir().unwrap();
    let settings = stored();
    let post = Recorder::answering(None);
    let built = built(dir.path(), &settings, post.clone());

    built
        .jobs
        .post_process_in_app_profile(built.entry_id, None, MAIL.to_string());
    states_until_done(&built.events, built.entry_id);

    let raised = raised_details(&built.fakes);
    assert_eq!(raised.len(), 1);
    assert_eq!(raised[0].0, NoticeCode::HistoryPostProcessFailed);
    assert_eq!(raised[0].1["reason"], "unreachable");
    assert_eq!(raised[0].1["provider"], "Anthropic");
    assert_eq!(raised[0].1["profile"], "Mail");
}

#[test]
fn a_failure_of_the_plain_wand_names_no_profile() {
    let dir = tempfile::tempdir().unwrap();
    let settings = stored();
    let post = Recorder::answering(None);
    let built = built(dir.path(), &settings, post.clone());

    built
        .jobs
        .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
    states_until_done(&built.events, built.entry_id);

    let raised = raised_details(&built.fakes);
    assert_eq!(raised.len(), 1);
    assert_eq!(raised[0].1.get("profile"), None);
}

/// DanyWhere: post-processing an entry again that gave no text keeps its
/// step as the entry's last failed one, in the profile it ran in and as
/// History's, with the wand of the application's profile and the plain one.
#[test]
fn a_failure_keeps_its_step_in_the_profile_it_ran_in() {
    for in_app_profile in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let settings = stored();
        let post = Recorder::answering(None);
        let built = built(dir.path(), &settings, post.clone());
        assert_eq!(
            entry(&built.history, built.entry_id)
                .dictation
                .and_then(|record| record.failed_step),
            None
        );

        if in_app_profile {
            built
                .jobs
                .post_process_in_app_profile(built.entry_id, None, MAIL.to_string());
        } else {
            built
                .jobs
                .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
        }
        states_until_done(&built.events, built.entry_id);

        let step = entry(&built.history, built.entry_id)
            .dictation
            .and_then(|record| record.failed_step)
            .expect("the failed step");
        assert_eq!(step.step.provider.as_deref(), Some("anthropic"));
        assert_eq!(step.step.took_ms, Some(31));
        assert!(step.step.added_later);
        let profile = step.step.profile.expect("its profile");
        let expected = if in_app_profile {
            MAIL.to_string()
        } else {
            settings.active_profile_id.clone()
        };
        assert_eq!(
            profile.id, expected,
            "in the app's profile: {in_app_profile}"
        );
    }
}
