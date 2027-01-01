//! Background transcriptions (a file, or an entry transcribed or
//! post-processed again), one at a time in chunks that yield to dictation.
//! Progress is kept in memory.

use anyhow::{anyhow, Result};
use log::{info, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::cell::Cell;
use std::collections::{BTreeMap, VecDeque};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use danywhere_core::surface::Surface;
use std::thread;
use std::time::Duration;

use crate::transcription::{panic_payload_message, ChunkControl, TranscriptionManager};
use danywhere_audio::audio_toolkit::decode_audio_file;
use danywhere_core::dictation_context::{ContextQuery, EntryContextOutcome};
use danywhere_core::entry_app_profile::{ask_as_its_end, hear_as_its_end, AppProfileRun, NotRun};
use danywhere_core::events::TranscriptionJobStatus;
use danywhere_core::events::{CoreEvent, EventSink};
use danywhere_core::failed_request::FailedRequest;
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::history_versions::named::{VersionAt, VersionName};
use danywhere_core::history_versions::{
    NewTranscription, PostProcessTarget, PostProcessed, VersionError,
};
use danywhere_core::job_history::{EntryAudio, JobHistory};
use danywhere_core::notice_board::NoticeBoard;
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::post_process_failure::PostProcessFailure;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::settings::{AppSettings, LLMPrompt, PostProcessMode, SettingsFile};
use danywhere_core::speech_failure::notice_detail;
use danywhere_core::transcription_result::Transcription;

/// How often a waiting chunk checks whether dictation has finished.
const DICTATION_POLL: Duration = Duration::from_millis(200);

/// What a History entry's job does again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ReprocessMode {
    /// Transcribe the recording again, and post-process the result if the
    /// entry was post-processed before.
    Transcribe,
    /// Transcribe the recording again and post-process the result.
    TranscribeAndPostProcess,
    /// Keep the versions and post-process one of them, the top unless the
    /// job names another; the result is a new version on top
    /// (`history_versions`). Needs no recording.
    PostProcess,
}

impl ReprocessMode {
    /// Whether the job transcribes the recording.
    fn transcribes(self) -> bool {
        self != Self::PostProcess
    }

    /// Whether the job post-processes, given whether the entry was
    /// post-processed before. An entry a job post-processed stays marked
    /// that way, so transcribing it again later post-processes too.
    fn post_processes(self, requested: bool) -> bool {
        match self {
            Self::Transcribe => requested,
            _ => true,
        }
    }
}

/// The text a post-processing from History starts from, version `version`
/// or the top, and the word-list hint that goes with it: only with the
/// entry's transcript as the speech model wrote it, which is what the word
/// list replaced in. The transcript is found by its step, wherever the user
/// moved it (`history_versions::transcript_index`).
fn post_process_input(
    entry: &HistoryEntry,
    version: Option<u32>,
) -> std::result::Result<
    (
        &str,
        Vec<danywhere_core::dictation_context::WordReplacement>,
    ),
    VersionError,
> {
    let input = danywhere_core::history_versions::post_processing_input(&entry.versions, version)?;
    let as_transcribed = danywhere_core::history_versions::transcript_index(&entry.versions)
        == Some(input)
        && !entry.versions[input].edited_by_user();
    let hint = if as_transcribed {
        entry.window_context.word_replacements.clone()
    } else {
        Vec::new()
    };
    Ok((entry.versions[input].text.as_str(), hint))
}

/// DanyWhere: what post-processing `entry` again works on, where it takes
/// `input` from its version `version` (`None`: the top): the transcript
/// with the text pieces its dictation put in with it (`pieces`), in that
/// dictation's order; a version made from the transcript has them in
/// already, and goes as it is.
fn with_text_pieces(
    entry: &HistoryEntry,
    version: Option<u32>,
    input: &str,
    pieces: &danywhere_core::history_entry::EntryTextPieces,
) -> String {
    if takes_text_pieces(entry, version) {
        pieces.text_with(input)
    } else {
        input.to_string()
    }
}

/// DanyWhere: whether post-processing `entry` again from its version
/// `version` (`None`: the top) puts its text pieces in: where that version
/// is a transcript, the newest or one "Transcribe Again" put beneath it,
/// whose spoken words the pieces stood beside.
fn takes_text_pieces(entry: &HistoryEntry, version: Option<u32>) -> bool {
    danywhere_core::history_versions::post_processing_input(&entry.versions, version).is_ok_and(
        |index| {
            entry
                .versions
                .get(index)
                .is_some_and(danywhere_core::history_versions::pieces_stand_beside)
        },
    )
}

/// DanyWhere: `processed` as its step in History counts the text pieces its
/// request carried (`text_pieces`), for the line "Sent"; nothing where it
/// gave no text.
fn counting_text_pieces(
    mut processed: ProcessedTranscription,
    text_pieces: usize,
) -> ProcessedTranscription {
    if processed.post_processed_text.is_some() && text_pieces > 0 {
        processed.post_process_details.text_pieces = u32::try_from(text_pieces).unwrap_or(u32::MAX);
    }
    processed
}

/// The notice for a post-processing that failed: after a transcription the
/// new transcript is kept as it is, without one the entry is unchanged.
/// DanyWhere: it names the reason (`post_process_failure`), and the
/// profile it ran with where that was the one of the entry's application
/// (`profile`, its name; `entry_app_profile`).
fn post_process_failure_notice(
    failure: &PostProcessFailure,
    transcribed: bool,
    profile: Option<&str>,
) -> Notice {
    let code = if transcribed {
        NoticeCode::FilePostProcessFailed
    } else {
        NoticeCode::HistoryPostProcessFailed
    };
    match profile {
        Some(profile) => failure.notice_in_profile(code, NoticeSource::File, profile),
        None => failure.notice(code, NoticeSource::File),
    }
}

/// DanyWhere: which part of an entry a transcription hears.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// The recording: the dictation's text.
    Text,
    /// The audio of its spoken instruction.
    Instruction,
}

/// DanyWhere: what transcribing an entry again heard.
struct HeardAgain {
    text: Transcription,
    /// What was spoken, in the parts the entry's text pieces cut its
    /// recording into, as its dictation cut it (`piece_cuts`); one
    /// part for an entry without a piece inside its recording.
    parts: Vec<danywhere_core::context_collection::SpokenPart>,
    /// Where each of the entry's text pieces stands in the recording now
    /// (`danywhere_core::heard_again`).
    places: Vec<danywhere_core::piece_cuts::PiecePlace>,
    /// The spoken instruction, heard again from its own audio; `None` when
    /// the entry has none, or its audio is gone or can't be read (the text
    /// the entry has then stays).
    instruction: Option<String>,
}

