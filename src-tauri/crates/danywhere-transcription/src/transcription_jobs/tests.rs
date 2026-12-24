use super::*;
use danywhere_core::history_versions::{test_entry, test_version, HistoryVersion, VersionAuthor};
use danywhere_storage::history::HistoryManager;
use std::path::Path;
use ReprocessMode::{PostProcess, Transcribe, TranscribeAndPostProcess};

fn work(mode: ReprocessMode, version: Option<u32>) -> Option<Work> {
    Some(Work {
        mode,
        version,
        prompt_ids: None,
        use_instruction: true,
        instruction: None,
        app_profile: None,
    })
}

// DanyWhere: History's wand menu asks for exactly some prompts
// (`prompt_library`).
#[test]
fn a_job_keeps_the_prompts_it_was_asked_for() {
    let mut jobs = Jobs::default();
    let chosen = Work {
        mode: PostProcess,
        version: Some(1),
        prompt_ids: Some(vec!["b".to_string(), "a".to_string()]),
        use_instruction: true,
        instruction: None,
        app_profile: None,
    };
    assert!(jobs.push(1, Some(chosen.clone())));
    assert!(jobs.push(2, work(PostProcess, None)));
    assert_eq!(jobs.next(), Some((1, chosen)));
    assert_eq!(jobs.next(), Some((2, work(PostProcess, None).unwrap())));
}

#[test]
fn a_post_process_job_keeps_its_mode_and_version() {
    let mut jobs = Jobs::default();
    assert!(jobs.push(1, work(PostProcess, Some(0))));
    assert_eq!(jobs.next(), Some((1, work(PostProcess, Some(0)).unwrap())));
}

/// "Undo" of a deleted version while a job waits for its turn: the job still
/// takes the text it was asked for, never the one that came back.
#[test]
fn a_waiting_job_keeps_its_version_when_a_deleted_one_comes_back() {
    let mut jobs = Jobs::default();
    jobs.push(1, work(PostProcess, Some(1)));
    jobs.push(2, work(PostProcess, Some(1)));
    jobs.push(3, work(PostProcess, None));
    jobs.version_is_back(1, 1);
    jobs.version_is_back(1, 3);
    jobs.version_is_back(3, 0);
    assert_eq!(jobs.next(), Some((1, work(PostProcess, Some(2)).unwrap())));
    assert_eq!(jobs.next(), Some((2, work(PostProcess, Some(1)).unwrap())));
    assert_eq!(jobs.next(), Some((3, work(PostProcess, None).unwrap())));
}

#[test]
fn a_job_that_transcribes_and_post_processes_keeps_its_mode() {
    let mut jobs = Jobs::default();
    assert!(jobs.push(1, work(TranscribeAndPostProcess, None)));
    assert_eq!(
        jobs.next(),
        Some((1, work(TranscribeAndPostProcess, None).unwrap()))
    );
}

#[test]
fn entries_go_before_files() {
    let mut jobs = Jobs::default();
    jobs.push(1, None);
    jobs.push(2, work(Transcribe, None));
    jobs.push(3, work(PostProcess, None));
    assert_eq!(jobs.next(), Some((2, Work::TRANSCRIBE)));
    assert_eq!(jobs.next(), Some((3, work(PostProcess, None).unwrap())));
    assert_eq!(jobs.next(), Some((1, Work::TRANSCRIBE)));
    assert_eq!(jobs.next(), None);
}

#[test]
fn an_entry_has_one_job_at_a_time() {
    let mut jobs = Jobs::default();
    assert!(jobs.push(1, work(PostProcess, None)));
    assert!(!jobs.push(1, work(Transcribe, None)));
    assert_eq!(jobs.next(), Some((1, work(PostProcess, None).unwrap())));
    assert_eq!(jobs.next(), None);
}

#[test]
fn unqueue_drops_a_post_process_job() {
    let mut jobs = Jobs::default();
    jobs.push(1, work(PostProcess, None));
    assert!(jobs.unqueue(1));
    assert!(jobs.is_idle());
    assert_eq!(jobs.next(), None);
}

#[test]
fn only_post_processing_skips_the_transcription() {
    assert!(Transcribe.transcribes());
    assert!(TranscribeAndPostProcess.transcribes());
    assert!(!PostProcess.transcribes());
}

fn entry_with_hint(versions: Vec<HistoryVersion>) -> HistoryEntry {
    let mut entry = test_entry(versions);
    entry.window_context.word_replacements =
        vec![danywhere_core::dictation_context::WordReplacement {
            original: "Bild".into(),
            replacement: "Build".into(),
        }];
    entry
}

// DanyWhere: the selected text an entry was dictated with
// (`selected_text`), sent again by History's wand.

