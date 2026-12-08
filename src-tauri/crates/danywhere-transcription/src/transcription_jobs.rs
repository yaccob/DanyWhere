//! Background transcriptions (a file, or an entry transcribed or
//! post-processed again), one at a time in chunks that yield to dictation.
//! Progress is kept in memory.

use anyhow::{anyhow, Result};
use log::{error, info, warn};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::cell::Cell;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};

use danywhere_core::surface::Surface;
use std::thread;
use std::time::Duration;

use crate::transcription::{panic_payload_message, ChunkControl, TranscriptionManager};
use danywhere_audio::audio_toolkit::decode_audio_file;
use danywhere_core::dictation_context::{ContextQuery, EntryContextOutcome};
use danywhere_core::events::TranscriptionJobStatus;
use danywhere_core::events::{CoreEvent, EventSink};
use danywhere_core::history_entry::HistoryEntry;
use danywhere_core::history_versions::{
    NewTranscription, PostProcessTarget, PostProcessed, VersionError,
};
use danywhere_core::notice_board::NoticeBoard;
use danywhere_core::notices::{Notice, NoticeCode, NoticeSource};
use danywhere_core::post_process_failure::PostProcessFailure;
use danywhere_core::post_processing::ProcessedTranscription;
use danywhere_core::settings::{AppSettings, PostProcessMode, SettingsFile};
use danywhere_core::transcription_result::Transcription;
use danywhere_storage::history::HistoryManager;
use danywhere_storage::recording::{recording_file_name, save_recording};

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

/// The notice for a post-processing that failed: after a transcription the
/// new transcript is kept as it is, without one the entry is unchanged.
/// DanyWhere: it names the reason (`post_process_failure`).
fn post_process_failure_notice(failure: &PostProcessFailure, transcribed: bool) -> Notice {
    let code = if transcribed {
        NoticeCode::FilePostProcessFailed
    } else {
        NoticeCode::HistoryPostProcessFailed
    };
    failure.notice(code, NoticeSource::File)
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
    /// The spoken instruction, heard again from its own audio; `None` when
    /// the entry has none, or its audio is gone or can't be read (the text
    /// the entry has then stays).
    instruction: Option<String>,
}