/// DanyWhere: hears `entry` again with `transcribe`, as "Transcribe Again"
/// does: its recording in `audio`, then the audio of its spoken instruction
/// when it has one, with the same model and settings (F6 ii). The recording
/// is cut where `pieces`, the entry's text pieces, stand in it, at the very
/// samples its dictation cut it, each part heard by itself
/// (`danywhere_core::heard_again`); where a part fails and `cancelled` says
/// nothing, the whole recording is heard, its pieces behind it. `None`:
/// cancelled.
fn hear_again_in_parts(
    entry: &HistoryEntry,
    audio: &(impl EntryAudio + ?Sized),
    pieces: &danywhere_core::history_entry::EntryTextPieces,
    transcribe: &mut dyn FnMut(Vec<f32>, Part) -> Result<Option<Transcription>>,
    cancelled: &dyn Fn() -> bool,
) -> Result<Option<HeardAgain>> {
    use danywhere_core::context_collection::SpokenPart;
    let samples = audio
        .recording_samples(entry)
        .map_err(|e| anyhow!("Failed to load audio: {}", e))?;
    let instruction_audio = instruction_samples(entry, audio);
    // DanyWhere: an entry made of a spoken instruction alone (F5 i) has an
    // empty recording; only its instruction is heard.
    let (text, parts, places) = if samples.is_empty() {
        if instruction_audio.is_none() {
            return Err(anyhow!("Recording has no audio samples"));
        }
        let text = Transcription {
            text: String::new(),
            language: None,
            word_replacements: Vec::new(),
            model_id: None,
            takes_vocabulary: false,
            server: None,
        };
        let places = pieces.places(0);
        let first_from = danywhere_core::piece_cuts::parts_at(0, pieces.spoken_from_ms, &places)
            .first()
            .map_or(pieces.spoken_from_ms, |part| part.from_ms);
        (
            text,
            vec![SpokenPart {
                text: String::new(),
                from_ms: first_from,
            }],
            places,
        )
    } else {
        let Some(heard) = danywhere_core::heard_again::hear(
            samples,
            pieces,
            &mut |part| transcribe(part, Part::Text),
            cancelled,
        )?
        else {
            return Ok(None);
        };
        (heard.transcription, heard.parts, heard.places)
    };
    let instruction = match instruction_audio {
        Some(samples) => match transcribe(samples, Part::Instruction)? {
            Some(heard) => Some(heard.text.trim().to_string()),
            None => return Ok(None),
        },
        None => None,
    };
    Ok(Some(HeardAgain {
        text,
        parts,
        places,
        instruction,
    }))
}

/// DanyWhere: the instruction a job of `work` post-processes `entry` with:
/// one typed in History for this job (user, 2026-11-29); else the spoken
/// one, `heard` again from its audio or the one the entry keeps; none for
/// the wand's "Without the spoken instruction" (`use_instruction` false) or
/// an entry without one.
fn instruction_for(entry: &HistoryEntry, heard: Option<String>, work: &Work) -> Option<String> {
    if let Some(typed) = work.typed_instruction() {
        return Some(typed.to_string());
    }
    if !work.use_instruction {
        return None;
    }
    heard.or_else(|| entry.spoken_instruction.clone())
}

/// DanyWhere: what a job's post-processing of `text` sends in a spoken
/// instruction's place, with `instruction` ([`instruction_for`]) and the
/// prompts of `library`. As the entry was dictated (the profile's prompts,
/// the entry's spoken instruction, none typed), the prompt of the end it
/// took goes first, as it did then (`end_steps::recorded_request_instruction`,
/// stage 1 of the workflows); with a prompt chosen in the wand, an
/// instruction typed, or "Without the spoken instruction", `instruction`
/// alone.
fn request_instruction_for(
    entry: &HistoryEntry,
    work: &Work,
    library: &[LLMPrompt],
    text: &str,
    instruction: Option<&str>,
) -> Option<String> {
    let as_dictated =
        work.prompt_ids.is_none() && work.use_instruction && work.typed_instruction().is_none();
    if !as_dictated {
        return instruction.map(str::to_string);
    }
    let recorded = entry
        .dictation
        .as_ref()
        .and_then(|record| record.end.as_ref());
    danywhere_core::end_steps::recorded_request_instruction(recorded, library, text, instruction)
}

/// DanyWhere: whether a job of `mode` on an entry post-processed before as
/// `requested` asks for post-processing: with a spoken `instruction` always,
/// as the dictation did (`dictation_snapshot::wants_post_processing`). An
/// entry keeps this as its mark, so a later job post-processes it too.
fn job_wants_post_processing(
    mode: ReprocessMode,
    requested: bool,
    instruction: Option<&str>,
) -> bool {
    mode.post_processes(requested) || instruction.is_some()
}

/// DanyWhere: whether the job post-processes, in the profile in use with
/// `profile_mode`: as it asks ([`job_wants_post_processing`]), unless that
/// profile never post-processes; then nothing goes to a provider, as
/// History's page offers neither the wand nor post-processing with
/// "Re-transcribe" then (`postProcessEntry.ts`, `postProcessAvailability`).
fn job_post_processes(
    profile_mode: PostProcessMode,
    mode: ReprocessMode,
    requested: bool,
    instruction: Option<&str>,
) -> bool {
    profile_mode.allows() && job_wants_post_processing(mode, requested, instruction)
}

/// DanyWhere: a transcription heard again as `text` has nothing to work on:
/// no words, and no spoken instruction that could work alone (F5 i).
fn nothing_to_work_on(text: &str, instruction: Option<&str>) -> bool {
    text.trim().is_empty() && instruction.is_none_or(|instruction| instruction.trim().is_empty())
}

/// DanyWhere: what History's wand keeps once it post-processed `entry`:
/// the earlier entries that went along as context (`context_entry_ids`),
/// when it was dictated with context, and that the selection it kept from a
/// build before left the computer (`selection_sent`), as "Transcribe Again" and the redos keep it;
/// and, dictated with context or not, what became of its context
/// (`context_outcome`: how many went along and from where, or why none).
fn record_what_went_along(
    hm: &dyn JobHistory,
    entry: &HistoryEntry,
    with_context: bool,
    context_entry_ids: &[i64],
    selection_sent: bool,
    context_outcome: Option<&EntryContextOutcome>,
) {
    if with_context {
        if let Err(e) = hm.record_context(
            entry.id,
            &entry.window_context.word_replacements,
            Some(context_entry_ids),
        ) {
            warn!("Failed to store the entry's context: {}", e);
        }
    }
    if let Err(e) = hm.record_context_outcome(entry.id, context_outcome) {
        warn!("Failed to store what became of the entry's context: {}", e);
    }
    if selection_sent {
        if let Err(e) = hm.mark_selection_sent(entry.id) {
            warn!("Failed to mark the entry's selection as sent: {}", e);
        }
    }
}

/// DanyWhere: whether History's wand has nothing to work on in
/// `transcript` of `entry`: none, unless a spoken `instruction` reworks the
/// entry's selection.
fn nothing_to_post_process(
    entry: &HistoryEntry,
    transcript: &str,
    instruction: Option<&str>,
) -> bool {
    transcript.trim().is_empty()
        && !(entry.selection.is_some()
            && danywhere_core::prompt_frame::spoken_instruction_text(instruction).is_some())
}

/// DanyWhere: the samples of the entry's spoken instruction, when its audio
/// is there and has any; else `None`, and the instruction keeps its text.
fn instruction_samples(
    entry: &HistoryEntry,
    audio: &(impl EntryAudio + ?Sized),
) -> Option<Vec<f32>> {
    let file = entry.spoken_instruction_file.as_deref()?;
    if entry.recording_removed {
        return None;
    }
    match audio.instruction_samples(file) {
        Ok(samples) if !samples.is_empty() => Some(samples),
        Ok(_) => None,
        Err(e) => {
            warn!(
                "Kept the spoken instruction of history entry {} as it was: {}",
                entry.id, e
            );
            None
        }
    }
}

struct Running {
    entry_id: i64,
    cancelled: Arc<AtomicBool>,
}