/// An entry dictated from `transcript` with context (`context`) and a
/// selection.
fn selected_entry(transcript: &str, context: bool) -> HistoryEntry {
    let mut entry = test_entry(vec![HistoryVersion::transcribed(transcript, None)]);
    entry.window_context.window_app_id = Some("com.apple.mail".to_string());
    entry.window_context.window_app_name = Some("Mail".to_string());
    entry.window_context.window_title = Some("Kaffee".to_string());
    entry.window_context.context_requested = context;
    entry.selection = Some(danywhere_core::history_entry::EntrySelection {
        text: "Hättest du Donnerstag Zeit?".to_string(),
        chars: 27,
        truncated: false,
        app_name: Some("Mail".to_string()),
        sent_at: Some(5),
    });
    entry
}

/// A History in a folder of its own, with one entry dictated with
/// context and a selection not sent yet.
fn history_with_unsent_selection() -> (tempfile::TempDir, HistoryManager, i64) {
    let dir = tempfile::tempdir().expect("temp dir");
    let hm = HistoryManager::open(
        dir.path(),
        Arc::new(danywhere_core::events::testing::RecordingSink::default()),
        Arc::new(|| danywhere_core::settings::RecordingStorageLimit::Unlimited),
    )
    .expect("open history");
    let entry = hm
        .save_entry(
            "a.opus".to_string(),
            "ja Donnerstag passt mir".to_string(),
            true,
            None,
            Default::default(),
        )
        .expect("save");
    hm.record_entry_context(entry.id, None, &[], Some(&[]))
        .expect("context");
    hm.record_entry_selection(
        entry.id,
        &danywhere_core::history_entry::EntrySelection {
            text: "Hättest du Donnerstag Zeit?".to_string(),
            chars: 27,
            truncated: false,
            app_name: Some("Mail".to_string()),
            sent_at: None,
        },
    )
    .expect("selection");
    (dir, hm, entry.id)
}

fn entry_in(hm: &HistoryManager, id: i64) -> HistoryEntry {
    danywhere_core::runtime::block_on(hm.get_entry_by_id(id))
        .expect("read")
        .expect("the entry")
}

#[test]
fn post_processing_again_marks_the_selection_sent_once_it_went_along() {
    // The review of 2026-11-30: the wand sent it, but History kept it
    // as not sent, unlike "Transcribe Again" and the redos.
    let (_dir, hm, id) = history_with_unsent_selection();
    let entry = entry_in(&hm, id);
    assert!(entry.window_context.context_requested);
    let before = chrono::Utc::now().timestamp();
    record_what_went_along(
        &hm,
        &entry,
        entry.window_context.context_requested,
        &[],
        true,
        None,
    );
    let sent_at = entry_in(&hm, id)
        .selection
        .and_then(|selection| selection.sent_at)
        .expect("marked sent");
    assert!(sent_at >= before, "{sent_at}");
}

#[test]
fn post_processing_again_that_sent_no_selection_leaves_it_unsent() {
    let (_dir, hm, id) = history_with_unsent_selection();
    let entry = entry_in(&hm, id);
    record_what_went_along(
        &hm,
        &entry,
        entry.window_context.context_requested,
        &[],
        false,
        None,
    );
    let selection = entry_in(&hm, id).selection.expect("the selection");
    assert_eq!(selection.sent_at, None);
}

/// DanyWhere: History's wand keeps what became of the context, for an
/// entry dictated with context and for one dictated without (it says
/// why none went along).
#[test]
fn post_processing_again_keeps_what_became_of_the_context() {
    use danywhere_core::dictation_context::ContextScope;
    let outcome_of = |hm: &HistoryManager, id: i64| entry_in(hm, id).window_context.context_outcome;
    let (_dir, hm, id) = history_with_unsent_selection();
    let entry = entry_in(&hm, id);
    assert!(entry.window_context.context_requested);
    let none_earlier = EntryContextOutcome::NoneEarlier {
        scope: ContextScope::Window,
    };
    record_what_went_along(
        &hm,
        &entry,
        entry.window_context.context_requested,
        &[],
        false,
        Some(&none_earlier),
    );
    assert_eq!(outcome_of(&hm, id), Some(none_earlier));

    // One dictated without context.
    let plain = hm
        .save_entry(
            "b.opus".to_string(),
            "ohne Kontext".to_string(),
            true,
            None,
            Default::default(),
        )
        .expect("save");
    assert!(!plain.window_context.context_requested);
    let not_asked = EntryContextOutcome::NotAsked;
    record_what_went_along(
        &hm,
        &plain,
        plain.window_context.context_requested,
        &[],
        false,
        Some(&not_asked),
    );
    assert_eq!(outcome_of(&hm, plain.id), Some(not_asked));
    assert!(!entry_in(&hm, plain.id).window_context.context_requested);

    // A post-processing that looked for no context leaves none.
    record_what_went_along(
        &hm,
        &entry,
        entry.window_context.context_requested,
        &[],
        false,
        None,
    );
    assert_eq!(outcome_of(&hm, id), None);
}

