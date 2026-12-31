//! DanyWhere: the word lists' names when History's "Transcribe Again"
//! transcribes an entry of a dictation (`word_list_check::Names`): the
//! check where it is wanted, and none for a post-processing, as a
//! dictation treats them; a transcribed file gets no check. The jobs run
//! without the app, over a real History and a transcription manager whose
//! speech helper is a fake. The same jobs beside a clearing of History are
//! at the end.

use super::*;
use crate::transcription::testing::{manager_with_recognition, manager_with_server};
use danywhere_core::catalog::CATALOG;
use danywhere_core::dictation_context::WordReplacement;
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::failed_request::{Reached, RequestKind};
use danywhere_core::history_versions::VersionAuthor;
use danywhere_core::post_process_place::testing::FakeServer;
use danywhere_core::post_process_place::{ServerOffer, ServerPostProcess};
use danywhere_core::recognition::testing::{FakeHost, RecordingRuns};
use danywhere_core::recognition::{Loaded, RunError, RunText, SharplightRecognition};
use danywhere_core::settings::RecordingStorageLimit;
use danywhere_core::speech_server::testing::{offered, FakeLink};
use danywhere_core::speech_server::ServerRecognition;
use danywhere_core::transcript_text::WordListMatch;
use danywhere_core::word_list_check::testing::{
    check_settings, pair, way_cases, FakeProvider, WayCase, FIRST_CONFIRMED, HEARD, SERVICE,
};
use danywhere_core::word_list_check::{Asker, CheckAnswer, CheckNames};
use danywhere_storage::history::HistoryManager;
use std::sync::Weak;
use std::time::Instant;
use tempfile::TempDir;
use TranscriptionJobStatus::{Finished, PostProcessing, Queued, Running};

/// Parakeet Ultra, which takes no vocabulary.
pub(super) const ULTRA: &str = "handy-computer/parakeet-ultra-gguf/";
/// Whisper, which takes the word lists when it decodes.
const TURBO: &str = "handy-computer/whisper-large-v3-turbo-gguf/";

/// The catalog's model whose id begins with `prefix`.
pub(super) fn descriptor(prefix: &str) -> danywhere_core::model_spec::ModelDescriptor {
    CATALOG
        .iter()
        .find(|descriptor| descriptor.id.starts_with(prefix))
        .cloned()
        .unwrap_or_else(|| panic!("the catalog has {prefix}"))
}

/// What a post-processing was given: the text, whether it
/// post-processes and the word replacements.
type Given = (String, bool, Vec<WordReplacement>);

/// A post-processing that answers "POLISHED" where it post-processes, and
/// keeps what it was given; the word list check asks `provider` or
/// `server` through `word_list_check::check_by`, and cancels the job first
/// when told to.
struct Post {
    provider: FakeProvider,
    /// The server in use; as it comes no session is open.
    server: FakeServer,
    /// What each call was given.
    given: Mutex<Vec<Given>>,
    /// Cancels this job of these jobs while the check is asked.
    cancel_at_check: Mutex<Option<(Weak<TranscriptionJobManager>, i64)>>,
}

impl Post {
    fn asking(provider: FakeProvider) -> Arc<Self> {
        Arc::new(Self {
            provider,
            server: FakeServer::default(),
            given: Mutex::default(),
            cancel_at_check: Mutex::default(),
        })
    }

    /// The check asks the provider and the server of `case`.
    fn of_case(case: &WayCase) -> Arc<Self> {
        let checker = case.checker();
        Arc::new(Self {
            provider: checker.provider,
            server: checker.server,
            given: Mutex::default(),
            cancel_at_check: Mutex::default(),
        })
    }

    fn given(&self) -> Vec<Given> {
        self.given.lock().unwrap().clone()
    }
}