/// What a job does to its entry.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Work {
    mode: ReprocessMode,
    /// The version a post-processing starts from, as History showed it
    /// (`history_versions::named`); `None`: the top.
    version: Option<VersionName>,
    /// DanyWhere: the prompts of the library its post-processing runs, in
    /// this order; `None`: the profile's active ones (`prompt_library`).
    prompt_ids: Option<Vec<String>>,
    /// DanyWhere: its post-processing runs with the entry's spoken
    /// instruction, if it has one; false: the wand's "Without the spoken
    /// instruction".
    use_instruction: bool,
    /// DanyWhere: an instruction typed in History for this job, which runs
    /// instead of the entry's spoken one; `None` or blank: none.
    instruction: Option<String>,
    /// DanyWhere: its post-processing runs with the profile the entry's
    /// application has today, which History's menu named by this id
    /// (`entry_app_profile`); `None`: with the profile in use.
    app_profile: Option<String>,
}

impl Work {
    /// A file's first transcription, or an entry's again.
    const TRANSCRIBE: Work = Work {
        mode: ReprocessMode::Transcribe,
        version: None,
        prompt_ids: None,
        use_instruction: true,
        instruction: None,
        app_profile: None,
    };

    /// The instruction typed for this job, trimmed, unless it is blank.
    fn typed_instruction(&self) -> Option<&str> {
        danywhere_core::prompt_frame::spoken_instruction_text(self.instruction.as_deref())
    }
}

#[derive(Default)]
struct Jobs {
    /// Entry ids waiting to be transcribed or post-processed again, with
    /// what to do. They go before files: someone is waiting on them.
    retries: VecDeque<(i64, Work)>,
    /// Entry ids of files waiting to be transcribed.
    files: VecDeque<i64>,
    running: Option<Running>,
}

impl Jobs {
    fn has(&self, entry_id: i64) -> bool {
        self.running
            .as_ref()
            .is_some_and(|r| r.entry_id == entry_id)
            || self.retries.iter().any(|&(id, _)| id == entry_id)
            || self.files.contains(&entry_id)
    }

    fn is_idle(&self) -> bool {
        self.running.is_none() && self.retries.is_empty() && self.files.is_empty()
    }

    /// Queues the entry unless it already has a job; whether it was queued.
    /// `None` is a file, transcribed for the first time.
    fn push(&mut self, entry_id: i64, work: Option<Work>) -> bool {
        if self.has(entry_id) {
            return false;
        }
        match work {
            Some(work) => self.retries.push_back((entry_id, work)),
            None => self.files.push_back(entry_id),
        }
        true
    }

    /// The next job to run: entries someone waits on, then files. A file
    /// is transcribed like an entry transcribed again.
    fn next(&mut self) -> Option<(i64, Work)> {
        self.retries
            .pop_front()
            .or_else(|| self.files.pop_front().map(|id| (id, Work::TRANSCRIBE)))
    }

    /// Drops the entry from the queues; whether it was in one.
    fn unqueue(&mut self, entry_id: i64) -> bool {
        let before = self.retries.len() + self.files.len();
        self.retries.retain(|&(id, _)| id != entry_id);
        self.files.retain(|&id| id != entry_id);
        self.retries.len() + self.files.len() != before
    }
}

/// DanyWhere: the model of a transcription that failed because a server
/// was needed for it and didn't write it, whether or not the error says
/// that the server got the recording (`sent_recording::RecordingSent`).
fn server_needed_in(
    error: &anyhow::Error,
) -> Option<&danywhere_core::server_dictation::ServerNeededForModel> {
    error.downcast_ref().or_else(|| {
        error
            .downcast_ref::<danywhere_core::sent_recording::RecordingSent>()
            .and_then(|sent| sent.error.downcast_ref())
    })
}

/// DanyWhere: a transcription of entry `id` was tried and gave no text,
/// however it failed: one that said no transcription of it had ended
/// (`DictationRecord::not_transcribed`) no longer does. Any other entry
/// stays as it was.
fn keep_tried(history: &dyn JobHistory, id: i64) {
    let kept = history.entry(id).and_then(|entry| {
        let never = entry
            .and_then(|entry| entry.dictation)
            .is_some_and(|record| record.not_transcribed);
        if never {
            history.transcription_tried(id)?;
        }
        Ok(())
    });
    if let Err(e) = kept {
        warn!("Couldn't keep that entry {id} was tried: {e}");
    }
}

/// DanyWhere: the post-processing a job runs, with History as context. The
/// app's runs `actions::process_transcription_output_with` with its
/// providers (`app_managers`); a test answers by itself (layer rework, step
/// 1e-a). Called on the job thread; it returns once the answer is there.
/// DanyWhere: it also asks the word list check
/// (`word_list_check::CheckNames`), with the same provider.
pub trait JobPostProcessing: danywhere_core::word_list_check::CheckNames + Send + Sync {
    /// `transcription` after post-processing with `settings`, if
    /// `post_process` asks for it; `context` says which earlier entries go
    /// along, `prompt_ids` which prompts of the library run instead of the
    /// profile's (`None`: the profile's), `spoken_instruction` the
    /// instruction that goes with it.
    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        context: &ContextQuery,
        prompt_ids: Option<&[String]>,
        spoken_instruction: Option<&str>,
    ) -> ProcessedTranscription;
}

/// DanyWhere: what the jobs take from outside the manager, so that it is
/// built without the app (layer rework, step 1e-a).
pub struct JobHost {
    /// History: the entries the jobs work on, and their audio.
    pub history: Arc<dyn JobHistory>,
    /// The model the jobs transcribe with; held while any job is queued.
    pub transcription: Arc<TranscriptionManager>,
    /// The stored settings: a job runs with them, in the profile in use.
    pub settings: Arc<dyn SettingsFile + Send + Sync>,
    /// Where each job's state is told.
    pub events: Arc<dyn EventSink>,
    /// The tray, and whether a dictation runs, which goes first.
    pub surface: Arc<dyn Surface>,
    /// Where a failed job's notice goes.
    pub notices: Arc<dyn NoticeBoard>,
    /// The post-processing with History as context.
    pub post_processing: Arc<dyn JobPostProcessing>,
    /// DanyWhere: the work an update's restart waits for and holds off
    /// (`danywhere_core::updates::install::AppWork`): a file being saved,
    /// a job being queued.
    pub work: danywhere_core::updates::install::AppWork,
}

pub struct TranscriptionJobManager {
    host: JobHost,
    jobs: Mutex<Jobs>,
    wake: Condvar,
    /// DanyWhere: the state last told of each job that hasn't ended, by its
    /// entry's id ([`TranscriptionJobManager::under_way`]).
    told: Mutex<BTreeMap<i64, TranscriptionJobStatus>>,
}

impl TranscriptionJobManager {
    /// Starts the thread that runs the jobs, with what `host` gives them.
    pub fn new(host: JobHost) -> Arc<Self> {
        let manager = Arc::new(Self {
            host,
            jobs: Mutex::new(Jobs::default()),
            wake: Condvar::new(),
            told: Mutex::default(),
        });
        let runner = Arc::clone(&manager);
        thread::Builder::new()
            .name("transcription-jobs".into())
            .spawn(move || runner.run_jobs())
            .expect("Failed to start the transcription job thread");
        manager
    }