#[test]
fn a_reworked_entry_reworks_its_selection_again() {
    let entry = selected_entry("", true);
    // With a spoken instruction there is work to do: the selection, which
    // goes as a piece (`dictation_context::redo_query`).
    assert!(!nothing_to_post_process(
        &entry,
        "",
        Some("mach das höflicher")
    ));
    // Without one, or without a selection, nothing.
    assert!(nothing_to_post_process(&entry, "  ", None));
    assert!(nothing_to_post_process(&entry, "", Some("  ")));
    let mut plain = entry.clone();
    plain.selection = None;
    assert!(nothing_to_post_process(
        &plain,
        "",
        Some("mach das höflicher")
    ));
    // A transcript always has work.
    assert!(!nothing_to_post_process(&plain, "hallo", None));
}

#[test]
fn post_processing_starts_from_the_version_chosen_or_the_top() {
    let processed = entry_with_hint(vec![
        HistoryVersion::transcription("raw"),
        test_version("Clean.", VersionAuthor::Ai),
    ]);
    let (text, hint) = post_process_input(&processed, None).unwrap();
    assert_eq!(text, "Clean.");
    assert!(hint.is_empty());
    let (text, hint) = post_process_input(&processed, Some(0)).unwrap();
    assert_eq!(text, "raw");
    assert_eq!(hint.len(), 1);
    assert_eq!(
        post_process_input(&processed, Some(2)).err(),
        Some(VersionError::NoSuchVersion)
    );
}

#[test]
fn the_word_list_hint_goes_along_only_with_the_transcript_wherever_it_is() {
    let moved = entry_with_hint(vec![
        test_version("Clean.", VersionAuthor::Ai),
        HistoryVersion::transcription("raw"),
    ]);
    let (text, hint) = post_process_input(&moved, None).unwrap();
    assert_eq!(text, "raw");
    assert_eq!(hint.len(), 1);
    let (_, hint) = post_process_input(&moved, Some(0)).unwrap();
    assert!(hint.is_empty());
    // Transcribed again: the hint is the newer transcription's.
    let again = entry_with_hint(vec![
        HistoryVersion::transcribed("old", Some(1)),
        HistoryVersion::transcribed("new", Some(5)),
    ]);
    assert!(post_process_input(&again, Some(0)).unwrap().1.is_empty());
    assert_eq!(post_process_input(&again, Some(1)).unwrap().1.len(), 1);
    // The user changed it: not what the word list replaced in.
    let mut edited = HistoryVersion::transcription("raw, mine");
    edited
        .steps
        .push(danywhere_core::history_versions::VersionStep {
            by: VersionAuthor::User,
            at: Some(2),
            prompt_name: None,
            model: None,
            spoken_instruction: false,
            prompts: Vec::new(),
            profile: None,
            provider: None,
            instruction: None,
            selection: None,
            request: None,
            server: None,
            text_pieces: 0,
            added_later: false,
            took_ms: None,
            replaced: None,
        });
    let edited = entry_with_hint(vec![edited]);
    assert!(post_process_input(&edited, None).unwrap().1.is_empty());
}

#[test]
fn transcribing_again_post_processes_as_dictated() {
    assert!(!Transcribe.post_processes(false));
    assert!(Transcribe.post_processes(true));
}

#[test]
fn the_post_processing_modes_always_post_process() {
    for requested in [false, true] {
        assert!(TranscribeAndPostProcess.post_processes(requested));
        assert!(PostProcess.post_processes(requested));
    }
}

#[test]
fn a_failed_post_processing_without_transcription_has_its_own_notice() {
    let failure = PostProcessFailure::unknown();
    assert_eq!(
        post_process_failure_notice(&failure, true, None).code,
        NoticeCode::FilePostProcessFailed
    );
    assert_eq!(
        post_process_failure_notice(&failure, false, None).code,
        NoticeCode::HistoryPostProcessFailed
    );
}