impl CheckNames for Post {
    fn check_names<'a>(
        &'a self,
        settings: &'a AppSettings,
        asker: &'a Asker,
        text: &'a str,
        candidates: &'a [WordListMatch],
    ) -> CheckAnswer<'a> {
        if let Some((jobs, entry_id)) = self.cancel_at_check.lock().unwrap().take() {
            // While the provider is asked.
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(300));
                jobs.upgrade().expect("the jobs").cancel(entry_id);
            });
        }
        Box::pin(danywhere_core::word_list_check::check_by(
            &self.provider,
            Some(&self.server),
            settings,
            asker,
            text,
            candidates,
        ))
    }

    fn server_offer(&self) -> Option<ServerOffer> {
        self.server.offer()
    }
}

impl JobPostProcessing for Post {
    fn post_process(
        &self,
        _settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        context: &ContextQuery,
        _prompt_ids: Option<&[String]>,
        _spoken_instruction: Option<&str>,
    ) -> ProcessedTranscription {
        self.given.lock().unwrap().push((
            transcription.to_string(),
            post_process,
            context.word_replacements.clone(),
        ));
        let text = post_process.then(|| "POLISHED".to_string());
        ProcessedTranscription {
            final_text: text.clone().unwrap_or_else(|| transcription.to_string()),
            post_processed_text: text.clone(),
            post_process_prompt: text.as_ref().map(|_| "Fix it.".to_string()),
            post_process_prompt_name: text.as_ref().map(|_| "Fix".to_string()),
            post_process_details: Default::default(),
            post_process_sent: None,
            post_process_failed_step: None,
            post_process_failure: None,
            let_go: false,
            post_process_effort_refused_by: None,
            post_process_server_fallback: false,
            context_entry_ids: Vec::new(),
            context_outcome: None,
            pieces_sent: Vec::new(),
        }
    }
}

/// What the entry was made as.
#[derive(Clone, Copy, PartialEq)]
enum Made {
    /// A dictation, post-processed as it says.
    Dictation { post_processed: bool },
    /// A transcribed file.
    File,
}

/// Jobs without the app over one entry with a second of audio.
struct Built {
    jobs: Arc<TranscriptionJobManager>,
    history: Arc<HistoryManager>,
    entry_id: i64,
    events: Arc<RecordingSink>,
    post: Arc<Post>,
    _data: TempDir,
}

/// Jobs with `settings` stored, over an entry `made` as it says, whose
/// recording the speech model hears as `heard`; the model takes the word
/// lists as vocabulary (Whisper) or not (Parakeet Ultra), and the check's
/// provider is `post`'s.
fn built(
    settings: AppSettings,
    made: Made,
    heard: &str,
    takes_vocabulary: bool,
    post: Arc<Post>,
) -> Built {
    built_on(settings, made, heard, takes_vocabulary, post, None)
}