    /// DanyWhere: a job runs or waits; an update's restart waits for them
    /// (`danywhere_core::updates::install::DictationGate`).
    pub fn at_work(&self) -> bool {
        !self.lock().is_idle()
    }

    fn lock(&self) -> MutexGuard<'_, Jobs> {
        self.jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Decodes `path` into a recording, then adds it to History and queues
    /// it. The recording exists first, so no entry is ever without audio.
    pub fn transcribe_file(&self, path: PathBuf) -> Result<HistoryEntry> {
        // DanyWhere: counted from its beginning, so that an update's
        // restart doesn't cut the decoding and saving off.
        let Some(_work) = self.host.work.begin() else {
            return Err(anyhow!(
                "DanyWhere is installing an update; add the file again once it started again"
            ));
        };
        // A malformed file may panic the decoder.
        let samples = catch_unwind(AssertUnwindSafe(|| decode_audio_file(&path))).unwrap_or_else(
            |payload| {
                Err(anyhow!(
                    "Failed to read the file: {}",
                    panic_payload_message(payload.as_ref())
                ))
            },
        )?;
        if samples.is_empty() {
            return Err(anyhow!("The file has no audio"));
        }

        let source_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let entry = self.host.history.add_file(samples, source_name)?;
        info!("Queued file transcription for history entry {}", entry.id);
        self.queue(entry.id, None);
        Ok(entry)
    }

    /// Queues the entry to be transcribed again from its recording, ahead
    /// of any file.
    pub fn retry(&self, entry_id: i64) {
        self.reprocess(entry_id, ReprocessMode::Transcribe, None);
    }

    /// Queues the entry to be transcribed or post-processed again, ahead of
    /// any file. `version`: the version a post-processing starts from
    /// (`None`: the top); its result goes on top.
    pub fn reprocess(&self, entry_id: i64, mode: ReprocessMode, version: Option<VersionName>) {
        self.reprocess_with_prompts(entry_id, mode, version, None, true, None);
    }

    /// DanyWhere: [`Self::reprocess`]; with `prompt_ids` its post-processing
    /// runs exactly those prompts of the library, in that order, instead of
    /// the profile's active ones (History's wand menu, `prompt_library`).
    /// `use_instruction`: with the entry's spoken instruction, if it has
    /// one; false for the wand's "Without the spoken instruction".
    /// `instruction`: one typed in History, which runs instead of it.
    pub fn reprocess_with_prompts(
        &self,
        entry_id: i64,
        mode: ReprocessMode,
        version: Option<VersionName>,
        prompt_ids: Option<Vec<String>>,
        use_instruction: bool,
        instruction: Option<String>,
    ) {
        self.queue(
            entry_id,
            Some(Work {
                mode,
                version,
                prompt_ids,
                use_instruction,
                instruction,
                app_profile: None,
            }),
        );
    }

    /// DanyWhere: queues the entry to be post-processed again, version
    /// `version` (`None`: the top), with the profile its application has
    /// today, which History's menu named `profile_id`
    /// (`entry_app_profile`); the result goes on top.
    pub fn post_process_in_app_profile(
        &self,
        entry_id: i64,
        version: Option<VersionName>,
        profile_id: String,
    ) {
        self.queue(
            entry_id,
            Some(Work {
                mode: ReprocessMode::PostProcess,
                version,
                prompt_ids: None,
                use_instruction: true,
                instruction: None,
                app_profile: Some(profile_id),
            }),
        );
    }

    /// DanyWhere: `details` in the profile a job runs in, the one in use
    /// (the stored settings, also while a dictation into an application
    /// with a profile of its own runs).
    fn in_profile_in_use(
        &self,
        details: danywhere_core::history_versions::AiStepDetails,
    ) -> danywhere_core::history_versions::AiStepDetails {
        let stored = self.stored_settings();
        details.in_profile(&stored.profiles, &stored.active_profile_id)
    }

    /// DanyWhere: `details` in the profile the job ran in: `run`'s, the
    /// profile of the entry's application, or the one in use.
    fn in_profile_of(
        &self,
        details: danywhere_core::history_versions::AiStepDetails,
        run: Option<&AppProfileRun>,
    ) -> danywhere_core::history_versions::AiStepDetails {
        match run {
            Some(run) => details.in_profile(&run.settings.profiles, &run.profile_id),
            None => self.in_profile_in_use(details),
        }
    }

    /// Queues the entry's job, unless it already has one. `None` is a file,
    /// transcribed for the first time.
    fn queue(&self, entry_id: i64, work: Option<Work>) {
        // DanyWhere: an update's restart holds new jobs off, rather than
        // drop them from the queue when the process ends.
        let Some(_work) = self.host.work.begin() else {
            info!("Job for history entry {entry_id} not queued: an update is being installed");
            self.host.notices.raise(Notice::new(
                NoticeCode::RestartingForUpdate,
                NoticeSource::File,
            ));
            return;
        };
        {
            let mut jobs = self.lock();
            if !jobs.push(entry_id, work) {
                return;
            }
            self.sync_job_active(&jobs);
            // Told under the lock: the job thread takes the job only with
            // this lock, so it tells the job at work after this, never
            // before. Two things keep a send under the lock from standing
            // still for good, and neither may change without this moving:
            // - nothing in the Rust part listens for this event. Tauri calls
            //   such a listener on the sending thread, and one that called
            //   into the job manager would wait for this lock;
            // - Tauri's feature `tracing` is off. With it a send from
            //   another thread waits for the main thread, which may itself
            //   wait for this lock in a command (retry, reprocess, cancel).
            self.tell_status(entry_id, TranscriptionJobStatus::Queued);
        }
        self.host.surface.refresh_tray();
        self.wake.notify_one();
    }

    /// Stops the entry's job: a queued one is dropped, a running one stops
    /// before its next chunk.
    pub fn cancel(&self, entry_id: i64) {
        let (was_queued, idle) = {
            let mut jobs = self.lock();
            let was_queued = jobs.unqueue(entry_id);
            if let Some(running) = jobs.running.as_ref().filter(|r| r.entry_id == entry_id) {
                running.cancelled.store(true, Ordering::Release);
            }
            self.sync_job_active(&jobs);
            // A running job reports its own end from the job loop; a queued
            // one never reaches it, so it is reported here, under the lock
            // as `queue` tells `Queued`: the entry queued again by another
            // thread is told queued after this, never before.
            if was_queued {
                self.tell_status(entry_id, TranscriptionJobStatus::Finished);
            }
            (was_queued, jobs.is_idle())
        };
        if was_queued {
            if idle && !self.host.surface.dictation_in_progress() {
                self.host
                    .transcription
                    .maybe_unload_immediately("background transcription");
            }
            self.host.surface.refresh_tray();
        }
    }

    /// Keeps the model held for as long as any job is queued or running.
    fn sync_job_active(&self, jobs: &Jobs) {
        self.host.transcription.set_job_active(!jobs.is_idle());
    }

    /// The stored settings, read through the host's file.
    fn stored_settings(&self) -> AppSettings {
        danywhere_core::settings::load(&*self.host.settings)
    }

    /// DanyWhere: every job that waits or runs, by its entry's id, in the
    /// state told last, for a window that opens while they run: it hears of
    /// what follows, and asks for this.
    pub fn under_way(&self) -> Vec<(i64, TranscriptionJobStatus)> {
        self.told()
            .iter()
            .map(|(id, status)| (*id, status.clone()))
            .collect()
    }