/// DanyWhere: both notices name the reason, as a dictation's does.
#[test]
fn a_failed_post_processing_of_an_entry_names_its_reason() {
    let mut settings = danywhere_core::settings::get_default_settings();
    settings
        .post_process_models
        .insert("openai".to_string(), "gpt-9".to_string());
    let failure = PostProcessFailure::new(
        &settings,
        danywhere_core::post_process_failure::FailureReason::ModelNotFound,
    );
    let detail = serde_json::json!({
        "reason": "model-not-found",
        "providerId": "openai",
        "provider": "OpenAI",
        "model": "gpt-9",
    })
    .to_string();
    for transcribed in [true, false] {
        let notice = post_process_failure_notice(&failure, transcribed, None);
        assert_eq!(notice.source, NoticeSource::File);
        assert_eq!(notice.detail.as_deref(), Some(detail.as_str()));
    }
}

#[test]
fn reprocess_modes_reach_the_frontend_in_snake_case() {
    assert_eq!(
        serde_json::to_string(&TranscribeAndPostProcess).unwrap(),
        "\"transcribe_and_post_process\""
    );
    assert_eq!(
        serde_json::to_string(&PostProcess).unwrap(),
        "\"post_process\""
    );
    assert_eq!(
        serde_json::to_string(&Transcribe).unwrap(),
        "\"transcribe\""
    );
}

// ---- Hearing an entry again, its spoken instruction too (F6 ii) ------

fn tone(n: usize) -> Vec<f32> {
    (0..n).map(|i| 0.4 * (i as f32 * 0.05).sin()).collect()
}

/// What a fake speech model hears in `len` samples of `part`.
fn heard(len: usize, part: Part) -> Transcription {
    Transcription {
        text: format!("{part:?} of {len}"),
        language: None,
        word_replacements: Vec::new(),
        model_id: Some("fake-model".into()),
        takes_vocabulary: false,
        server: None,
    }
}

/// An entry whose recording `handy-1.opus` has 16 000 samples, with an
/// instruction whose audio is `instruction` (its file and samples; no
/// samples: the file isn't there).
fn entry_with_audio(dir: &Path, instruction: Option<(&str, usize)>) -> HistoryEntry {
    danywhere_storage::recording::save_opus_file(dir.join("handy-1.opus"), &tone(16_000)).unwrap();
    let mut entry = test_entry(vec![HistoryVersion::transcription("old words")]);
    if let Some((file, samples)) = instruction {
        if samples > 0 {
            danywhere_storage::recording::save_opus_file(dir.join(file), &tone(samples)).unwrap();
        }
        entry.spoken_instruction = Some("old instruction".into());
        entry.spoken_instruction_file = Some(file.into());
    }
    entry
}

/// The recordings in a folder, read as History reads them.
struct Folder<'a>(&'a Path);

impl EntryAudio for Folder<'_> {
    fn recording_samples(&self, entry: &HistoryEntry) -> Result<Vec<f32>> {
        HistoryManager::recording_samples_in(entry, self.0)
    }

    fn instruction_samples(&self, file: &str) -> Result<Vec<f32>> {
        danywhere_storage::recording::read_recording_samples(self.0.join(file))
    }
}