/// [`built`], with `server` as a DanyWhere server's recognition; then the
/// model has no files on this computer, and only the server runs it.
fn built_on(
    mut settings: AppSettings,
    made: Made,
    heard: &str,
    takes_vocabulary: bool,
    post: Arc<Post>,
    server: Option<Arc<ServerRecognition>>,
) -> Built {
    let data = tempfile::tempdir().unwrap();
    let model = descriptor(if takes_vocabulary { TURBO } else { ULTRA });
    let models = data.path().join("models");
    std::fs::create_dir_all(&models).unwrap();
    if server.is_none() {
        std::fs::write(
            models.join(&model.default_file().expect("a default file").filename),
            b"a model file",
        )
        .unwrap();
    }
    settings.selected_model = model.id.clone();
    settings.selected_language = "de".to_string();

    let runs = RecordingRuns::default();
    runs.answer_load(Ok(Loaded {
        provider: "fake".to_string(),
        device: "a test".to_string(),
        takes_vocabulary,
        ..Default::default()
    }));
    runs.answer_run(Ok(RunText {
        text: heard.to_string(),
        language: None,
        last: None,
    }));
    let recognition = Arc::new(SharplightRecognition::new(
        Arc::new(runs),
        Arc::new(FakeHost::default()),
    ));
    let (transcription, fakes) = match server {
        Some(server) => manager_with_server(data.path(), &settings, recognition, server),
        None => manager_with_recognition(data.path(), &settings, recognition),
    };

    let history = Arc::new(
        HistoryManager::open(
            &data.path().join("history"),
            Arc::new(RecordingSink::default()),
            Arc::new(|| RecordingStorageLimit::Unlimited),
        )
        .expect("open history"),
    );
    let file_name = "handy-1.opus".to_string();
    danywhere_storage::recording::save_recording(
        history.recordings_dir().join(&file_name),
        &(0..16_000)
            .map(|i| 0.4 * (i as f32 * 0.05).sin())
            .collect::<Vec<f32>>(),
    )
    .unwrap();
    let entry = match made {
        Made::Dictation { post_processed } => history.save_entry(
            file_name,
            "old words".to_string(),
            post_processed,
            None,
            Default::default(),
        ),
        Made::File => history.save_file_entry(file_name, "talk.wav".to_string()),
    }
    .expect("save");
    let events = Arc::new(RecordingSink::default());
    let jobs = TranscriptionJobManager::new(JobHost {
        history: history.clone(),
        transcription: Arc::new(transcription),
        settings: fakes.settings.clone(),
        events: events.clone(),
        surface: fakes.surface.clone(),
        notices: fakes.notices.clone(),
        post_processing: post.clone(),
        work: Default::default(),
    });
    Built {
        jobs,
        history,
        entry_id: entry.id,
        events,
        post,
        _data: data,
    }
}

impl Built {
    /// Runs "Transcribe Again" to its end (at most 30 s); the job's
    /// states without its progress in percent.
    fn transcribe_again(&self) -> Vec<TranscriptionJobStatus> {
        self.jobs.retry(self.entry_id);
        self.states_until_done()
    }

