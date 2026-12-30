//! DanyWhere: the background jobs against a History in memory
//! (`danywhere_core::job_history::testing::FakeJobHistory`), without a
//! database and without a recording's file: what a job reads and stores,
//! in which order, and what becomes of it when History fails.

use super::*;
use crate::transcription::testing::{manager_with_recognition, Fakes};
use danywhere_core::catalog::CATALOG;
use danywhere_core::events::testing::RecordingSink;
use danywhere_core::failed_request::Reached;
use danywhere_core::history_versions::{test_entry, test_version, HistoryVersion, VersionAuthor};
use danywhere_core::job_history::testing::FakeJobHistory;
use danywhere_core::notice_board::testing::NoticeCall;
use danywhere_core::recognition::testing::{FakeHost, RecordingRuns};
use danywhere_core::recognition::{Loaded, RunText, SharplightRecognition};
use danywhere_core::word_list_check::{Asker, CheckAnswer, CheckFailed, CheckNames};
use std::sync::atomic::AtomicUsize;
use std::time::Instant;
use tempfile::TempDir;
use TranscriptionJobStatus::{Failed, Finished, PostProcessing, Queued, Running};

/// A post-processing that answers `answer` where it post-processes
/// (`None`: it fails there).
struct Post {
    answer: Option<&'static str>,
    /// How often it was asked to post-process.
    asked: Arc<AtomicUsize>,
}

impl CheckNames for Post {
    fn check_names<'a>(
        &'a self,
        _settings: &'a AppSettings,
        _asker: &'a Asker,
        _text: &'a str,
        _candidates: &'a [danywhere_core::transcript_text::WordListMatch],
    ) -> CheckAnswer<'a> {
        Box::pin(async { Err(CheckFailed::new("no check here", Reached::No)) })
    }
}

impl JobPostProcessing for Post {
    fn post_process(
        &self,
        _settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        _context: &ContextQuery,
        _prompt_ids: Option<&[String]>,
        _spoken_instruction: Option<&str>,
    ) -> ProcessedTranscription {
        if post_process {
            self.asked.fetch_add(1, Ordering::SeqCst);
        }
        let text = self
            .answer
            .filter(|_| post_process)
            .map(|answer| answer.to_string());
        ProcessedTranscription {
            final_text: text.clone().unwrap_or_else(|| transcription.to_string()),
            post_processed_text: text.clone(),
            post_process_prompt: text.as_ref().map(|_| "Fix it.".to_string()),
            post_process_prompt_name: text.as_ref().map(|_| "Fix".to_string()),
            post_process_details: Default::default(),
            post_process_sent: None,
            post_process_failed_step: None,
            post_process_failure: (post_process && text.is_none())
                .then(PostProcessFailure::unknown),
            let_go: false,
            post_process_effort_refused_by: None,
            post_process_server_fallback: false,
            context_entry_ids: Vec::new(),
            context_outcome: None,
            pieces_sent: Vec::new(),
        }
    }
}

/// The jobs over `history`, with a speech model that hears `heard` in
/// every recording.
struct Built {
    jobs: Arc<TranscriptionJobManager>,
    history: Arc<FakeJobHistory>,
    events: Arc<RecordingSink>,
    fakes: Fakes,
    runs: RecordingRuns,
    asked: Arc<AtomicUsize>,
    data: TempDir,
}