/// The jobs' own [`super::hear_again_in_parts`] over the recordings in
/// `dir`.
fn hear_again_in_parts(
    entry: &HistoryEntry,
    dir: &Path,
    pieces: &danywhere_core::history_entry::EntryTextPieces,
    transcribe: &mut dyn FnMut(Vec<f32>, Part) -> Result<Option<Transcription>>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<HeardAgain>> {
    super::hear_again_in_parts(entry, &Folder(dir), pieces, transcribe, cancelled)
}

/// [`hear_again_in_parts`] for an entry without text pieces.
fn hear_again(
    entry: &HistoryEntry,
    dir: &Path,
    transcribe: &mut dyn FnMut(Vec<f32>, Part) -> Result<Option<Transcription>>,
) -> Result<Option<HeardAgain>> {
    hear_again_in_parts(entry, dir, &Default::default(), transcribe, &|| false)
}

/// Hears `entry` again with the fake model; the parts it was asked to
/// hear, with their lengths.
fn hear(
    entry: &HistoryEntry,
    dir: &Path,
    cancel_at: Option<Part>,
) -> (Option<HeardAgain>, Vec<(Part, usize)>) {
    let mut calls = Vec::new();
    let heard_again = hear_again(entry, dir, &mut |samples, part| {
        calls.push((part, samples.len()));
        Ok((cancel_at != Some(part)).then(|| heard(samples.len(), part)))
    })
    .expect("hear again");
    (heard_again, calls)
}

#[test]
fn transcribing_again_hears_the_text_and_the_spoken_instruction() {
    let dir = tempfile::tempdir().unwrap();
    let entry = entry_with_audio(dir.path(), Some(("handy-1-instruction.opus", 4_000)));

    let (again, calls) = hear(&entry, dir.path(), None);

    assert_eq!(
        calls,
        vec![(Part::Text, 16_000), (Part::Instruction, 4_000)]
    );
    let again = again.expect("not cancelled");
    assert_eq!(again.text.text, "Text of 16000");
    assert_eq!(again.instruction.as_deref(), Some("Instruction of 4000"));
}

#[test]
fn without_a_spoken_instruction_only_the_text_is_heard() {
    let dir = tempfile::tempdir().unwrap();
    let entry = entry_with_audio(dir.path(), None);

    let (again, calls) = hear(&entry, dir.path(), None);

    assert_eq!(calls, vec![(Part::Text, 16_000)]);
    assert_eq!(again.expect("not cancelled").instruction, None);
}

#[test]
fn an_instruction_whose_audio_is_gone_keeps_its_text() {
    let dir = tempfile::tempdir().unwrap();
    let entry = entry_with_audio(dir.path(), Some(("handy-1-instruction.opus", 0)));

    let (again, calls) = hear(&entry, dir.path(), None);

    assert_eq!(calls, vec![(Part::Text, 16_000)]);
    assert_eq!(again.expect("not cancelled").instruction, None);
}

#[test]
fn a_cancel_while_the_instruction_is_heard_cancels_the_job() {
    let dir = tempfile::tempdir().unwrap();
    let entry = entry_with_audio(dir.path(), Some(("handy-1-instruction.opus", 4_000)));

    let (again, calls) = hear(&entry, dir.path(), Some(Part::Instruction));

    assert_eq!(
        calls,
        vec![(Part::Text, 16_000), (Part::Instruction, 4_000)]
    );
    assert!(again.is_none());
}

// ---- Post-processing with the spoken instruction (strand Z1) ---------

/// A wand's job, with the entry's spoken instruction or without it.
fn wand(use_instruction: bool) -> Work {
    Work {
        use_instruction,
        ..work(PostProcess, None).unwrap()
    }
}

/// A wand's job with an instruction typed in History.
fn typed(instruction: &str) -> Work {
    Work {
        instruction: Some(instruction.to_string()),
        ..wand(true)
    }
}

fn with_instruction(text: Option<&str>) -> HistoryEntry {
    let mut entry = test_entry(vec![HistoryVersion::transcription("words")]);
    entry.spoken_instruction = text.map(str::to_string);
    entry
}

#[test]
fn transcribing_again_post_processes_with_the_instruction_heard_again() {
    let entry = with_instruction(Some("translate it into Polsh"));
    assert_eq!(
        instruction_for(&entry, Some("translate it into Polish".into()), &wand(true)).as_deref(),
        Some("translate it into Polish")
    );
}

#[test]
fn an_instruction_whose_audio_is_gone_post_processes_with_its_text() {
    let entry = with_instruction(Some("make it formal"));
    assert_eq!(
        instruction_for(&entry, None, &wand(true)).as_deref(),
        Some("make it formal")
    );
}

#[test]
fn the_wand_without_the_instruction_leaves_it_out() {
    let entry = with_instruction(Some("make it formal"));
    assert_eq!(instruction_for(&entry, None, &wand(false)), None);
    assert_eq!(
        instruction_for(&entry, Some("again".into()), &wand(false)),
        None
    );
    assert_eq!(
        instruction_for(&with_instruction(None), None, &wand(true)),
        None
    );
}

// DanyWhere (user, 2026-11-29): an instruction typed in History runs
// instead of the entry's spoken one, trimmed; a blank one is none.
#[test]
fn an_instruction_typed_in_history_runs_instead_of_the_spoken_one() {
    let spoken = with_instruction(Some("make it formal"));
    assert_eq!(
        instruction_for(&spoken, None, &typed("  translate it into English ")).as_deref(),
        Some("translate it into English")
    );
    assert_eq!(
        instruction_for(&spoken, Some("heard again".into()), &typed("shorter")).as_deref(),
        Some("shorter")
    );
    assert_eq!(
        instruction_for(&with_instruction(None), None, &typed("shorter")).as_deref(),
        Some("shorter")
    );
    // Also when the wand would leave the spoken one out.
    let typed_without = Work {
        use_instruction: false,
        ..typed("shorter")
    };
    assert_eq!(
        instruction_for(&spoken, None, &typed_without).as_deref(),
        Some("shorter")
    );
    // A blank one is no instruction of its own.
    assert_eq!(
        instruction_for(&spoken, None, &typed("   ")).as_deref(),
        Some("make it formal")
    );
}

#[test]
fn a_job_keeps_the_instruction_typed_for_it() {
    let mut jobs = Jobs::default();
    assert!(jobs.push(1, Some(typed("translate it into English"))));
    assert_eq!(
        jobs.next().map(|(_, work)| work.instruction),
        Some(Some("translate it into English".to_string()))
    );
    assert_eq!(typed(" \n ").typed_instruction(), None);
    assert_eq!(typed(" shorter ").typed_instruction(), Some("shorter"));
}

#[test]
fn a_job_keeps_whether_it_uses_the_instruction() {
    let mut jobs = Jobs::default();
    let without = Work {
        use_instruction: false,
        ..work(PostProcess, Some(1)).unwrap()
    };
    jobs.push(7, Some(without.clone()));
    assert_eq!(jobs.next(), Some((7, without)));
    // A file has none anyway; an entry transcribed again uses its own.
    jobs.push(8, None);
    assert!(jobs.next().is_some_and(|(_, work)| work.use_instruction));
}

#[test]
fn with_an_instruction_transcribing_again_always_post_processes() {
    let mode = PostProcessMode::WithInstructionKey;
    assert!(job_post_processes(
        mode,
        Transcribe,
        false,
        Some("make it formal")
    ));
    assert!(
        job_post_processes(mode, Transcribe, false, Some("")),
        "heard as nothing"
    );
    assert!(!job_post_processes(mode, Transcribe, false, None));
    assert!(job_post_processes(mode, Transcribe, true, None));
}

/// DanyWhere (review of 2026-11-26, finding 1): with "never" in the
/// profile in use no job of History sends anything to a provider, as
/// History's page offers neither the wand nor post-processing with
/// "Re-transcribe" then (`postProcessEntry.ts`). The entry keeps its
/// mark, so a job in a profile that post-processes does it again.
#[test]
fn with_never_in_the_profile_in_use_no_job_post_processes() {
    for mode in [Transcribe, TranscribeAndPostProcess, PostProcess] {
        for requested in [false, true] {
            for instruction in [None, Some(""), Some("make it formal")] {
                let case = format!("{mode:?}, requested {requested}, {instruction:?}");
                assert!(
                    !job_post_processes(PostProcessMode::Never, mode, requested, instruction),
                    "{case}"
                );
                for allowed in [PostProcessMode::WithInstructionKey, PostProcessMode::Always] {
                    assert_eq!(
                        job_post_processes(allowed, mode, requested, instruction),
                        job_wants_post_processing(mode, requested, instruction),
                        "{case}, {allowed:?}"
                    );
                }
            }
        }
    }
    assert!(
        job_wants_post_processing(Transcribe, true, None),
        "the mark"
    );
}

#[test]
fn an_instruction_alone_is_something_to_work_on() {
    assert!(!nothing_to_work_on("", Some("write a polite no")));
    assert!(nothing_to_work_on("", Some("  ")));
    assert!(nothing_to_work_on("", None));
    assert!(!nothing_to_work_on("words", None));
}

#[test]
fn an_entry_made_of_an_instruction_alone_is_heard_again() {
    // Its recording is empty (F5 i): only the instruction is heard.
    let dir = tempfile::tempdir().unwrap();
    let mut entry = entry_with_audio(dir.path(), Some(("handy-1-instruction.opus", 4_000)));
    danywhere_storage::recording::save_opus_file(dir.path().join("handy-1.opus"), &[]).unwrap();
    entry.versions = vec![HistoryVersion::transcription("")];

    let (again, calls) = hear(&entry, dir.path(), None);

    assert_eq!(calls, vec![(Part::Instruction, 4_000)]);
    let again = again.expect("not cancelled");
    assert_eq!(again.text.text, "");
    assert_eq!(again.instruction.as_deref(), Some("Instruction of 4000"));
}

#[test]
fn an_empty_recording_without_an_instruction_still_fails() {
    let dir = tempfile::tempdir().unwrap();
    let entry = entry_with_audio(dir.path(), None);
    danywhere_storage::recording::save_opus_file(dir.path().join("handy-1.opus"), &[]).unwrap();
    assert!(hear_again(&entry, dir.path(), &mut |_, _| unreachable!()).is_err());
}

#[test]
fn a_post_processing_that_added_nothing_ends_unchanged() {
    assert_eq!(finished_status(true), TranscriptionJobStatus::Unchanged);
    assert_eq!(finished_status(false), TranscriptionJobStatus::Finished);
    // The frontend's notice listens for this state.
    assert_eq!(
        serde_json::to_string(&TranscriptionJobStatus::Unchanged).unwrap(),
        r#"{"state":"unchanged"}"#
    );
}

// DanyWhere: stage 1 of the workflows, session 3 (user, 2026-12-11, 271 a
// and 272 a): History transcribes and post-processes a dictation again with
// the prompt of the end it took, as it was dictated.

const ENGLISH: &str = "prompt_1797000000001";

fn library() -> Vec<LLMPrompt> {
    vec![LLMPrompt {
        id: ENGLISH.to_string(),
        name: "Auf Englisch".to_string(),
        prompt: "Translate into English.".to_string(),
    }]
}

/// An entry that ended with ⌃E "Auf Englisch", with `spoken` spoken.
fn ended_with_english(spoken: Option<&str>) -> HistoryEntry {
    use danywhere_core::dictation_record::{DictationRecord, RecordedEnd};
    let mut entry = with_instruction(spoken);
    entry.dictation = Some(DictationRecord {
        end: Some(RecordedEnd {
            id: "end_1797000000002".to_string(),
            name: "Auf Englisch".to_string(),
            shortcut: "ctrl+e".to_string(),
            prompt_id: ENGLISH.to_string(),
        }),
        ..Default::default()
    });
    entry
}

#[test]
fn transcribing_again_post_processes_with_the_prompt_of_the_end_it_took() {
    let entry = ended_with_english(None);
    for work in [
        Work::TRANSCRIBE,
        work(TranscribeAndPostProcess, None).unwrap(),
        wand(true),
    ] {
        assert_eq!(
            request_instruction_for(&entry, &work, &library(), "words", None).as_deref(),
            Some("Translate into English."),
            "{work:?}"
        );
    }
    let spoken = ended_with_english(Some("kürzer"));
    assert_eq!(
        request_instruction_for(
            &spoken,
            &Work::TRANSCRIBE,
            &library(),
            "words",
            Some("kürzer")
        )
        .as_deref(),
        Some("Translate into English.\n\nkürzer")
    );
}

#[test]
fn a_prompt_chosen_an_instruction_typed_or_none_leave_the_ends_prompt_out() {
    let entry = ended_with_english(Some("kürzer"));
    let chosen = Work {
        prompt_ids: Some(vec!["diktat_de".to_string()]),
        ..wand(true)
    };
    assert_eq!(
        request_instruction_for(&entry, &chosen, &library(), "words", Some("kürzer")).as_deref(),
        Some("kürzer")
    );
    assert_eq!(
        request_instruction_for(
            &entry,
            &typed("shorter"),
            &library(),
            "words",
            Some("shorter")
        )
        .as_deref(),
        Some("shorter")
    );
    assert_eq!(
        request_instruction_for(&entry, &wand(false), &library(), "words", None),
        None
    );
    // An entry from before, without its end's prompt, goes as before.
    let older = with_instruction(Some("kürzer"));
    assert_eq!(
        request_instruction_for(&older, &wand(true), &library(), "words", Some("kürzer"))
            .as_deref(),
        Some("kürzer")
    );
}

// DanyWhere: the text pieces an entry's dictation put in with what was
// spoken (`context_collection::text`): History's wand puts them in again
// where it starts from the transcript, and leaves a version made from it,
// which has them in already, as it is.

fn paragraph_before() -> danywhere_core::history_entry::EntryTextPieces {
    danywhere_core::history_entry::EntryTextPieces {
        pieces: vec![danywhere_core::history_entry::EntryTextPiece {
            text: "Der Vertrag läuft bis März.".to_string(),
            app: Some("Mail".to_string()),
            taken_at_ms: 500,
            ..Default::default()
        }],
        spoken_from_ms: 1000,
        last_text: false,
        after: None,
    }
}

#[test]
fn post_processing_the_transcript_again_puts_its_text_pieces_in() {
    let entry = test_entry(vec![HistoryVersion::transcribed("hallo", None)]);
    assert_eq!(
        with_text_pieces(&entry, None, "hallo", &paragraph_before()),
        "Der Vertrag läuft bis März.\n\nhallo"
    );
    assert_eq!(
        with_text_pieces(&entry, Some(0), "hallo", &paragraph_before()),
        "Der Vertrag läuft bis März.\n\nhallo"
    );
}

#[test]
fn a_version_made_from_the_transcript_has_its_text_pieces_in_already() {
    let entry = test_entry(vec![
        HistoryVersion::transcribed("hallo", None),
        test_version("Der Vertrag läuft bis März. Hallo.", VersionAuthor::Ai),
    ]);
    let top = "Der Vertrag läuft bis März. Hallo.";
    assert_eq!(
        with_text_pieces(&entry, None, top, &paragraph_before()),
        top
    );
    // The transcript beneath, chosen, gets them.
    assert_eq!(
        with_text_pieces(&entry, Some(0), "hallo", &paragraph_before()),
        "Der Vertrag läuft bis März.\n\nhallo"
    );
}

#[test]
fn without_text_pieces_the_transcript_goes_exactly() {
    let entry = test_entry(vec![HistoryVersion::transcribed("  hallo ", None)]);
    assert_eq!(
        with_text_pieces(&entry, None, "  hallo ", &Default::default()),
        "  hallo "
    );
}

#[test]
fn an_older_transcript_post_processed_again_gets_its_text_pieces_too() {
    // "Transcribe Again" put a newer transcript on top; the first is still
    // what was spoken, beside the same pieces.
    let entry = test_entry(vec![
        HistoryVersion::transcribed("hallo", Some(100)),
        HistoryVersion::transcribed("hallo neu", Some(200)),
    ]);
    assert_eq!(
        with_text_pieces(&entry, Some(0), "hallo", &paragraph_before()),
        "Der Vertrag läuft bis März.\n\nhallo"
    );
    assert_eq!(
        with_text_pieces(&entry, Some(1), "hallo neu", &paragraph_before()),
        "Der Vertrag läuft bis März.\n\nhallo neu"
    );
}

// ---- "Transcribe Again" cuts where its dictation cut for a text piece ------

/// Two seconds of speech, 0.3 s of a pause the sink kept of a longer one,
/// two seconds of speech: 68 800 samples.
fn two_sentences() -> Vec<f32> {
    let mut seed: u32 = 11;
    let mut samples = Vec::new();
    for (ms, loud) in [(2_000, true), (300, false), (2_000, true)] {
        for _ in 0..ms * 16 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let unit = f32::from((seed >> 16) as u16) / f32::from(u16::MAX) - 0.5;
            samples.push(unit * if loud { 0.6 } else { 0.004 });
        }
    }
    samples
}