    fn told(&self) -> MutexGuard<'_, BTreeMap<i64, TranscriptionJobStatus>> {
        self.told
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn tell_status(&self, entry_id: i64, status: TranscriptionJobStatus) {
        // Kept before it is told: who asks after hearing it finds it so.
        match &status {
            TranscriptionJobStatus::Queued
            | TranscriptionJobStatus::Running { .. }
            | TranscriptionJobStatus::PostProcessing => {
                self.told().insert(entry_id, status.clone());
            }
            TranscriptionJobStatus::Finished
            | TranscriptionJobStatus::Unchanged
            | TranscriptionJobStatus::VersionGone
            | TranscriptionJobStatus::Failed { .. } => {
                self.told().remove(&entry_id);
            }
        }
        self.host
            .events
            .send(CoreEvent::TranscriptionJob { entry_id, status });
    }

    fn run_jobs(&self) {
        loop {
            let (entry_id, work, cancelled) = {
                let mut jobs = self.lock();
                let (entry_id, work) = loop {
                    if let Some(job) = jobs.next() {
                        break job;
                    }
                    jobs = self
                        .wake
                        .wait(jobs)
                        .unwrap_or_else(|poisoned| poisoned.into_inner());
                };
                let cancelled = Arc::new(AtomicBool::new(false));
                jobs.running = Some(Running {
                    entry_id,
                    cancelled: Arc::clone(&cancelled),
                });
                (entry_id, work, cancelled)
            };
            let mode = work.mode;
            self.tell_status(
                entry_id,
                if mode.transcribes() {
                    TranscriptionJobStatus::Running { percent: 0 }
                } else {
                    TranscriptionJobStatus::PostProcessing
                },
            );

            // A panic fails only this job; the rest of the loop still has to
            // run, or the model would stay held and the queue stuck.
            let result = catch_unwind(AssertUnwindSafe(|| {
                self.run_job(entry_id, work, &cancelled)
            }))
            .unwrap_or_else(|payload| Err(crashed(payload.as_ref())));

            let failed = result.is_err() && !cancelled.load(Ordering::Acquire);
            if failed && mode.transcribes() {
                keep_tried(&*self.host.history, entry_id);
            }
            let status = match &result {
                Err(e) if failed => TranscriptionJobStatus::Failed {
                    error: e.to_string(),
                },
                Ok(JobEnd::Finished { unchanged, .. }) => finished_status(*unchanged),
                Ok(JobEnd::VersionGone) => TranscriptionJobStatus::VersionGone,
                _ => TranscriptionJobStatus::Finished,
            };
            // The notices go before the end is told, outside the lock: a
            // listener that hears the end finds the job's notice there.
            // Raising one may tell listeners, so it never runs under the
            // lock; the job is still `running` meanwhile, so the entry can't
            // be queued again before its end is told.
            match &result {
                Err(e) if failed => {
                    let (what, code) = if mode.transcribes() {
                        ("Transcription", NoticeCode::FileTranscriptionFailed)
                    } else {
                        ("Post-processing", NoticeCode::HistoryPostProcessFailed)
                    };
                    // DanyWhere: a crash's message may quote the text it
                    // worked on; the log gets it without quotes.
                    warn!(
                        "{} of history entry {} failed: {}",
                        what,
                        entry_id,
                        danywhere_core::panic_log::without_quoted(&e.to_string())
                    );
                    self.host.notices.raise(
                        Notice::new(code, NoticeSource::File)
                            .with_detail(notice_detail(e))
                            .with_origin(danywhere_core::speech_failure::notice_origin(e)),
                    );
                }
                Ok(JobEnd::Finished {
                    post_process_failure,
                    transcribed,
                    profile,
                    ..
                }) => {
                    // Clear first, so the warning about this job survives it.
                    self.host.notices.clear(NoticeSource::File);
                    if let Some(failure) = post_process_failure {
                        self.host.notices.raise(post_process_failure_notice(
                            failure,
                            *transcribed,
                            profile.as_deref(),
                        ));
                    }
                }
                _ => {}
            }
            let idle = {
                let mut jobs = self.lock();
                jobs.running = None;
                self.sync_job_active(&jobs);
                // Told under the lock, as `queue` tells `Queued`: the entry
                // queued again as its job ends is told queued after this,
                // never before, so the window never shows it finished while
                // it waits. The notices went before; what follows (the tray,
                // the model) may tell listeners and stays outside the lock.
                self.tell_status(entry_id, status);
                jobs.is_idle()
            };
            let tm = &self.host.transcription;
            if idle {
                // A dictation under way unloads the model itself when it ends.
                if !self.host.surface.dictation_in_progress() {
                    tm.maybe_unload_immediately("background transcription");
                }
                self.host.surface.refresh_tray();
            }
        }
    }