fn built(history: FakeJobHistory, heard: &str, answer: Option<&'static str>) -> Built {
    let data = tempfile::tempdir().expect("temp dir");
    let model = CATALOG
        .iter()
        .find(|model| model.id.starts_with("handy-computer/parakeet-ultra-gguf/"))
        .expect("the catalog has it");
    let models = data.path().join("models");
    std::fs::create_dir_all(&models).expect("the models' folder");
    let file = &model.default_file().expect("a default file").filename;
    std::fs::write(models.join(file), b"a model file").expect("the model's file");
    let mut settings = danywhere_core::settings::get_default_settings();
    settings.selected_model = model.id.clone();
    settings.selected_language = "de".to_string();

    let runs = RecordingRuns::default();
    runs.answer_load(Ok(Loaded {
        provider: "fake".to_string(),
        device: "a test".to_string(),
        ..Default::default()
    }));
    for _ in 0..2 {
        runs.answer_run(Ok(RunText {
            text: heard.to_string(),
            language: None,
            last: None,
        }));
    }
    let recognition = Arc::new(SharplightRecognition::new(
        Arc::new(runs.clone()),
        Arc::new(FakeHost::default()),
    ));
    let (transcription, fakes) = manager_with_recognition(data.path(), &settings, recognition);
    let history = Arc::new(history);
    let events = Arc::new(RecordingSink::default());
    let asked = Arc::new(AtomicUsize::new(0));
    let jobs = TranscriptionJobManager::new(JobHost {
        history: history.clone(),
        transcription: Arc::new(transcription),
        settings: fakes.settings.clone(),
        events: events.clone(),
        surface: fakes.surface.clone(),
        notices: fakes.notices.clone(),
        post_processing: Arc::new(Post {
            answer,
            asked: asked.clone(),
        }),
        work: Default::default(),
    });
    Built {
        jobs,
        history,
        events,
        fakes,
        runs,
        asked,
        data,
    }
}