#[test]
fn transcribing_again_cuts_at_the_place_of_the_piece_after_a_long_pause_too() {
    let dir = tempfile::tempdir().unwrap();
    danywhere_storage::recording::save_opus_file(dir.path().join("handy-1.opus"), &two_sentences())
        .unwrap();
    let entry = test_entry(vec![HistoryVersion::transcription("old words")]);
    // Pressed ten seconds after the recording began, after a long silence
    // the recording left out: its dictation cut 2.1 s into what was kept,
    // in the pause, and History keeps that cut.
    let pieces = danywhere_core::history_entry::EntryTextPieces {
        pieces: vec![danywhere_core::history_entry::EntryTextPiece {
            text: "den Vertrag".to_string(),
            taken_at_ms: 1_000 + 10_000,
            recording_place: Some(2_100 * 16),
            ..Default::default()
        }],
        spoken_from_ms: 1_000,
        last_text: false,
        after: None,
    };
    let mut calls = Vec::new();
    let again = hear_again_in_parts(
        &entry,
        dir.path(),
        &pieces,
        &mut |samples, part| {
            calls.push((part, samples.len()));
            Ok(Some(heard(samples.len(), part)))
        },
        &|| false,
    )
    .expect("hear again")
    .expect("not cancelled");
    // Two runs, cut at the very sample History keeps, every sample once.
    assert_eq!(calls.len(), 2, "{calls:?}");
    let first = calls[0].1;
    assert_eq!(first, 2_100 * 16, "{calls:?}");
    let total: usize = calls.iter().map(|(_, len)| len).sum();
    assert_eq!(total, 2_000 * 16 + 300 * 16 + 2_000 * 16);
    assert_eq!(again.parts.len(), 2);
    // The fake's words end no sentence: the short piece stays in it.
    let text = pieces.text_with_parts(&again.parts);
    assert_eq!(
        text,
        format!("Text of {first} den Vertrag Text of {}", total - first)
    );
    // History's transcript: what was spoken, the parts in one.
    assert_eq!(
        again.text.text,
        format!("Text of {first} Text of {}", total - first)
    );
}

#[test]
fn transcribing_again_without_a_piece_inside_hears_the_recording_once() {
    let dir = tempfile::tempdir().unwrap();
    let entry = entry_with_audio(dir.path(), None);
    let pieces = danywhere_core::history_entry::EntryTextPieces {
        pieces: vec![danywhere_core::history_entry::EntryTextPiece {
            text: "vorher".to_string(),
            taken_at_ms: 500,
            ..Default::default()
        }],
        spoken_from_ms: 1_000,
        last_text: false,
        after: None,
    };
    let mut calls = Vec::new();
    let again = hear_again_in_parts(
        &entry,
        dir.path(),
        &pieces,
        &mut |samples, part| {
            calls.push((part, samples.len()));
            Ok(Some(heard(samples.len(), part)))
        },
        &|| false,
    )
    .expect("hear again")
    .expect("not cancelled");
    assert_eq!(calls, vec![(Part::Text, 16_000)]);
    assert_eq!(again.parts.len(), 1);
    assert_eq!(
        pieces.text_with_parts(&again.parts),
        "vorher\n\nText of 16000"
    );
}