    fn run_job(&self, entry_id: i64, work: Work, cancelled: &AtomicBool) -> Result<JobEnd> {
        let hm = Arc::clone(&self.host.history);
        let entry = hm
            .entry(entry_id)?
            .ok_or_else(|| anyhow!("History entry {} not found", entry_id))?;
        let prompts = work.prompt_ids.as_deref();
        // DanyWhere: an instruction typed in History runs instead of the
        // entry's spoken one ([`instruction_for`]).
        let typed = work.typed_instruction().is_some();
        // DanyWhere: the job runs with the stored settings, the profile in
        // use (also while a dictation into an application with a profile of
        // its own runs): with its mode "never" nothing goes to a provider.
        let stored = self.stored_settings();
        let profile_mode = stored.post_process_mode;
        if !work.mode.transcribes() {
            // DanyWhere: the version it was asked for, wherever it is by
            // now; no other one goes out in its place.
            let version = match &work.version {
                None => None,
                Some(name) => match name.place_in(&entry.versions) {
                    Ok(place) => Some(place),
                    Err(_) => {
                        info!(
                            "The version to post-process of entry {entry_id} is gone; nothing was sent"
                        );
                        return Ok(JobEnd::VersionGone);
                    }
                },
            };
            // DanyWhere: or with the profile the entry's application has
            // now (`entry_app_profile`); nothing goes out where the profile
            // the menu named is gone.
            let run = match work.app_profile.as_deref() {
                None => None,
                Some(named) => match danywhere_core::entry_app_profile::resolve(
                    &stored,
                    entry.window_context.window_app_id.as_deref(),
                    named,
                    entry
                        .dictation
                        .as_ref()
                        .and_then(|record| record.end.as_ref()),
                    entry.spoken_instruction.is_some(),
                ) {
                    Ok(run) => Some(run),
                    Err(NotRun::ProfileGone) => {
                        warn!(
                            "The profile History named for entry {} is gone; nothing was sent",
                            entry_id
                        );
                        return Ok(JobEnd::Finished {
                            post_process_failure: Some(PostProcessFailure::profile_gone()),
                            transcribed: false,
                            unchanged: false,
                            profile: None,
                        });
                    }
                },
            };
            let mode = run
                .as_ref()
                .map_or(profile_mode, |run| run.settings.post_process_mode);
            let instruction = instruction_for(&entry, None, &work);
            if !job_post_processes(
                mode,
                work.mode,
                entry.post_process_requested,
                instruction.as_deref(),
            ) {
                return Err(anyhow!(
                    "Post-processing is set to \"Never\" in the profile it runs with"
                ));
            }
            return self.post_process_again(
                &*hm,
                &entry,
                &work,
                version,
                cancelled,
                instruction.as_deref(),
                run.as_ref(),
            );
        }

        let tm = Arc::clone(&self.host.transcription);
        let control = Control {
            manager: self,
            entry_id: entry.id,
            cancelled,
            percent: Cell::new(0),
        };
        // DanyWhere: the text, and the spoken instruction from its own audio
        // when the entry has one (F6 ii); the instruction's chunks report no
        // progress, the text's already went to 100 %.
        // DanyWhere: what reached a server of the recording, for a job whose
        // new transcription isn't kept (it failed, was cancelled or heard
        // nothing): History's line "Sent" names the server all the same
        // (`danywhere_core::sent_recording`).
        tm.collect_audio_at_server();
        // DanyWhere: the text pieces its dictation put in with what was
        // spoken stay its own, and go in again with the new transcript, each
        // where its dictation had it.
        let text_pieces = hm.text_pieces(entry.id);
        // DanyWhere: recognized where the end it was dictated through says now.
        let mut with = stored.clone();
        hear_as_its_end(&mut with, &entry);
        let heard = hear_again_in_parts(
            &entry,
            &*hm,
            &text_pieces,
            &mut |samples, part| match part {
                Part::Text => tm.transcribe_in_chunks(samples, &with, &control),
                Part::Instruction => tm.transcribe_in_chunks(samples, &with, &Quiet(&control)),
            },
            &|| cancelled.load(Ordering::Acquire),
        );
        let at_server = tm.audio_at_server();
        let keep_recording = || {
            let at = chrono::Utc::now().timestamp();
            if let Some(request) =
                danywhere_core::sent_recording::request_of(at_server.clone(), at, true)
            {
                if let Err(e) = hm.add_failed_request(entry.id, &request) {
                    warn!(
                        "Couldn't keep where the recording of entry {} went: {e}",
                        entry.id
                    );
                }
            }
        };
        // DanyWhere: an entry left without text names why the server
        // didn't write it; a try that fails names its own reason, the
        // reason of this try, not the one before
        // (`DictationRecord::server_needed`).
        let keep_reason = |e: Option<&anyhow::Error>| {
            if !danywhere_core::history_versions::entry_text(&entry)
                .trim()
                .is_empty()
            {
                return;
            }
            let reason = e
                .and_then(server_needed_in)
                .map(|needed| tm.why_not_written(&needed.model));
            let kept = entry.dictation.as_ref().and_then(|r| r.server_needed);
            if reason != kept {
                if let Err(e) = hm.keep_server_needed(entry.id, reason) {
                    warn!(
                        "Couldn't keep why the server didn't write entry {}: {e}",
                        entry.id
                    );
                }
            }
        };
        let heard = match heard {
            Ok(heard) => heard,
            Err(e) => {
                keep_recording();
                keep_reason(Some(&e));
                return Err(e);
            }
        };
        let Some(HeardAgain {
            mut parts,
            places,
            text:
                Transcription {
                    text,
                    language,
                    mut word_replacements,
                    model_id,
                    takes_vocabulary,
                    server,
                },
            instruction,
        }) = heard
        else {
            keep_recording();
            return Ok(JobEnd::Cancelled);
        };
        // DanyWhere: post-processed with the spoken instruction heard again
        // (else the one the entry keeps), as the dictation was.
        let heard_again = instruction.clone();
        let instruction = instruction_for(&entry, instruction, &work);
        if nothing_to_work_on(&text, instruction.as_deref())
            && text_pieces.heard_nothing_stops(&text, &entry.transcription_text)
        {
            keep_recording();
            keep_reason(None);
            return Err(anyhow!("Recording contains no speech"));
        }
        if cancelled.load(Ordering::Acquire) {
            keep_recording();
            return Ok(JobEnd::Cancelled);
        }
        let wanted = job_wants_post_processing(
            work.mode,
            entry.post_process_requested,
            instruction.as_deref(),
        );
        let post_process = job_post_processes(
            profile_mode,
            work.mode,
            entry.post_process_requested,
            instruction.as_deref(),
        );

        // DanyWhere: the word lists' names as a dictation treats them: the
        // check where the end the entry was dictated through checks them
        // (`word_list_check::checked_again`), else the candidates as
        // post-processing's hint (`word_list_check::Names`); a transcribed
        // file gets neither.
        let checked_as = danywhere_core::word_list_check::settings_again(
            &stored,
            entry.dictation.as_ref(),
            entry.spoken_instruction.is_some(),
        );
        let names = if entry.source_name.is_some() {
            danywhere_core::word_list_check::Names::none()
        } else {
            danywhere_core::word_list_check::Names::of(
                &checked_as,
                &text,
                takes_vocabulary,
                post_process,
                &danywhere_core::word_list_check::ServerSide::of(
                    self.host.post_processing.server_offer(),
                    server.as_ref(),
                ),
            )
        };
        // The check shows as post-processing does, as in a dictation.
        if post_process || names.checks() {
            self.tell_status(entry.id, TranscriptionJobStatus::PostProcessing);
        }
        let mut check_sent = None;
        // DanyWhere: the names it confirms replaced in each part as in the
        // whole, as a dictation does.
        let checked = danywhere_core::word_list_check::settle_waiting_in_parts(
            &*self.host.post_processing,
            &checked_as,
            &names,
            text,
            &mut parts,
            &mut word_replacements,
            &|| cancelled.load(Ordering::Acquire),
            &mut check_sent,
        );
        // DanyWhere: the check's request, which no step keeps
        // (`word_list_check::request_kept`).
        if let Some(request) = check_sent {
            let request = FailedRequest {
                from_history: true,
                ..request
            };
            if let Err(e) = hm.add_failed_request(entry.id, &request) {
                warn!(
                    "Couldn't keep where the word list check of entry {} went: {e}",
                    entry.id
                );
            }
        }
        let Some(text) = checked else {
            // As a cancel during post-processing: the entry stays as it was.
            keep_recording();
            return Ok(JobEnd::Cancelled);
        };
        // DanyWhere: the entries made before it in the same window go along
        // as context when it was dictated with context (`dictation_context`),
        // and the selection an older build kept with it, as the last piece
        // (`dictation_context::redo_query`).
        let with_context = post_process && entry.window_context.context_requested;
        if let [part] = parts.as_mut_slice() {
            part.text = text.clone();
        }
        // DanyWhere: the text with its pieces, each where its dictation had
        // it, where the transcript alone went; History keeps the transcript
        // as what was spoken.
        let joined = text_pieces.text_with_parts(&parts);
        // DanyWhere: with the language the new transcription names.
        let context_query = danywhere_core::dictation_context::redo_query(
            &entry,
            word_replacements.clone(),
            with_context,
        )
        .with_dictation_language(
            language
                .as_ref()
                .and_then(|decision| decision.language.clone()),
        )
        // DanyWhere: and the collected context the entry keeps, which
        // stays with it.
        .with_pieces(if post_process {
            hm.context_pieces(entry.id)
        } else {
            Vec::new()
        })
        // DanyWhere: the parts of its text, each by itself, with the new
        // transcript as what was spoken, in the parts it was heard in.
        .with_text_parts(text_pieces.parts_of(&parts));
        // DanyWhere: with the prompt of the end it took, as dictated.
        let request = if post_process {
            request_instruction_for(
                &entry,
                &work,
                &stored.post_process_prompts,
                &joined,
                instruction.as_deref(),
            )
        } else {
            instruction.clone()
        };
        // DanyWhere: a job cancelled meanwhile, also by its entry's deletion,
        // asks no language model.
        if cancelled.load(Ordering::Acquire) {
            keep_recording();
            return Ok(JobEnd::Cancelled);
        }
        let mut settings = stored.clone();
        ask_as_its_end(&mut settings, &stored, &entry, None);
        let processed = counting_text_pieces(
            self.host.post_processing.post_process(
                &settings,
                &joined,
                post_process,
                &context_query,
                prompts,
                request.as_deref(),
            ),
            text_pieces.pieces.len(),
        );
        let instruction_applied = processed.post_processed_text.is_some()
            && instruction
                .as_deref()
                .is_some_and(|instruction| !instruction.trim().is_empty());
        // DanyWhere: whom a request whose text isn't kept went to
        // (`failed_request`).
        keep_request_without_result(&*hm, entry.id, &processed, cancelled);
        // DanyWhere: and the step that gave no text, as History shows it.
        keep_failed_step(&*hm, entry.id, &processed, cancelled, |step| {
            let stored = self.stored_settings();
            step.in_profile(&stored.profiles, &stored.active_profile_id)
        });
        // Post-processing can take a while; a cancel during it still wins.
        if cancelled.load(Ordering::Acquire) {
            keep_recording();
            return Ok(JobEnd::Cancelled);
        }
        let post_process_failure = processed.post_process_failure.clone();
        let context_entry_ids = processed.context_entry_ids.clone();
        let selection_sent = danywhere_core::dictation_context::kept_selection_went(
            &context_query,
            &processed.pieces_sent,
        );
        // DanyWhere: what became of its context in this post-processing;
        // none was looked for when the job didn't post-process.
        let context_outcome = processed.context_outcome.clone();
        // DanyWhere: the new transcription goes on top; the versions there
        // stay (`history_versions`).
        let new_transcript = text.clone();
        hm.add_transcription(
            entry.id,
            NewTranscription {
                text,
                language,
                post_processed: processed.post_processed_text.map(|text| PostProcessed {
                    text,
                    prompt: processed.post_process_prompt,
                    prompt_name: processed.post_process_prompt_name,
                    spoken_instruction: instruction_applied && !typed,
                    details: self.in_profile_in_use(processed.post_process_details),
                }),
                // DanyWhere: the mark keeps what the job asked for, also
                // where "never" kept it from post-processing.
                post_process_requested: wanted,
                model: model_id,
                spoken_instruction: heard_again,
                // DanyWhere: the entry's spoken one, not one typed.
                instruction_applied: instruction_applied && !typed,
                // DanyWhere: what a DanyWhere server had to do with the
                // new transcription.
                server,
            },
        )?;
        // DanyWhere: its text pieces where they stand in the new transcript.
        if !text_pieces.is_empty() {
            let placed = text_pieces.clone().placed(&places, &parts, &new_transcript);
            if let Err(e) = hm.record_text_pieces(entry.id, &placed) {
                warn!("Failed to store where the entry's text pieces stand: {e}");
            }
        }
        if let Err(e) = hm.record_context(
            entry.id,
            &word_replacements,
            with_context.then_some(context_entry_ids.as_slice()),
        ) {
            warn!("Failed to store the entry's context: {}", e);
        }
        if let Err(e) = hm.record_context_outcome(entry.id, context_outcome.as_ref()) {
            warn!("Failed to store what became of the entry's context: {}", e);
        }
        if selection_sent {
            if let Err(e) = hm.mark_selection_sent(entry.id) {
                warn!("Failed to mark the entry's selection as sent: {}", e);
            }
        }
        Ok(JobEnd::Finished {
            post_process_failure,
            transcribed: true,
            unchanged: false,
            profile: None,
        })
    }