    fn states_until_done(&self) -> Vec<TranscriptionJobStatus> {
        let mut states = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            for event in self.events.take() {
                if let CoreEvent::TranscriptionJob { entry_id, status } = event {
                    if entry_id == self.entry_id && !matches!(status, Running { .. }) {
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

    fn entry(&self) -> HistoryEntry {
        danywhere_core::runtime::block_on(self.history.get_entry_by_id(self.entry_id))
            .expect("read")
            .expect("the entry")
    }

    /// The newest transcription of the entry.
    fn transcript(&self) -> String {
        self.entry()
            .versions
            .iter()
            .rev()
            .find(|version| version.made_by(VersionAuthor::Transcription))
            .expect("a transcription")
            .text
            .clone()
    }

    fn replacements(&self) -> Vec<WordReplacement> {
        self.entry().window_context.word_replacements
    }

    /// How often the provider or the server was asked.
    fn asked(&self) -> usize {
        self.post.provider.asked().len() + self.post.server.ran().len()
    }
}

fn replacement(original: &str, replacement: &str) -> WordReplacement {
    WordReplacement {
        original: original.to_string(),
        replacement: replacement.to_string(),
    }
}

const DICTATION: Made = Made::Dictation {
    post_processed: false,
};

fn answering(answer: &str) -> Arc<Post> {
    Post::asking(FakeProvider::answering(vec![Ok(Some(answer.to_string()))]))
}

#[test]
fn transcribing_again_replaces_what_the_check_confirms_and_stores_it() {
    let built = built(
        check_settings("http://localhost", true),
        DICTATION,
        HEARD,
        false,
        answering(FIRST_CONFIRMED),
    );

    // While it checks, the job says what it says while post-processing.
    assert_eq!(
        built.transcribe_again(),
        vec![Queued, PostProcessing, Finished]
    );
    assert_eq!(built.transcript(), "DanyWhere zeigt das Bild.");
    assert_eq!(
        built.replacements(),
        vec![replacement("Deniware", "DanyWhere")]
    );
    let asked = built.post.provider.asked();
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(
        asked[0].user,
        danywhere_core::word_list_check::user_content(
            HEARD,
            &[pair("Deniware", "DanyWhere"), pair("Bild", "Build")]
        )
    );
    // Not post-processed: the checked text went on as it is.
    assert_eq!(
        built.post.given(),
        vec![(
            "DanyWhere zeigt das Bild.".to_string(),
            false,
            vec![replacement("Deniware", "DanyWhere")],
        )]
    );
}

#[test]
fn a_check_that_confirms_none_fails_or_cant_be_read_keeps_the_text_as_heard() {
    let cases = [
        (
            "none confirmed",
            vec![Ok(Some("{\"replace\": []}".to_string()))],
            1,
        ),
        (
            // Asked once more in one message, as post-processing does.
            "the provider fails",
            vec![
                Err("the provider can't be reached".to_string()),
                Err("the provider can't be reached".to_string()),
            ],
            2,
        ),
        (
            "an answer that can't be read",
            vec![Ok(Some("Deniware means DanyWhere".to_string()))],
            1,
        ),
    ];
    for (case, answers, asks) in cases {
        let built = built(
            check_settings("http://localhost", true),
            DICTATION,
            HEARD,
            false,
            Post::asking(FakeProvider::answering(answers)),
        );
        assert_eq!(
            built.transcribe_again(),
            vec![Queued, PostProcessing, Finished],
            "{case}"
        );
        assert_eq!(built.transcript(), HEARD, "{case}");
        assert!(built.replacements().is_empty(), "{case}");
        assert_eq!(built.asked(), asks, "{case}");
    }
}

/// The provider never answers: the check gives up at its limit, the
/// shortest post-processing takes (5 s), and the text stays as heard.
#[test]
fn a_provider_that_never_answers_keeps_the_text_as_heard_after_its_limit() {
    let mut settings = check_settings("http://localhost", true);
    settings.post_process_timeout_secs = danywhere_core::llm_timeouts::MIN_SECS;
    let built = built(
        settings,
        DICTATION,
        HEARD,
        false,
        Post::asking(FakeProvider::silent()),
    );
    let started = Instant::now();
    assert_eq!(
        built.transcribe_again(),
        vec![Queued, PostProcessing, Finished]
    );
    let waited = started.elapsed();

    assert_eq!(built.transcript(), HEARD);
    assert!(built.replacements().is_empty());
    assert_eq!(built.asked(), 1);
    assert!(waited >= Duration::from_secs(5), "the job took {waited:?}");
}

#[test]
fn the_provider_is_not_asked_where_the_check_isnt_wanted_or_has_nothing_to_check() {
    let ready = || check_settings("http://localhost", true);
    let cases: Vec<(&str, AppSettings, &str, bool)> = vec![
        (
            "the switch off",
            AppSettings {
                word_list_llm_check: false,
                ..ready()
            },
            HEARD,
            false,
        ),
        (
            "post-processing never",
            AppSettings {
                post_process_mode: PostProcessMode::Never,
                ..ready()
            },
            HEARD,
            false,
        ),
        (
            "post-processing not set up",
            {
                let mut settings = ready();
                settings.post_process_api_keys.clear();
                settings
            },
            HEARD,
            false,
        ),
        ("a model with vocabulary", ready(), HEARD, true),
        (
            "no word list",
            AppSettings {
                custom_words: Vec::new(),
                ..ready()
            },
            HEARD,
            false,
        ),
        ("no candidate", ready(), "Das zeigt ein Foto.", false),
    ];
    for (case, settings, heard, takes_vocabulary) in cases {
        let built = built(
            settings,
            DICTATION,
            heard,
            takes_vocabulary,
            answering(FIRST_CONFIRMED),
        );
        assert_eq!(built.transcribe_again(), vec![Queued, Finished], "{case}");
        assert_eq!(built.transcript(), heard, "{case}");
        assert!(built.replacements().is_empty(), "{case}");
        assert_eq!(built.asked(), 0, "{case}");
    }
}

/// Post-processed again: no check, and the query carries no candidates
/// (user, 2026-12-16), as a dictation's doesn't.
#[test]
fn post_processing_gets_no_check() {
    let settings = check_settings("http://localhost", true);
    let built = built(
        settings.clone(),
        Made::Dictation {
            post_processed: true,
        },
        HEARD,
        false,
        answering(FIRST_CONFIRMED),
    );
    assert_eq!(
        built.transcribe_again(),
        vec![Queued, PostProcessing, Finished]
    );
    assert_eq!(built.asked(), 0);
    let given = built.post.given();
    assert_eq!(given.len(), 1);
    let (text, post_process, _) = &given[0];
    assert_eq!((text.as_str(), *post_process), (HEARD, true));
    assert_eq!(built.transcript(), HEARD);
}

/// Two entries dictated through two ends of a workflow a person changed:
/// the one whose end checks the names is checked again, the other's text
/// goes nowhere, whatever the switch says.
#[test]
fn an_entry_is_checked_again_only_where_the_end_it_was_dictated_through_checks() {
    use danywhere_core::dictation_record::{DictationRecord, RecordedEnd};
    use danywhere_core::workflow::stored::check_names::testing::checking_at;
    for switch in [false, true] {
        for (end, asked) in [("plain", 1), ("post_process", 0)] {
            let mut settings =
                danywhere_core::end_keys::with_two_ends(check_settings("http://localhost", true));
            settings.word_list_llm_check = switch;
            checking_at(&mut settings, "default", &["plain"]);
            assert_eq!(settings.word_list_llm_check, switch);
            let built = built(
                settings,
                DICTATION,
                HEARD,
                false,
                answering(FIRST_CONFIRMED),
            );
            let record = DictationRecord {
                end: Some(RecordedEnd {
                    id: end.to_string(),
                    name: String::new(),
                    shortcut: String::new(),
                    prompt_id: String::new(),
                    ended_through: None,
                }),
                ..Default::default()
            };
            let recording = built.entry().file_name;
            let entry = built
                .history
                .save_entry_with_record(
                    recording,
                    "old words".to_string(),
                    false,
                    None,
                    Default::default(),
                    None,
                    Some(record),
                )
                .expect("save");
            let built = Built {
                entry_id: entry.id,
                ..built
            };
            built.transcribe_again();
            assert_eq!(built.asked(), asked, "{switch} {end}");
            let expected = if asked == 1 {
                "DanyWhere zeigt das Bild."
            } else {
                HEARD
            };
            assert_eq!(built.transcript(), expected, "{switch} {end}");
        }
    }
}

/// A transcribed file: no provider is asked, also where it is
/// post-processed.
#[test]
fn a_files_entry_gets_no_check() {
    let built = built(
        check_settings("http://localhost", true),
        Made::File,
        HEARD,
        false,
        answering(FIRST_CONFIRMED),
    );
    assert_eq!(built.transcribe_again(), vec![Queued, Finished]);
    assert_eq!(built.transcript(), HEARD);
    assert_eq!(built.asked(), 0);

    let built = built_file_post_processed();
    built.jobs.reprocess(
        built.entry_id,
        ReprocessMode::TranscribeAndPostProcess,
        None,
    );
    assert_eq!(
        built.states_until_done(),
        vec![Queued, PostProcessing, Finished]
    );
    assert_eq!(built.asked(), 0);
    let given = built.post.given();
    assert_eq!(given.len(), 1);
    assert!(given[0].1, "post-processed");
}

fn built_file_post_processed() -> Built {
    built(
        check_settings("http://localhost", true),
        Made::File,
        HEARD,
        false,
        answering(FIRST_CONFIRMED),
    )
}

/// A cancel while the provider is asked ends the job as a cancel during
/// post-processing does: the entry stays as it was, byte for byte.
#[test]
fn a_cancel_during_the_check_leaves_the_entry_as_it_was() {
    let mut settings = check_settings("http://localhost", true);
    // Nobody waits for it but a job that the cancel didn't end.
    settings.post_process_timeout_secs = danywhere_core::llm_timeouts::MAX_SECS;
    let built = built(
        settings,
        DICTATION,
        HEARD,
        false,
        Post::asking(FakeProvider::silent()),
    );
    *built.post.cancel_at_check.lock().unwrap() =
        Some((Arc::downgrade(&built.jobs), built.entry_id));
    let before = built.entry();
    let started = Instant::now();

    assert_eq!(
        built.transcribe_again(),
        vec![Queued, PostProcessing, Finished]
    );

    assert!(
        started.elapsed() < Duration::from_secs(30),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(built.asked(), 1, "the check was under way");
    assert!(built.post.given().is_empty(), "nothing followed the check");
    // The entry is as it was, apart from the check's request, which may
    // have reached the provider by the cancel.
    let mut after = built.entry();
    let kept = after
        .dictation
        .as_mut()
        .map(|record| std::mem::take(&mut record.failed_requests))
        .unwrap_or_default();
    if before.dictation.is_none() {
        // The record was made for the request alone.
        assert_eq!(
            serde_json::to_string(&after.dictation).unwrap(),
            "{}",
            "nothing else in the record"
        );
        after.dictation = None;
    }
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0].kind, RequestKind::WordCheck);
    assert!(kept[0].from_history);
    assert_eq!(
        kept[0].provider.as_ref().map(|provider| provider.reached),
        Some(Reached::Maybe)
    );
    assert_eq!(
        serde_json::to_string(&after).unwrap(),
        serde_json::to_string(&before).unwrap()
    );
}

/// The table every way to a transcript runs through
/// (`word_list_check::testing::way_cases`).
#[test]
fn transcribing_again_gives_the_text_every_way_gives() {
    for case in way_cases() {
        let built = built_for(&case);
        built.transcribe_again();
        assert_eq!(built.transcript(), case.text, "{}", case.name);
        assert_eq!(built.asked() > 0, case.asked, "{}", case.name);
    }
}

/// The jobs of `case`: transcribed again by a DanyWhere server's
/// recognition where the case's server heard the recording, else on this
/// computer; the check asks the case's provider and server.
fn built_for(case: &WayCase) -> Built {
    let server = case.heard_by().map(|_| {
        let remote = RecordingRuns::default();
        remote.answer_run(Ok(RunText {
            text: case.heard.to_string(),
            language: None,
            last: None,
        }));
        let link = FakeLink::default();
        link.connected(vec![offered("parakeet-ultra", false, true)]);
        Arc::new(ServerRecognition::new(Arc::new(remote), Arc::new(link)))
    });
    let heard_there = server.is_some();
    let built = built_on(
        case.settings("http://localhost"),
        Made::Dictation {
            post_processed: case.post_processed(),
        },
        case.heard,
        case.takes_vocabulary,
        Post::of_case(case),
        server,
    );
    if heard_there {
        built
            .jobs
            .host
            .transcription
            .load_model(&descriptor(ULTRA).id)
            .expect("the server holds the model");
    }
    built
}

/// History's line "Sent" names whom the check of "Transcribe Again" asked:
/// the provider, or the server in use (user, 2026-12-15).
#[test]
fn transcribing_again_keeps_whom_its_word_list_check_asked() {
    for case in way_cases() {
        let built = built_for(&case);
        built.transcribe_again();
        let kept: Vec<_> = built
            .entry()
            .dictation
            .map(|record| record.failed_requests)
            .unwrap_or_default()
            .into_iter()
            .filter(|request| request.kind == RequestKind::WordCheck)
            .collect();
        assert_eq!(
            kept.len(),
            usize::from(case.asked),
            "{}: {kept:?}",
            case.name
        );
        for request in kept {
            assert!(request.from_history, "{}", case.name);
            assert_eq!(
                request
                    .server
                    .as_ref()
                    .and_then(|server| server.name.as_deref()),
                case.server.as_ref().map(|_| SERVICE),
                "{}: {request:?}",
                case.name
            );
        }
    }
}

/// "Transcribe Again" whose recording a server got and wrote no text of
/// keeps that the server got it: the entry keeps no new version that could
/// say so, and History's line "Sent" names the server all the same.
#[test]
fn a_transcription_again_without_a_text_keeps_that_the_server_got_the_recording() {
    for (answer, reached) in [
        (
            RunError::Failed("the server ran nothing".to_string()),
            Reached::Yes,
        ),
        (
            RunError::Unreachable {
                reason: "the connection to the server was lost".to_string(),
                sent: true,
            },
            // A session was handed the audio: the server got the recording,
            // as a dictation's step says (`StepServer::here`).
            Reached::Yes,
        ),
        (
            RunError::Unreachable {
                reason: "no session with the server".to_string(),
                sent: false,
            },
            Reached::No,
        ),
    ] {
        let remote = RecordingRuns::default();
        remote.answer_run(Err(answer.clone()));
        let link = FakeLink::default();
        link.connected(vec![offered("parakeet-ultra", false, true)]);
        let server = Arc::new(ServerRecognition::new(
            Arc::new(remote),
            Arc::new(link.clone()),
        ));
        let built = built_on(
            danywhere_core::settings::get_default_settings(),
            DICTATION,
            HEARD,
            false,
            Post::asking(FakeProvider::silent()),
            Some(server),
        );

        built
            .jobs
            .host
            .transcription
            .load_model(&descriptor(ULTRA).id)
            .expect("the server holds the model");
        let states = built.transcribe_again();
        assert!(
            matches!(
                states.as_slice(),
                [Queued, TranscriptionJobStatus::Failed { .. }]
            ),
            "{answer:?}: {states:?}"
        );

        let kept = built
            .entry()
            .dictation
            .map(|record| record.failed_requests)
            .unwrap_or_default();
        if reached == Reached::No {
            assert!(kept.is_empty(), "{answer:?}: {kept:?}");
            continue;
        }
        assert_eq!(kept.len(), 1, "{answer:?}: {kept:?} {states:?}");
        assert_eq!(kept[0].kind, RequestKind::Recording, "{answer:?}");
        assert!(kept[0].from_history, "{answer:?}");
        assert_eq!(
            kept[0].server.as_ref().map(|server| server.reached),
            Some(reached),
            "{answer:?}"
        );
        assert_eq!(kept[0].provider, None, "{answer:?}");
    }
}

/// A dictation transcribed again and a file transcribed while a clearing
/// holds History's database for longer than SQLite waits for it (5 s,
/// `history_clear::write_turn`), also on a machine that sleeps longer than
/// asked: the job waits with what it stores, and its text is there.
#[test]
fn a_job_waits_until_a_clearing_lets_the_database_go() {
    use danywhere_storage::history_clear::held::Held;
    const HELD_FOR: Duration = Duration::from_secs(8);
    thread::scope(|scope| {
        for made in [DICTATION, Made::File] {
            scope.spawn(move || {
                let built = built(
                    danywhere_core::settings::get_default_settings(),
                    made,
                    "new words",
                    false,
                    Post::asking(FakeProvider::silent()),
                );
                let clearing = built.history.hold_as_a_clearing(Held::Writes);
                built.jobs.retry(built.entry_id);
                // One that failed beside the hold needs no more of it.
                let until = Instant::now() + HELD_FOR;
                while built.jobs.at_work() && Instant::now() < until {
                    thread::sleep(Duration::from_millis(20));
                }
                drop(clearing);
                assert_eq!(built.states_until_done(), vec![Queued, Finished]);
                assert_eq!(built.transcript(), "new words");
            });
        }
    });
}