/// DanyWhere: hears `entry` again with `transcribe`, as "Transcribe Again"
/// does: its recording, then the audio of its spoken instruction when it
/// has one, with the same model and settings (F6 ii). `None`: cancelled.
fn hear_again(
    entry: &HistoryEntry,
    recordings_dir: &Path,
    transcribe: &mut dyn FnMut(Vec<f32>, Part) -> Result<Option<Transcription>>,
) -> Result<Option<HeardAgain>> {
    let samples = HistoryManager::recording_samples_in(entry, recordings_dir)
        .map_err(|e| anyhow!("Failed to load audio: {}", e))?;
    let instruction_audio = instruction_samples(entry, recordings_dir);
    // DanyWhere: an entry made of a spoken instruction alone (F5 i) has an
    // empty recording; only its instruction is heard.
    let text = if samples.is_empty() {
        if instruction_audio.is_none() {
            return Err(anyhow!("Recording has no audio samples"));
        }
        Transcription {
            text: String::new(),
            language: None,
            word_replacements: Vec::new(),
            model_id: None,
            takes_vocabulary: false,
            cut_short: None,
            server: None,
        }
    } else {
        let Some(text) = transcribe(samples, Part::Text)? else {
            return Ok(None);
        };
        text
    };
    let instruction = match instruction_audio {
        Some(samples) => match transcribe(samples, Part::Instruction)? {
            Some(heard) => Some(heard.text.trim().to_string()),
            None => return Ok(None),
        },
        None => None,
    };
    Ok(Some(HeardAgain { text, instruction }))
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

/// DanyWhere: the query History's wand post-processes `transcript` of
/// `entry` with: its window and its selection (`selected_text`) when it was
/// dictated with context, as the dictation sent them; the selection
/// reworked again when `transcript` is empty and a spoken `instruction`
/// comes (`dictation_context::redo_query`).
fn post_process_again_query(
    entry: &HistoryEntry,
    transcript: &str,
    replacements: Vec<danywhere_core::dictation_context::WordReplacement>,
    instruction: Option<&str>,
) -> danywhere_core::dictation_context::ContextQuery {
    danywhere_core::dictation_context::redo_query(
        entry,
        replacements,
        entry.window_context.context_requested,
        transcript,
        instruction,
    )
}

/// DanyWhere: what History's wand keeps once it post-processed `entry`:
/// the earlier entries that went along as context (`context_entry_ids`),
/// when it was dictated with context, and that its selection left the
/// computer (`selection_sent`), as "Transcribe Again" and the redos keep it;
/// and, dictated with context or not, what became of its context
/// (`context_outcome`: how many went along and from where, or why none).
fn record_what_went_along(
    hm: &HistoryManager,
    entry: &HistoryEntry,
    context_entry_ids: &[i64],
    selection_sent: bool,
    context_outcome: Option<&EntryContextOutcome>,
) {
    if entry.window_context.context_requested {
        if let Err(e) = hm.record_entry_context(
            entry.id,
            None,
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
fn instruction_samples(entry: &HistoryEntry, recordings_dir: &Path) -> Option<Vec<f32>> {
    let file = entry.spoken_instruction_file.as_deref()?;
    if entry.recording_removed {
        return None;
    }
    match danywhere_storage::recording::read_recording_samples(recordings_dir.join(file)) {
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
    /// The version a post-processing starts from; `None`: the top.
    version: Option<u32>,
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
}

impl Work {
    /// A file's first transcription, or an entry's again.
    const TRANSCRIBE: Work = Work {
        mode: ReprocessMode::Transcribe,
        version: None,
        prompt_ids: None,
        use_instruction: true,
        instruction: None,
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

/// DanyWhere: the post-processing a job runs, with History as context. The
/// app's runs `actions::process_transcription_output_with` with its
/// providers (`app_managers`); a test answers by itself (layer rework, step
/// 1e-a). Called on the job thread; it returns once the answer is there.
pub trait JobPostProcessing: Send + Sync {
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
    /// The entries the jobs work on.
    pub history: Arc<HistoryManager>,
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
}

pub struct TranscriptionJobManager {
    host: JobHost,
    jobs: Mutex<Jobs>,
    wake: Condvar,
}

impl TranscriptionJobManager {
    /// Starts the thread that runs the jobs, with what `host` gives them.
    pub fn new(host: JobHost) -> Arc<Self> {
        let manager = Arc::new(Self {
            host,
            jobs: Mutex::new(Jobs::default()),
            wake: Condvar::new(),
        });
        let runner = Arc::clone(&manager);
        thread::Builder::new()
            .name("transcription-jobs".into())
            .spawn(move || runner.run_jobs())
            .expect("Failed to start the transcription job thread");
        manager
    }

    fn lock(&self) -> MutexGuard<'_, Jobs> {
        self.jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Decodes `path` into a recording, then adds it to History and queues
    /// it. The recording exists first, so no entry is ever without audio.
    pub fn transcribe_file(&self, path: PathBuf) -> Result<HistoryEntry> {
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

        let hm = &self.host.history;
        let file_name = recording_file_name(&format!(
            "handy-file-{}",
            chrono::Utc::now().timestamp_millis()
        ));
        let recording = hm.get_audio_file_path(&file_name);
        // Written aside and renamed, so a crash never leaves a partial one.
        let partial = recording.with_file_name(format!("{file_name}.partial"));
        if let Err(e) = save_recording(&partial, &samples)
            .and_then(|()| std::fs::rename(&partial, &recording).map_err(Into::into))
        {
            remove_recording(&partial);
            return Err(e);
        }
        drop(samples);

        let source_name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let entry = match hm.save_file_entry(file_name, source_name) {
            Ok(entry) => entry,
            Err(e) => {
                remove_recording(&recording);
                return Err(e);
            }
        };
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
    pub fn reprocess(&self, entry_id: i64, mode: ReprocessMode, version: Option<u32>) {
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
        version: Option<u32>,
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

    /// Queues the entry's job, unless it already has one. `None` is a file,
    /// transcribed for the first time.
    fn queue(&self, entry_id: i64, work: Option<Work>) {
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
            self.emit(entry_id, TranscriptionJobStatus::Queued);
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
            (was_queued, jobs.is_idle())
        };
        // A running job reports its own end from the job loop; a queued one
        // never reaches it, so it is reported here.
        if was_queued {
            if idle && !self.host.surface.dictation_in_progress() {
                self.host
                    .transcription
                    .maybe_unload_immediately("background transcription");
            }
            self.host.surface.refresh_tray();
            self.emit(entry_id, TranscriptionJobStatus::Finished);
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

    fn emit(&self, entry_id: i64, status: TranscriptionJobStatus) {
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
            self.emit(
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

            let idle = {
                let mut jobs = self.lock();
                jobs.running = None;
                self.sync_job_active(&jobs);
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
            let status = match result {
                Err(e) if !cancelled.load(Ordering::Acquire) => {
                    let (what, code) = if mode.transcribes() {
                        ("Transcription", NoticeCode::FileTranscriptionFailed)
                    } else {
                        ("Post-processing", NoticeCode::HistoryPostProcessFailed)
                    };
                    warn!("{} of history entry {} failed: {}", what, entry_id, e);
                    self.host
                        .notices
                        .raise(Notice::new(code, NoticeSource::File).with_detail(e.to_string()));
                    TranscriptionJobStatus::Failed {
                        error: e.to_string(),
                    }
                }
                Ok(JobEnd::Finished {
                    post_process_failure,
                    transcribed,
                    unchanged,
                }) => {
                    // Clear first, so the warning about this job survives it.
                    self.host.notices.clear(NoticeSource::File);
                    if let Some(failure) = &post_process_failure {
                        self.host
                            .notices
                            .raise(post_process_failure_notice(failure, transcribed));
                    }
                    finished_status(unchanged)
                }
                _ => TranscriptionJobStatus::Finished,
            };
            self.emit(entry_id, status);
        }
    }

    fn run_job(&self, entry_id: i64, work: Work, cancelled: &AtomicBool) -> Result<JobEnd> {
        let hm = Arc::clone(&self.host.history);
        let entry = danywhere_core::runtime::block_on(hm.get_entry_by_id(entry_id))?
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
            let instruction = instruction_for(&entry, None, &work);
            if !job_post_processes(
                profile_mode,
                work.mode,
                entry.post_process_requested,
                instruction.as_deref(),
            ) {
                return Err(anyhow!(
                    "Post-processing is set to \"Never\" in the profile in use"
                ));
            }
            return self.post_process_again(&hm, &entry, &work, cancelled, instruction.as_deref());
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
        let Some(HeardAgain {
            text:
                Transcription {
                    text,
                    language,
                    word_replacements,
                    model_id,
                    server,
                    ..
                },
            instruction,
        }) = hear_again(
            &entry,
            hm.recordings_dir(),
            &mut |samples, part| match part {
                Part::Text => tm.transcribe_in_chunks(samples, &stored, &control),
                Part::Instruction => tm.transcribe_in_chunks(samples, &stored, &Quiet(&control)),
            },
        )?
        else {
            return Ok(JobEnd::Cancelled);
        };
        // DanyWhere: post-processed with the spoken instruction heard again
        // (else the one the entry keeps), as the dictation was.
        let heard_again = instruction.clone();
        let instruction = instruction_for(&entry, instruction, &work);
        if nothing_to_work_on(&text, instruction.as_deref()) {
            return Err(anyhow!("Recording contains no speech"));
        }
        if cancelled.load(Ordering::Acquire) {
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

        if post_process {
            self.emit(entry.id, TranscriptionJobStatus::PostProcessing);
        }
        // DanyWhere: the entries made before it in the same window go along
        // as context when it was dictated with context (`dictation_context`),
        // and the selection it was dictated with (`selected_text`).
        let with_context = post_process && entry.window_context.context_requested;
        // DanyWhere: with the language the new transcription names.
        let context_query = danywhere_core::dictation_context::redo_query(
            &entry,
            word_replacements.clone(),
            with_context,
            &text,
            instruction.as_deref(),
        )
        .with_dictation_language(
            language
                .as_ref()
                .and_then(|decision| decision.language.clone()),
        );
        let processed = self.host.post_processing.post_process(
            &stored,
            &text,
            post_process,
            &context_query,
            prompts,
            instruction.as_deref(),
        );
        let instruction_applied = processed.post_processed_text.is_some()
            && instruction
                .as_deref()
                .is_some_and(|instruction| !instruction.trim().is_empty());
        // Post-processing can take a while; a cancel during it still wins.
        if cancelled.load(Ordering::Acquire) {
            return Ok(JobEnd::Cancelled);
        }
        let post_process_failure = processed.post_process_failure.clone();
        let context_entry_ids = processed.context_entry_ids.clone();
        let selection_sent = processed.selection_sent.is_some();
        // DanyWhere: what became of its context in this post-processing;
        // none was looked for when the job didn't post-process.
        let context_outcome = processed.context_outcome.clone();
        // DanyWhere: the new transcription goes on top; the versions there
        // stay (`history_versions`).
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
        if let Err(e) = hm.record_entry_context(
            entry.id,
            None,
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
        })
    }

    /// Post-processes the version `work` names of the entry (`None`: the
    /// top), with its prompts and `instruction`; the result goes on top,
    /// every version stays (`history_versions`). Needs
    /// no recording and no model. When nothing new comes out, the entry
    /// keeps what it had.
    fn post_process_again(
        &self,
        hm: &HistoryManager,
        entry: &HistoryEntry,
        work: &Work,
        cancelled: &AtomicBool,
        instruction: Option<&str>,
    ) -> Result<JobEnd> {
        let prompts = work.prompt_ids.as_deref();
        let typed = work.typed_instruction().is_some();
        let (transcript, replacements) = post_process_input(entry, work.version)?;
        // DanyWhere: an entry that reworked its selection has no transcript,
        // and reworks it again with a spoken instruction.
        if nothing_to_post_process(entry, transcript, instruction) {
            return Err(anyhow!("The entry has no transcript to post-process"));
        }
        // DanyWhere: the entries made before it in the same window go along
        // as context when it was dictated with context, and its selection.
        let context_query = post_process_again_query(entry, transcript, replacements, instruction);
        let processed = self.host.post_processing.post_process(
            &self.stored_settings(),
            transcript,
            true,
            &context_query,
            prompts,
            instruction,
        );
        if cancelled.load(Ordering::Acquire) {
            return Ok(JobEnd::Cancelled);
        }
        record_what_went_along(
            hm,
            entry,
            &processed.context_entry_ids,
            processed.selection_sent.is_some(),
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
                        details: self.in_profile_in_use(processed.post_process_details),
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
        })
    }
}

/// A cancelled job changes no notices.
enum JobEnd {
    /// `transcribed` is false when the job only post-processed;
    /// `unchanged`: its result equals the entry's top version;
    /// `post_process_failure`: why its post-processing failed, if it did.
    Finished {
        post_process_failure: Option<PostProcessFailure>,
        transcribed: bool,
        unchanged: bool,
    },
    Cancelled,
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

/// Best-effort cleanup; the caller is already reporting the failure.
fn remove_recording(path: &Path) {
    if let Err(e) = std::fs::remove_file(path) {
        if e.kind() != std::io::ErrorKind::NotFound {
            error!("Failed to remove {}: {}", path.display(), e);
        }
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
            .emit(self.entry_id, TranscriptionJobStatus::Running { percent });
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
mod tests {
    use super::*;
    use danywhere_core::history_versions::{
        test_entry, test_version, HistoryVersion, VersionAuthor,
    };
    use ReprocessMode::{PostProcess, Transcribe, TranscribeAndPostProcess};

    fn work(mode: ReprocessMode, version: Option<u32>) -> Option<Work> {
        Some(Work {
            mode,
            version,
            prompt_ids: None,
            use_instruction: true,
            instruction: None,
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

    #[test]
    fn post_processing_again_sends_the_stored_selection_when_it_went_along() {
        let entry = selected_entry("ja Donnerstag passt mir", true);
        let query = post_process_again_query(&entry, "ja Donnerstag passt mir", Vec::new(), None);
        assert!(query.window.is_some());
        let selection = query.selection.expect("the selection");
        assert_eq!(selection.text, "Hättest du Donnerstag Zeit?");
        assert_eq!(
            selection.used,
            danywhere_core::prompt_frame::SelectionUse::Context
        );
        // With an instruction typed in History, still as context.
        let query = post_process_again_query(
            &entry,
            "ja Donnerstag passt mir",
            Vec::new(),
            Some("auf Englisch"),
        );
        assert_eq!(
            query.selection.map(|selection| selection.used),
            Some(danywhere_core::prompt_frame::SelectionUse::Context)
        );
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
        record_what_went_along(&hm, &entry, &[], true, None);
        let sent_at = entry_in(&hm, id)
            .selection
            .and_then(|selection| selection.sent_at)
            .expect("marked sent");
        assert!(sent_at >= before, "{sent_at}");
    }

    #[test]
    fn post_processing_again_that_sent_no_selection_leaves_it_unsent() {
        let (_dir, hm, id) = history_with_unsent_selection();
        record_what_went_along(&hm, &entry_in(&hm, id), &[], false, None);
        let selection = entry_in(&hm, id).selection.expect("the selection");
        assert_eq!(selection.sent_at, None);
    }

    /// DanyWhere: History's wand keeps what became of the context, for an
    /// entry dictated with context and for one dictated without (it says
    /// why none went along).
    #[test]
    fn post_processing_again_keeps_what_became_of_the_context() {
        use danywhere_core::dictation_context::ContextScope;
        let outcome_of =
            |hm: &HistoryManager, id: i64| entry_in(hm, id).window_context.context_outcome;
        let (_dir, hm, id) = history_with_unsent_selection();
        let entry = entry_in(&hm, id);
        assert!(entry.window_context.context_requested);
        let none_earlier = EntryContextOutcome::NoneEarlier {
            scope: ContextScope::Window,
        };
        record_what_went_along(&hm, &entry, &[], false, Some(&none_earlier));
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
        record_what_went_along(&hm, &plain, &[], false, Some(&not_asked));
        assert_eq!(outcome_of(&hm, plain.id), Some(not_asked));
        assert!(!entry_in(&hm, plain.id).window_context.context_requested);

        // A post-processing that looked for no context leaves none.
        record_what_went_along(&hm, &entry, &[], false, None);
        assert_eq!(outcome_of(&hm, id), None);
    }

    #[test]
    fn post_processing_again_without_context_sends_no_selection() {
        let entry = selected_entry("ja Donnerstag passt mir", false);
        let query = post_process_again_query(&entry, "ja Donnerstag passt mir", Vec::new(), None);
        assert_eq!(query.window, None);
        assert_eq!(query.selection, None);
    }

    #[test]
    fn a_reworked_entry_reworks_its_selection_again() {
        let entry = selected_entry("", true);
        // With a spoken instruction there is work to do: the selection.
        assert!(!nothing_to_post_process(
            &entry,
            "",
            Some("mach das höflicher")
        ));
        let query = post_process_again_query(&entry, "", Vec::new(), Some("mach das höflicher"));
        assert_eq!(
            query.selection.map(|selection| selection.used),
            Some(danywhere_core::prompt_frame::SelectionUse::Rework)
        );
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
            post_process_failure_notice(&failure, true).code,
            NoticeCode::FilePostProcessFailed
        );
        assert_eq!(
            post_process_failure_notice(&failure, false).code,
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
            let notice = post_process_failure_notice(&failure, transcribed);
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
            cut_short: None,
            server: None,
        }
    }

    /// An entry whose recording `handy-1.opus` has 16 000 samples, with an
    /// instruction whose audio is `instruction` (its file and samples; no
    /// samples: the file isn't there).
    fn entry_with_audio(dir: &Path, instruction: Option<(&str, usize)>) -> HistoryEntry {
        danywhere_storage::recording::save_opus_file(dir.join("handy-1.opus"), &tone(16_000))
            .unwrap();
        let mut entry = test_entry(vec![HistoryVersion::transcription("old words")]);
        if let Some((file, samples)) = instruction {
            if samples > 0 {
                danywhere_storage::recording::save_opus_file(dir.join(file), &tone(samples))
                    .unwrap();
            }
            entry.spoken_instruction = Some("old instruction".into());
            entry.spoken_instruction_file = Some(file.into());
        }
        entry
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
            instruction_for(&entry, Some("translate it into Polish".into()), &wand(true))
                .as_deref(),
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
}

/// DanyWhere: the jobs without the app (layer rework, step 1e-a): a real
/// History in a folder of its own, a transcription manager over no models,
/// and fakes for the rest.
#[cfg(test)]
mod without_the_app_tests {
    use super::*;
    use crate::transcription::testing::{manager, Fakes};
    use danywhere_core::events::testing::RecordingSink;
    use danywhere_core::notice_board::testing::NoticeCall;
    use danywhere_core::settings::RecordingStorageLimit;
    use danywhere_core::surface::testing::SurfaceCall;
    use std::time::Instant;
    use TranscriptionJobStatus::{Finished, PostProcessing, Queued};

    /// A post-processing that answers `answer` (`None`: it fails) and keeps
    /// the texts it was given.
    struct FakePostProcessing {
        answer: Option<String>,
        given: Mutex<Vec<String>>,
        /// What it says became of the context from earlier dictations.
        context_outcome: Option<EntryContextOutcome>,
    }

    impl FakePostProcessing {
        fn answering(answer: Option<&str>) -> Arc<Self> {
            Self::saying(answer, None)
        }

        /// [`Self::answering`] that says `context_outcome` became of the
        /// context.
        fn saying(answer: Option<&str>, context_outcome: Option<EntryContextOutcome>) -> Arc<Self> {
            Arc::new(Self {
                answer: answer.map(str::to_string),
                given: Mutex::default(),
                context_outcome,
            })
        }
    }

    impl JobPostProcessing for FakePostProcessing {
        fn post_process(
            &self,
            _settings: &AppSettings,
            transcription: &str,
            _post_process: bool,
            _context: &ContextQuery,
            _prompt_ids: Option<&[String]>,
            _spoken_instruction: Option<&str>,
        ) -> ProcessedTranscription {
            self.given.lock().unwrap().push(transcription.to_string());
            ProcessedTranscription {
                final_text: self
                    .answer
                    .clone()
                    .unwrap_or_else(|| transcription.to_string()),
                post_processed_text: self.answer.clone(),
                post_process_prompt: self.answer.as_ref().map(|_| "Fix it.".to_string()),
                post_process_prompt_name: self.answer.as_ref().map(|_| "Fix".to_string()),
                post_process_details: Default::default(),
                post_process_failure: self.answer.is_none().then(PostProcessFailure::unknown),
                post_process_effort_refused_by: None,
                post_process_server_fallback: false,
                context_entry_ids: Vec::new(),
                selection_sent: None,
                context_outcome: self.context_outcome.clone(),
            }
        }
    }

    /// Opens once, for every thread that waits for it or comes later.
    #[derive(Default)]
    struct Latch(Mutex<bool>, Condvar);

    impl Latch {
        fn open(&self) {
            *self.0.lock().unwrap() = true;
            self.1.notify_all();
        }

        /// Waits until it is open, at most `patience`; whether it is.
        fn wait(&self, patience: Duration) -> bool {
            let open = self.0.lock().unwrap();
            let (open, _) = self
                .1
                .wait_timeout_while(open, patience, |open| !*open)
                .unwrap();
            *open
        }
    }

    /// A post-processing that says when it began and answers, as `answers`
    /// does, only once `go` is open.
    struct WaitingPostProcessing {
        answers: Arc<FakePostProcessing>,
        began: Latch,
        go: Arc<Latch>,
    }

    impl JobPostProcessing for WaitingPostProcessing {
        fn post_process(
            &self,
            settings: &AppSettings,
            transcription: &str,
            post_process: bool,
            context: &ContextQuery,
            prompt_ids: Option<&[String]>,
            spoken_instruction: Option<&str>,
        ) -> ProcessedTranscription {
            self.began.open();
            self.go.wait(Duration::from_secs(10));
            self.answers.post_process(
                settings,
                transcription,
                post_process,
                context,
                prompt_ids,
                spoken_instruction,
            )
        }
    }

    /// How long a thread held back before it tells `Queued` gives the job
    /// thread to take the job first.
    const HELD_BACK: Duration = Duration::from_secs(1);

    /// A sink that holds back the thread about to tell that `entry`'s job is
    /// queued, as the system may take any thread off its processor there. It
    /// opens `go`, which lets the job at work end, and passes `Queued` on
    /// only once the job thread told `entry`'s job at work, or after
    /// [`HELD_BACK`].
    struct HoldsQueuedBack {
        events: Arc<RecordingSink>,
        entry: Mutex<Option<i64>>,
        go: Arc<Latch>,
        /// Open once the job thread told a state of `entry`'s job.
        at_work: Latch,
        /// Open once `Queued` went on to `events`.
        told: Latch,
    }

    impl EventSink for HoldsQueuedBack {
        fn send(&self, event: CoreEvent) {
            let held = *self.entry.lock().unwrap();
            let ours = matches!(
                &event,
                CoreEvent::TranscriptionJob { entry_id, .. } if Some(*entry_id) == held
            );
            if !ours {
                self.events.send(event);
            } else if matches!(&event, CoreEvent::TranscriptionJob { status: Queued, .. }) {
                self.go.open();
                self.at_work.wait(HELD_BACK);
                self.events.send(event);
                self.told.open();
            } else {
                self.events.send(event);
                self.at_work.open();
                // The job goes on only once `Queued` is told, so the states
                // come in the same order every time.
                self.told.wait(HELD_BACK);
            }
        }
    }

    /// What [`jobs_without_the_app`] built.
    struct Jobs {
        jobs: Arc<TranscriptionJobManager>,
        history: Arc<HistoryManager>,
        entry_id: i64,
        events: Arc<RecordingSink>,
        fakes: Fakes,
    }

    /// A job manager without the app over a History in `dir` that holds one
    /// dictation, "hello world".
    fn jobs_without_the_app(dir: &Path, post_processing: Arc<FakePostProcessing>) -> Jobs {
        let events = Arc::new(RecordingSink::default());
        jobs_telling(dir, post_processing, events.clone(), events)
    }

    /// [`jobs_without_the_app`] whose job manager tells its states to `sink`,
    /// which passes them on to `events`.
    fn jobs_telling(
        dir: &Path,
        post_processing: Arc<dyn JobPostProcessing>,
        sink: Arc<dyn EventSink>,
        events: Arc<RecordingSink>,
    ) -> Jobs {
        let history = Arc::new(
            HistoryManager::open(
                &dir.join("history"),
                Arc::new(RecordingSink::default()),
                Arc::new(|| RecordingStorageLimit::Unlimited),
            )
            .expect("open history"),
        );
        let entry = history
            .save_entry(
                "a.opus".to_string(),
                "hello world".to_string(),
                false,
                None,
                Default::default(),
            )
            .expect("save");
        let (transcription, fakes) = manager(&dir.join("app"));
        let jobs = TranscriptionJobManager::new(JobHost {
            history: Arc::clone(&history),
            transcription: Arc::new(transcription),
            settings: fakes.settings.clone(),
            events: sink,
            surface: fakes.surface.clone(),
            notices: fakes.notices.clone(),
            post_processing,
        });
        Jobs {
            jobs,
            history,
            entry_id: entry.id,
            events,
            fakes,
        }
    }

    /// The states of `entry_id`'s job told to `events` until it ended (at
    /// most 10 s).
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

    fn top_text(history: &HistoryManager, id: i64) -> String {
        let entry = danywhere_core::runtime::block_on(history.get_entry_by_id(id))
            .expect("read")
            .expect("the entry");
        entry.versions.last().expect("a version").text.clone()
    }

    #[test]
    fn a_post_processing_job_puts_its_text_on_top_without_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let post = FakePostProcessing::answering(Some("Hello, world."));
        let built = jobs_without_the_app(dir.path(), post.clone());

        built
            .jobs
            .reprocess(built.entry_id, ReprocessMode::PostProcess, None);

        assert_eq!(
            states_until_done(&built.events, built.entry_id),
            vec![Queued, PostProcessing, Finished]
        );
        assert_eq!(*post.given.lock().unwrap(), vec!["hello world"]);
        assert_eq!(top_text(&built.history, built.entry_id), "Hello, world.");
        assert_eq!(
            built.fakes.notices.take(),
            vec![NoticeCall::Clear(NoticeSource::File, None)]
        );
        assert!(built
            .fakes
            .surface
            .take()
            .contains(&SurfaceCall::RefreshTray));
    }

    /// DanyWhere: the job keeps with the entry what its post-processing
    /// says became of the context from earlier dictations.
    #[test]
    fn a_post_processing_job_keeps_what_became_of_the_context() {
        let dir = tempfile::tempdir().unwrap();
        let outcome = EntryContextOutcome::NotAsked;
        let post = FakePostProcessing::saying(Some("Hello, world."), Some(outcome.clone()));
        let built = jobs_without_the_app(dir.path(), post);

        built
            .jobs
            .reprocess(built.entry_id, ReprocessMode::PostProcess, None);

        assert_eq!(
            states_until_done(&built.events, built.entry_id),
            vec![Queued, PostProcessing, Finished]
        );
        let entry =
            danywhere_core::runtime::block_on(built.history.get_entry_by_id(built.entry_id))
                .expect("read")
                .expect("the entry");
        assert_eq!(entry.window_context.context_outcome, Some(outcome));
    }

    #[test]
    fn a_failed_post_processing_job_raises_its_notice_without_the_app() {
        let dir = tempfile::tempdir().unwrap();
        let built = jobs_without_the_app(dir.path(), FakePostProcessing::answering(None));

        built
            .jobs
            .reprocess(built.entry_id, ReprocessMode::PostProcess, None);

        assert_eq!(
            states_until_done(&built.events, built.entry_id),
            vec![Queued, PostProcessing, Finished]
        );
        assert_eq!(top_text(&built.history, built.entry_id), "hello world");
        let raised = post_process_failure_notice(&PostProcessFailure::unknown(), false);
        assert_eq!(raised.code, NoticeCode::HistoryPostProcessFailed);
        assert_eq!(
            built.fakes.notices.take(),
            vec![
                NoticeCall::Clear(NoticeSource::File, None),
                NoticeCall::Raise(raised)
            ]
        );
    }

    #[test]
    fn a_job_queued_as_another_ends_is_told_queued_before_it_is_at_work() {
        let dir = tempfile::tempdir().unwrap();
        let go = Arc::new(Latch::default());
        let post = Arc::new(WaitingPostProcessing {
            answers: FakePostProcessing::answering(Some("Hello, world.")),
            began: Latch::default(),
            go: go.clone(),
        });
        let events = Arc::new(RecordingSink::default());
        let sink = Arc::new(HoldsQueuedBack {
            events: events.clone(),
            entry: Mutex::default(),
            go,
            at_work: Latch::default(),
            told: Latch::default(),
        });
        let built = jobs_telling(dir.path(), post.clone(), sink.clone(), events);
        let second = built
            .history
            .save_entry(
                "b.opus".to_string(),
                "good morning".to_string(),
                false,
                None,
                Default::default(),
            )
            .expect("save")
            .id;

        // The job thread is at work on the first job, so it isn't waiting to
        // be woken for the next one.
        built
            .jobs
            .reprocess(built.entry_id, ReprocessMode::PostProcess, None);
        assert!(
            post.began.wait(Duration::from_secs(10)),
            "the first job is at work"
        );

        // The second job comes as the first one ends: the thread that put it
        // into the queue is held back where it tells so, long enough for the
        // job thread to take the job first if `queue` lets it.
        *sink.entry.lock().unwrap() = Some(second);
        built
            .jobs
            .reprocess(second, ReprocessMode::PostProcess, None);

        assert_eq!(
            states_until_done(&built.events, second),
            vec![Queued, PostProcessing, Finished]
        );
    }
}