    /// Post-processes `version` of the entry (`None`: the top), with the
    /// prompts of `work` and `instruction`; the result goes on top,
    /// every version stays (`history_versions`). Needs
    /// no recording and no model. When nothing new comes out, the entry
    /// keeps what it had. DanyWhere: with `run`, as a dictation into the
    /// entry's application would be post-processed today
    /// (`entry_app_profile`): that profile's settings and its end with the
    /// dictation's id, which says whether context and the kept pieces go
    /// along and which prompt goes first; else the profile in use.
    #[allow(clippy::too_many_arguments)]
    fn post_process_again(
        &self,
        hm: &dyn JobHistory,
        entry: &HistoryEntry,
        work: &Work,
        version: Option<u32>,
        cancelled: &AtomicBool,
        instruction: Option<&str>,
        run: Option<&AppProfileRun>,
    ) -> Result<JobEnd> {
        let prompts = work.prompt_ids.as_deref();
        let typed = work.typed_instruction().is_some();
        let (transcript, replacements) = post_process_input(entry, version)?;
        let spoken = transcript;
        // DanyWhere: the transcript goes with the text pieces its dictation
        // put in with it; a version made from it has them in already.
        let text_pieces = hm.text_pieces(entry.id);
        let joined = with_text_pieces(entry, version, transcript, &text_pieces);
        let pieces_sent = if takes_text_pieces(entry, version) {
            text_pieces.pieces.len()
        } else {
            0
        };
        let transcript = joined.as_str();
        // DanyWhere: an entry that reworked its selection has no transcript,
        // and reworks it again with a spoken instruction.
        if nothing_to_post_process(entry, transcript, instruction) {
            return Err(anyhow!("The entry has no transcript to post-process"));
        }
        // DanyWhere: the entries made before it in the same window go along
        // as context when it was dictated with context, and its selection.
        // DanyWhere: and the collected context the entry keeps, whatever
        // the collection holds now.
        let requested = entry.window_context.context_requested;
        let with_context = run.map_or(requested, |run| run.with_context(requested));
        let pieces = if run.is_none_or(AppProfileRun::sends_pieces) {
            hm.context_pieces(entry.id)
        } else {
            Vec::new()
        };
        // DanyWhere: the parts of its text, each by itself, where the
        // pieces go in with what was spoken.
        let text_parts = if takes_text_pieces(entry, version) {
            text_pieces.parts_with(spoken)
        } else {
            Vec::new()
        };
        let context_query =
            danywhere_core::dictation_context::redo_query(entry, replacements, with_context)
                .with_pieces(pieces)
                .with_text_parts(text_parts);
        let stored = self.stored_settings();
        let mut settings = run.map_or(&stored, |run| &run.settings).clone();
        let picked = run.map(|run| run.profile_id.as_str());
        ask_as_its_end(&mut settings, &stored, entry, picked);
        // DanyWhere: with the prompt of the end it took, as dictated; with
        // the application's profile, of that end there.
        let recorded = entry
            .dictation
            .as_ref()
            .and_then(|record| record.end.as_ref());
        let request = match run {
            Some(run) => run.request_instruction(
                recorded,
                &settings.post_process_prompts,
                transcript,
                instruction,
            ),
            None => request_instruction_for(
                entry,
                work,
                &settings.post_process_prompts,
                transcript,
                instruction,
            ),
        };
        // DanyWhere: a job cancelled meanwhile, also by its entry's deletion,
        // asks no language model.
        if cancelled.load(Ordering::Acquire) {
            return Ok(JobEnd::Cancelled);
        }
        let processed = counting_text_pieces(
            self.host.post_processing.post_process(
                &settings,
                transcript,
                true,
                &context_query,
                prompts,
                request.as_deref(),
            ),
            pieces_sent,
        );
        // DanyWhere: whom a request whose text isn't kept went to
        // (`failed_request`).
        keep_request_without_result(hm, entry.id, &processed, cancelled);
        // DanyWhere: and the step that gave no text, as History shows it,
        // in the profile it ran in.
        keep_failed_step(hm, entry.id, &processed, cancelled, |step| match run {
            Some(run) => step.in_profile(&run.settings.profiles, &run.profile_id),
            None => {
                let stored = self.stored_settings();
                step.in_profile(&stored.profiles, &stored.active_profile_id)
            }
        });
        if cancelled.load(Ordering::Acquire) {
            return Ok(JobEnd::Cancelled);
        }
        record_what_went_along(
            hm,
            entry,
            with_context,
            &processed.context_entry_ids,
            danywhere_core::dictation_context::kept_selection_went(
                &context_query,
                &processed.pieces_sent,
            ),
            processed.context_outcome.as_ref(),
        );
        // The result goes onto the stack as it is now.
        let (post_process_failure, unchanged) = match processed.post_processed_text {
            Some(text) => {
                let stored = hm.store_post_processing(
                    entry.id,
                    PostProcessTarget::OnTop,
                    PostProcessed {
                        text,
                        prompt: processed.post_process_prompt,
                        prompt_name: processed.post_process_prompt_name,
                        // DanyWhere: the wand with the entry's instruction,
                        // not one typed in History.
                        spoken_instruction: !typed
                            && instruction
                                .is_some_and(|instruction| !instruction.trim().is_empty()),
                        details: self.in_profile_of(processed.post_process_details, run),
                    },
                )?;
                (None, stored.unchanged)
            }
            None => (
                Some(
                    processed
                        .post_process_failure
                        .unwrap_or_else(PostProcessFailure::unknown),
                ),
                false,
            ),
        };
        Ok(JobEnd::Finished {
            post_process_failure,
            transcribed: false,
            unchanged,
            profile: run.map(|run| run.profile_name.clone()),
        })
    }
}