impl Built {
    /// The states of `entry_id`'s job until it ended (at most 30 s),
    /// without its progress in percent.
    fn states_until_done(&self, entry_id: i64) -> Vec<TranscriptionJobStatus> {
        let mut states = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            for event in self.events.take() {
                match event {
                    CoreEvent::TranscriptionJob {
                        entry_id: id,
                        status,
                    } if id == entry_id && !matches!(status, Running { .. }) => states.push(status),
                    _ => {}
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

    /// What History was asked to write, in order.
    fn writes(&self) -> Vec<(&'static str, i64)> {
        self.history.held().writes.clone()
    }

    fn texts(&self, id: i64) -> Vec<String> {
        let entry = self.history.now(id);
        entry.versions.into_iter().map(|v| v.text).collect()
    }

    /// The notices raised so far.
    fn raised(&self) -> Vec<Notice> {
        let calls = self.fakes.notices.take();
        calls
            .into_iter()
            .filter_map(|call| match call {
                NoticeCall::Raise(notice) => Some(notice),
                _ => None,
            })
            .collect()
    }
}

fn tone(samples: usize) -> Vec<f32> {
    (0..samples)
        .map(|i| 0.4 * (i as f32 * 0.05).sin())
        .collect()
}

/// An entry of a dictation, "old words", with a second of audio.
fn dictation() -> FakeJobHistory {
    let entry = test_entry(vec![HistoryVersion::transcription("old words")]);
    FakeJobHistory::holding(entry, tone(16_000))
}

/// `samples` of a tone as a WAV file (16 kHz, mono, 16 bit).
fn wav(samples: usize) -> Vec<u8> {
    let bytes = u32::try_from(samples * 2).expect("a short file");
    let mut wav = Vec::new();
    wav.extend(b"RIFF");
    wav.extend((36 + bytes).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(16_000u32.to_le_bytes());
    wav.extend(32_000u32.to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend(bytes.to_le_bytes());
    for sample in tone(samples) {
        wav.extend(((sample * 32_767.0) as i16).to_le_bytes());
    }
    wav
}

#[test]
fn a_file_goes_into_history_whole_and_gets_its_transcription() {
    let built = built(FakeJobHistory::default(), "Guten Tag.", None);
    let file = built.data.path().join("talk.wav");
    std::fs::write(&file, wav(8_000)).expect("the file");

    let entry = built.jobs.transcribe_file(file).expect("queued");

    assert_eq!(entry.source_name.as_deref(), Some("talk.wav"));
    assert_eq!(built.states_until_done(entry.id), [Queued, Finished]);
    assert_eq!(built.history.held().audio[&entry.file_name].len(), 8_000);
    assert_eq!(built.texts(entry.id), ["Guten Tag."]);
    assert_eq!(
        built.writes(),
        [
            ("add_file", entry.id),
            ("add_transcription", entry.id),
            ("record_context", entry.id),
            ("record_context_outcome", entry.id),
        ]
    );
}

#[test]
fn a_file_history_cannot_take_gets_no_job() {
    let history = FakeJobHistory::default();
    history.refuse("add_file");
    let built = built(history, "Guten Tag.", None);
    let file = built.data.path().join("talk.wav");
    std::fs::write(&file, wav(8_000)).expect("the file");

    let error = built.jobs.transcribe_file(file).expect_err("not taken");

    assert!(error.to_string().contains("add_file"), "{error}");
    assert!(!built.jobs.at_work());
    assert!(built.history.held().entries.is_empty());
    assert!(built.events.take().is_empty(), "no job was told");
}

#[test]
fn transcribing_again_puts_the_transcription_on_top_and_keeps_the_versions() {
    let built = built(dictation(), "Neue Wörter.", None);

    built.jobs.retry(1);

    assert_eq!(built.states_until_done(1), [Queued, Finished]);
    assert_eq!(built.texts(1), ["old words", "Neue Wörter."]);
    assert_eq!(
        built.writes(),
        [
            ("add_transcription", 1),
            ("record_context", 1),
            ("record_context_outcome", 1),
        ]
    );
    assert_eq!(built.raised(), []);
}

#[test]
fn transcribing_again_hears_the_spoken_instruction_from_historys_audio() {
    let history = dictation();
    {
        let mut held = history.held();
        held.audio
            .insert("handy-1-instruction.opus".to_string(), tone(20_000));
        let entry = held.entries.get_mut(&1).expect("the entry");
        entry.spoken_instruction = Some("old instruction".to_string());
        entry.spoken_instruction_file = Some("handy-1-instruction.opus".to_string());
    }
    let built = built(history, "Kürzer.", Some("POLISHED"));

    built.jobs.retry(1);

    assert_eq!(
        built.states_until_done(1),
        [Queued, PostProcessing, Finished]
    );
    assert_eq!(built.runs.runs().len(), 2, "the text and the instruction");
    assert_eq!(
        built.history.now(1).spoken_instruction.as_deref(),
        Some("Kürzer.")
    );
    assert_eq!(built.texts(1), ["old words", "Kürzer.", "POLISHED"]);
}

#[test]
fn an_entry_whose_recording_history_cannot_read_stays_as_it_was_and_says_so() {
    let history = dictation();
    history.held().audio.clear();
    let built = built(history, "Neue Wörter.", None);

    built.jobs.retry(1);

    let states = built.states_until_done(1);
    let [Queued, Failed { error }] = states.as_slice() else {
        panic!("{states:?}");
    };
    assert!(error.starts_with("Failed to load audio: "), "{error}");
    assert_eq!(built.texts(1), ["old words"]);
    assert_eq!(built.writes(), []);
    let raised = built.raised();
    assert_eq!(raised.len(), 1, "{raised:?}");
    assert_eq!(raised[0].code, NoticeCode::FileTranscriptionFailed);
}

/// An entry whose recording was never transcribed, without a text.
fn never_transcribed() -> FakeJobHistory {
    let mut entry = test_entry(vec![HistoryVersion::transcription("")]);
    entry.dictation = Some(danywhere_core::dictation_record::DictationRecord {
        not_transcribed: true,
        ..Default::default()
    });
    FakeJobHistory::holding(entry, tone(16_000))
}

/// Heard as nothing, it was tried: from then on it no longer says that it
/// was never transcribed, and a second try has nothing to change.
#[test]
fn a_try_that_hears_nothing_ends_that_the_entry_was_never_transcribed() {
    let built = built(never_transcribed(), "", None);
    for _ in 0..2 {
        built.jobs.retry(1);
        let states = built.states_until_done(1);
        assert!(matches!(states.last(), Some(Failed { .. })), "{states:?}");
        assert_eq!(built.writes(), [("transcription_tried", 1)]);
        let record = built.history.now(1).dictation.expect("its record");
        assert!(!record.not_transcribed);
    }
}

/// A try the person cancelled neither failed nor gave a text: the entry
/// says what it said.
#[test]
fn a_cancelled_try_leaves_an_entry_never_transcribed() {
    let built = built(never_transcribed(), "Neue Wörter.", None);
    built
        .runs
        .answer_after(Duration::from_millis(500), Duration::ZERO);
    built.jobs.retry(1);
    let deadline = Instant::now() + Duration::from_secs(30);
    while built.runs.runs().is_empty() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(2));
    }
    built.jobs.cancel(1);
    assert_eq!(built.states_until_done(1).last(), Some(&Finished));
    assert_eq!(built.writes(), []);
    let record = built.history.now(1).dictation.expect("its record");
    assert!(record.not_transcribed);
}

#[test]
fn an_entry_that_is_gone_fails_its_job() {
    let built = built(dictation(), "Neue Wörter.", None);

    built.jobs.retry(7);

    assert_eq!(
        built.states_until_done(7),
        [
            Queued,
            Failed {
                error: "History entry 7 not found".to_string()
            }
        ]
    );
    assert_eq!(built.writes(), []);
}

#[test]
fn post_processing_again_puts_the_result_on_top_and_hears_nothing() {
    let history = dictation();
    history
        .held()
        .entries
        .get_mut(&1)
        .expect("the entry")
        .versions
        .push(test_version("Polished once.", VersionAuthor::Ai));
    let built = built(history, "Neue Wörter.", Some("Polished words."));

    built.jobs.reprocess(1, ReprocessMode::PostProcess, None);

    assert_eq!(
        built.states_until_done(1),
        [Queued, PostProcessing, Finished]
    );
    assert_eq!(
        built.texts(1),
        ["old words", "Polished once.", "Polished words."]
    );
    let entry = built.history.now(1);
    assert!(entry.versions[2].made_by(VersionAuthor::Ai));
    assert_eq!(
        built.writes(),
        [("record_context_outcome", 1), ("store_post_processing", 1)]
    );
    assert!(built.runs.runs().is_empty(), "no recording was heard");
}

#[test]
fn a_transcription_history_cannot_store_fails_the_job() {
    let history = dictation();
    history.refuse("add_transcription");
    let built = built(history, "Neue Wörter.", None);

    built.jobs.retry(1);

    let states = built.states_until_done(1);
    assert!(
        matches!(states.as_slice(), [Queued, Failed { error }] if error.contains("add_transcription")),
        "{states:?}"
    );
    assert_eq!(built.texts(1), ["old words"]);
    // Nothing beside a transcription that isn't there.
    assert_eq!(built.writes(), [("add_transcription", 1)]);
}

#[test]
fn a_transcription_stays_where_history_cannot_store_what_goes_beside_it() {
    let history = dictation();
    history.refuse("record_context");
    history.refuse("record_context_outcome");
    let built = built(history, "Neue Wörter.", None);

    built.jobs.retry(1);

    assert_eq!(built.states_until_done(1), [Queued, Finished]);
    assert_eq!(built.texts(1), ["old words", "Neue Wörter."]);
    assert_eq!(built.raised(), []);
}

/// Its entry goes into the bin, or the job is cancelled, as it begins: the
/// text goes to no language model any more, and nothing of the job is left.
#[test]
fn a_post_processing_cancelled_before_its_request_sends_nothing() {
    let built = built(dictation(), "", Some("POLISHED"));
    {
        // The job stands still where it reads its entry.
        let held = built.history.held();
        built.jobs.reprocess(1, ReprocessMode::PostProcess, None);
        let deadline = Instant::now() + Duration::from_secs(30);
        while !matches!(built.jobs.under_way().as_slice(), [(1, PostProcessing)]) {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        built.jobs.cancel(1);
        drop(held);
    }
    assert_eq!(
        built.states_until_done(1),
        [Queued, PostProcessing, Finished]
    );
    assert_eq!(built.asked.load(Ordering::SeqCst), 0);
    assert_eq!(built.texts(1), ["old words"]);
    assert_eq!(built.writes(), []);
    assert_eq!(built.raised(), []);

    // Back from the bin it can be post-processed as before.
    built.jobs.reprocess(1, ReprocessMode::PostProcess, None);
    assert_eq!(
        built.states_until_done(1),
        [Queued, PostProcessing, Finished]
    );
    assert_eq!(built.texts(1), ["old words", "POLISHED"]);
}