/// DanyWhere: keeps in entry `id`'s failed requests whom History's
/// post-processing `processed` sent its request to where its text isn't
/// kept: it gave none, or the job was `cancelled` while it ran, so that
/// History's line "Sent" names them (`failed_request`). A request that
/// reached nobody is kept too: the entry then says that nothing went.
fn keep_request_without_result(
    hm: &dyn JobHistory,
    id: i64,
    processed: &ProcessedTranscription,
    cancelled: &AtomicBool,
) {
    let request = if cancelled.load(Ordering::Acquire) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| {
                i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
            });
        processed.request_not_kept(now)
    } else {
        processed.failed_request().cloned()
    };
    let Some(request) = request else {
        return;
    };
    let request = FailedRequest {
        from_history: true,
        ..request
    };
    if let Err(e) = hm.add_failed_request(id, &request) {
        warn!("Failed to keep where the failed post-processing of entry {id} went: {e}");
    }
}

/// DanyWhere: keeps History's post-processing `processed` of entry `id`
/// that gave no text as the entry's last failed step (`failed_step`),
/// `in_profile` saying in which profile it ran; a cancelled job keeps none.
fn keep_failed_step(
    hm: &dyn JobHistory,
    id: i64,
    processed: &ProcessedTranscription,
    cancelled: &AtomicBool,
    in_profile: impl FnOnce(
        danywhere_core::failed_step::FailedStep,
    ) -> danywhere_core::failed_step::FailedStep,
) {
    if cancelled.load(Ordering::Acquire) {
        return;
    }
    let Some(step) = processed
        .post_process_failure
        .as_ref()
        .and(processed.post_process_failed_step.clone())
    else {
        return;
    };
    if let Err(e) = hm.keep_failed_step(id, &in_profile(step).from_history()) {
        warn!("Failed to keep the failed post-processing of entry {id}: {e}");
    }
}

/// A cancelled job changes no notices, nor does one whose version is gone.
enum JobEnd {
    /// `transcribed` is false when the job only post-processed;
    /// `unchanged`: its result equals the entry's top version;
    /// `post_process_failure`: why its post-processing failed, if it did;
    /// DanyWhere: `profile`: the name of the profile it post-processed
    /// with where that was the one of the entry's application.
    Finished {
        post_process_failure: Option<PostProcessFailure>,
        transcribed: bool,
        unchanged: bool,
        profile: Option<String>,
    },
    Cancelled,
    /// DanyWhere: the version to post-process is gone; nothing was sent.
    VersionGone,
}

/// The status a job that ran to its end reports: `Unchanged` when its
/// post-processing added nothing, so History can say why no version came.
fn finished_status(unchanged: bool) -> TranscriptionJobStatus {
    if unchanged {
        TranscriptionJobStatus::Unchanged
    } else {
        TranscriptionJobStatus::Finished
    }
}

fn crashed(payload: &(dyn std::any::Any + Send)) -> anyhow::Error {
    anyhow!("Transcription crashed: {}", panic_payload_message(payload))
}

struct Control<'a> {
    manager: &'a TranscriptionJobManager,
    entry_id: i64,
    cancelled: &'a AtomicBool,
    /// The last percent reported; the job starts at 0.
    percent: Cell<u8>,
}

impl ChunkControl for Control<'_> {
    fn proceed(&self) -> bool {
        // Dictation goes first: wait out a recording and its transcription.
        // A chunk started while a stream is open would end that stream.
        loop {
            if self.cancelled.load(Ordering::Acquire) {
                return false;
            }
            if !self.manager.host.surface.dictation_in_progress() {
                return true;
            }
            thread::sleep(DICTATION_POLL);
        }
    }

    fn progress(&self, done: usize, total: usize) {
        // The chunk a cancel caught still finishes; don't report it as running.
        if self.cancelled.load(Ordering::Acquire) {
            return;
        }
        let percent = (done * 100 / total.max(1)).min(100) as u8;
        if self.percent.replace(percent) == percent {
            return;
        }
        self.manager
            .tell_status(self.entry_id, TranscriptionJobStatus::Running { percent });
    }
}

/// DanyWhere: the chunks of a spoken instruction heard again: they wait for
/// dictation and stop on a cancel as the text's do, but report no progress,
/// which the text's run already brought to 100 %.
struct Quiet<'a>(&'a Control<'a>);

impl ChunkControl for Quiet<'_> {
    fn proceed(&self) -> bool {
        self.0.proceed()
    }

    fn progress(&self, _done: usize, _total: usize) {}
}

#[cfg(test)]
mod tests;

/// DanyWhere: the jobs against a History in memory, the core's fake of the
/// port [`JobHistory`].
#[cfg(test)]
mod fake_history_tests;

/// DanyWhere: the jobs without the app (layer rework, step 1e-a): a real
/// History in a folder of its own, a transcription manager over no models,
/// and fakes for the rest.
#[cfg(test)]
mod without_the_app_tests;

/// DanyWhere: the word lists' names when "Transcribe Again" transcribes an
/// entry of a dictation (`word_list_check::Names`).
#[cfg(test)]
mod names_tests;

#[cfg(test)]
mod app_profile_tests;
