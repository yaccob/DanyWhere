//! DanyWhere: redoing a dictation for the profile of the application it is
//! inserted into (user, 2026-11-16).
//!
//! A dictation's profile is chosen when its recording ends, by the
//! application in front then (`app_profiles::choose_at_end`). Its text
//! can still land elsewhere: the user switches applications while it is
//! transcribed, or inserts it later with "Paste Last Transcript" or the
//! "Insert Last Dictation" service. Before such an insert DanyWhere looks up
//! the profile of the application in front again. When it differs, the
//! dictation is redone from the first step whose settings differ:
//!
//! - speech model, languages, word lists, filler words or long-audio
//!   decoding: the recording is transcribed again, then post-processed as the
//!   target profile says;
//! - only post-processing: the transcription is post-processed again;
//! - only the "Append" field: the text stays, the target's "Append" applies.
//!
//! Context and "Append" come from the end shortcut the dictation ended with
//! (`end_keys`); in the target profile the end shortcut with the same id
//! applies ([`end_in`]). Whether it post-processes follows the target's mode,
//! whether an instruction key was pressed during the recording (variant b,
//! 2026-11-26) and the box "Post-process" of that end in the target
//! (2026-12-06; [`post_processes_in`]).
//!
//! Only while choosing the profile by application is on; otherwise
//! everything stays as before. "Copy Last Transcript" has no target, so it
//! keeps the dictation's profile. A dictation the user changed in History
//! (an edit, or more versions than its own post-processing) is not redone:
//! the user's text wins, only its "Append" text follows the target.
//!
//! What a redo stores in History: transcribing again replaces the entry's
//! stack, post-processing again replaces the post-processing the dictation
//! made, or puts a new version on top of a transcription that had none. It
//! is the one place that replaces versions (History's own actions always put
//! their result on top, `history_versions`): it redoes only what the
//! dictation itself made, while the stack is still that, so nothing of the
//! user's goes. The transcript is found by its step, not by its place.

use std::sync::Mutex;

use log::{info, warn};

use crate::dictation_context::{ContextQuery, EntryContextOutcome, WordReplacement};
use crate::end_keys::EndKey;
use crate::history_entry::{HistoryEntry, TranscribedWith};
use crate::history_versions::{HistoryVersion, PostProcessTarget, PostProcessed, VersionAuthor};
use crate::notice_board::NoticeBoard;
use crate::notices::{NoticeCode, NoticeSource};
use crate::post_process_failure::PostProcessFailure;
use crate::post_processing::ProcessedTranscription;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, LLMPrompt};
use crate::surface::Surface;
use crate::transcription_result::Transcription;

/// The first step of a dictation whose settings differ between the profile
/// it was made with and the profile of the application it goes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedoFrom {
    /// Nothing that changes the text or what is appended.
    Nothing,
    /// Only the "Append" field.
    Append,
    /// Post-processing: whether it runs, or with which provider, model,
    /// effort, prompt or context.
    PostProcessing,
    /// The transcription: model, languages, word lists or filler words.
    Transcription,
}

/// `values` in the flat fields of `base`, which holds the global values.
fn applied(base: &AppSettings, values: &ProfileValues) -> AppSettings {
    let mut settings = base.clone();
    values.apply_to(&mut settings);
    settings
}

/// Whether a transcription with `a` can come out other than with `b`, on
/// the global values of `base`: another model, language settings, words the
/// model gets or finds (the active additional list counts, not the others),
/// filler words or the decoding of long audio.
pub fn transcription_differs(base: &AppSettings, a: &ProfileValues, b: &ProfileValues) -> bool {
    let words =
        |values: &ProfileValues| crate::word_lists::merged_vocabulary(&applied(base, values));
    a.selected_model != b.selected_model
        || a.selected_language != b.selected_language
        || a.spoken_languages != b.spoken_languages
        || a.language_detection != b.language_detection
        || a.language_detection_window_secs != b.language_detection_window_secs
        || a.translate_to_english != b.translate_to_english
        || a.chinese_script != b.chinese_script
        || a.filler_word_removal_enabled != b.filler_word_removal_enabled
        || a.custom_filler_words != b.custom_filler_words
        || a.long_form_chunking != b.long_form_chunking
        || words(a) != words(b)
}

/// What a post-processing with `values` sends as its instructions, from
/// the shared `library` (`prompt_library`): the texts of the active prompts,
/// in their order (with their names when several).
fn requested_instructions(library: &[LLMPrompt], values: &ProfileValues) -> String {
    let prompts =
        crate::prompt_library::request_prompts(library, &values.post_process_prompt_order);
    crate::prompt_library::request_instructions(&prompts)
}

/// Whether post-processing with `a` (ending with `a_end`) can come out other
/// than with `b` (ending with `b_end`), both post-processing with the
/// prompts of `library`: another provider or endpoint, the provider's model
/// or effort, other instructions (the texts of the active prompts in their
/// order), or other context. The key and the time limit don't change the
/// text.
fn post_processing_differs(
    library: &[LLMPrompt],
    a: &ProfileValues,
    b: &ProfileValues,
    a_end: &EndKey,
    b_end: &EndKey,
) -> bool {
    let provider = &a.post_process_provider_id;
    let context_limits = |values: &ProfileValues| {
        (
            values.context_age_limit_minutes,
            values.context_max_entries,
            values.context_char_budget,
            values.context_scope,
        )
    };
    let endpoint = |values: &ProfileValues| {
        values
            .post_process_providers
            .iter()
            .find(|candidate| candidate.id == *provider)
            .cloned()
    };
    a.post_process_provider_id != b.post_process_provider_id
        || endpoint(a) != endpoint(b)
        || a.post_process_models.get(provider) != b.post_process_models.get(provider)
        || a.post_process_efforts.get(provider) != b.post_process_efforts.get(provider)
        || requested_instructions(library, a) != requested_instructions(library, b)
        || a_end.send_context != b_end.send_context
        || (a_end.send_context && context_limits(a) != context_limits(b))
}

/// The end a dictation that ended with `made_end` takes in the profile with
/// `target`: the one with the same id (a hold shortcut's by its id, one
/// from before them by the first hold shortcut alike, `end_keys::find_end`),
/// or, where that profile has none, the one it ended with.
pub fn end_in(target: &ProfileValues, made_end: &EndKey) -> EndKey {
    crate::end_keys::find_end(target, &made_end.id).unwrap_or_else(|| made_end.clone())
}

/// The first step to redo when a dictation made with `made_with`, ended
/// with `made_end`, goes into an application whose profile has `target`,
/// where it ends with `target_end` ([`end_in`]). The app redoes through
/// [`redo_from_with_instruction`], which knows the dictation's.
#[cfg(any(test, feature = "test-support"))]
pub fn redo_from(
    base: &AppSettings,
    made_with: &ProfileValues,
    target: &ProfileValues,
    made_end: &EndKey,
    target_end: &EndKey,
) -> RedoFrom {
    redo_from_with_instruction(base, made_with, target, made_end, target_end, false)
}

/// DanyWhere: [`redo_from`] for a dictation during whose recording an
/// instruction key was pressed (`instruction_key`, with or without a spoken
/// instruction): it post-processes in the target as there, by the
/// target's mode (`dictation_snapshot::wants_post_processing`).
pub fn redo_from_with_instruction(
    base: &AppSettings,
    made_with: &ProfileValues,
    target: &ProfileValues,
    made_end: &EndKey,
    target_end: &EndKey,
    instruction_key: bool,
) -> RedoFrom {
    if transcription_differs(base, made_with, target) {
        return RedoFrom::Transcription;
    }
    // As the dictation decided, and as it would decide in the target.
    let made_post_processed = post_processes_in(made_with, instruction_key, made_end);
    let target_post_processes = post_processes_in(target, instruction_key, target_end);
    if made_post_processed != target_post_processes
        || (made_post_processed
            && post_processing_differs(
                &base.post_process_prompts,
                made_with,
                target,
                made_end,
                target_end,
            ))
    {
        return RedoFrom::PostProcessing;
    }
    if made_end.append_text != target_end.append_text {
        return RedoFrom::Append;
    }
    RedoFrom::Nothing
}

/// DanyWhere: whether a dictation post-processes in the profile with
/// `values`, after an instruction key (`instruction_key`) or without one,
/// ending with `end` there, whose box "Post-process" counts
/// (`dictation_snapshot::wants_post_processing`).
pub fn post_processes_in(values: &ProfileValues, instruction_key: bool, end: &EndKey) -> bool {
    crate::dictation_snapshot::wants_post_processing(values, instruction_key, end.post_processes)
}

/// DanyWhere: whether an instruction key was pressed during the recording
/// of `entry`: it has a spoken instruction, or `made`, what its dictation
/// remembered, says so (remote control's post-processing toggle has none).
fn instruction_key_of(entry: &HistoryEntry, made: Option<&MadeWith>) -> bool {
    entry.spoken_instruction.is_some() || made.is_some_and(|made| made.instruction_key)
}

/// DanyWhere: the spoken instruction a redo of `entry` takes along: it
/// belongs to the dictation, not to its profile.
fn instruction_of(entry: &HistoryEntry) -> Option<&str> {
    entry.spoken_instruction.as_deref()
}

/// DanyWhere: the query a redo post-processes `transcription` of `entry`
/// with: its window and its selection when `with_context` (the target's
/// end sends context), the selection reworked again when nothing was
/// transcribed and the entry has a spoken instruction
/// (`dictation_context::redo_query`).
fn redo_query(
    entry: &HistoryEntry,
    transcription: &str,
    replacements: Vec<WordReplacement>,
    with_context: bool,
) -> ContextQuery {
    crate::dictation_context::redo_query(
        entry,
        replacements,
        with_context,
        transcription,
        instruction_of(entry),
    )
}

/// The values of profile `id`, or of the defaults (`profiles::values_of`).
pub fn values_of(settings: &AppSettings, id: &str) -> Option<ProfileValues> {
    crate::profiles::values_of(settings, id)
}

/// The profile a text inserted into `frontmost` now gets, with its values.
/// `None` while choosing the profile by application is off or does nothing
/// (no application assigned), or the application is unknown: then nothing
/// is redone, as before.
pub fn target_for(
    settings: &AppSettings,
    frontmost: Option<&str>,
) -> Option<(String, ProfileValues)> {
    if !crate::app_profiles::chooses_by_app(settings) {
        return None;
    }
    let id = crate::app_profiles::profile_for_dictation(
        &settings.profiles,
        &settings.active_profile_id,
        true,
        Some(frontmost?),
    );
    Some((id.to_string(), values_of(settings, id)?))
}

/// The entry's transcript, found by its step; the entry's text once the user
/// deleted every transcription.
fn transcript_text(entry: &HistoryEntry) -> &str {
    crate::history_versions::transcript(&entry.versions).map_or_else(
        || crate::history_versions::entry_text(entry),
        |version| version.text.as_str(),
    )
}

/// Whether the entry's versions are still those its dictation made: the
/// transcription alone, or with one post-processing on it, as the speech
/// model and the AI left them and in that order.
pub fn redoable(versions: &[HistoryVersion]) -> bool {
    let as_made = |version: &HistoryVersion, by: VersionAuthor| {
        version.made_by(by) && !version.edited_by_user()
    };
    match versions {
        [transcription] => as_made(transcription, VersionAuthor::Transcription),
        [transcription, top] => {
            as_made(transcription, VersionAuthor::Transcription) && as_made(top, VersionAuthor::Ai)
        }
        _ => false,
    }
}

/// What redoing an entry does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RedoPlan {
    /// Insert the entry's text as it is.
    Keep,
    /// Insert its transcription as it is: the target doesn't post-process,
    /// the dictation did. History keeps the dictation's post-processing.
    UseTranscription,
    /// Post-process the transcription again; the result goes as the target
    /// says.
    PostProcess(PostProcessTarget),
    /// Transcribe the recording again, then post-process as the target
    /// profile says.
    Transcribe,
}

/// The plan for `entry` when `from` is the first step to redo and the
/// target profile post-processes (`target_post_processes`). An entry
/// without its recording is post-processed again at most.
pub fn plan(from: RedoFrom, entry: &HistoryEntry, target_post_processes: bool) -> RedoPlan {
    match from {
        RedoFrom::Nothing | RedoFrom::Append => return RedoPlan::Keep,
        _ if !redoable(&entry.versions) => return RedoPlan::Keep,
        RedoFrom::Transcription if !entry.recording_removed && entry.source_name.is_none() => {
            return RedoPlan::Transcribe
        }
        RedoFrom::Transcription | RedoFrom::PostProcessing => {}
    }
    let post_processed = entry.versions.len() == 2;
    match (target_post_processes, post_processed) {
        (true, true) => RedoPlan::PostProcess(PostProcessTarget::InPlaceOfAiTop),
        (true, false) => RedoPlan::PostProcess(PostProcessTarget::OnTop),
        (false, true) => RedoPlan::UseTranscription,
        (false, false) => RedoPlan::Keep,
    }
}

/// What the last dictation was made with, for redoing it when it is
/// inserted elsewhere.
#[derive(Debug, Clone, PartialEq)]
pub struct MadeWith {
    pub entry_id: i64,
    pub profile_id: String,
    pub values: ProfileValues,
    /// The end shortcut it ended with (`end_keys`).
    pub end: EndKey,
    /// Whether an instruction key was pressed during its recording.
    pub instruction_key: bool,
}

/// The last dictation. Only that one is inserted again ("Paste Last
/// Transcript" and the service take the latest entry); after a restart it
/// is unknown, and an insert takes the target's "Append" text only. The
/// app's dictation state owns one (`dictation_state::DictationState`);
/// tests make their own.
#[derive(Default)]
pub struct LastDictation(Mutex<Option<MadeWith>>);

impl LastDictation {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<MadeWith>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Remembers what a dictation (or its redo) was made with.
    pub fn remember(&self, made: MadeWith) {
        *self.lock() = Some(made);
    }

    /// What entry `entry_id` was made with, when it is the last dictation.
    pub fn made_with(&self, entry_id: i64) -> Option<MadeWith> {
        self.lock()
            .as_ref()
            .filter(|made| made.entry_id == entry_id)
            .cloned()
    }
}

/// What a redo shows while it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Working {
    Transcribing,
    PostProcessing,
}

/// The result of looking at an insert again.
#[derive(Debug, Clone, PartialEq)]
pub struct ForInsert {
    /// The redone text; `None`: insert the text as it was.
    pub text: Option<String>,
    /// The target profile's values.
    pub values: ProfileValues,
    /// The end shortcut it takes there, for its "Append" text.
    pub end: EndKey,
    /// A redone post-processing failed, and why; the text is the
    /// transcription.
    pub post_process_failure: Option<PostProcessFailure>,
}

/// DanyWhere: what a redo needs from the app (layer rework, strand W6): the
/// stored settings, the application in front, the overlay and the tray,
/// the notices, the last dictation, post-processing, History and the speech
/// model. Each method does one thing the redo did inline before, so the
/// decisions stay here. The app's side is `app_redo::AppRedo`; tests put
/// [`testing::FakeRedo`] in its place.
pub trait RedoPorts {
    /// The settings as stored now.
    fn stored_settings(&self) -> AppSettings;
    /// The application in front (`app_profiles::FrontmostApp`).
    fn frontmost(&self) -> &dyn crate::app_profiles::FrontmostApp;
    /// The settings whose look the overlay's pills keep: those of a
    /// dictation in progress, else `stored` (`app_profiles::CurrentDictation`).
    fn dictation_look(&self, stored: &AppSettings) -> AppSettings;
    /// The overlay and the tray.
    fn surface(&self) -> &dyn Surface;
    /// The notices.
    fn notices(&self) -> &dyn NoticeBoard;
    /// What entry `entry_id` was made with, when it is the last dictation
    /// ([`made_with`]).
    fn made_with(&self, entry_id: i64) -> Option<MadeWith>;
    /// Remembers what a redo made ([`remember`]).
    fn remember(&self, made: MadeWith);
    /// `transcription` post-processed with `settings` when `post_process`
    /// asks for it, with the context of `query` and the spoken
    /// `instruction` (`actions::process_transcription_output_with`), waited
    /// for.
    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        query: &ContextQuery,
        instruction: Option<&str>,
    ) -> ProcessedTranscription;
    /// Stores a post-processing of entry `entry_id` where `target` says
    /// (`HistoryManager::store_post_processing`).
    fn store_post_processing(
        &self,
        entry_id: i64,
        target: PostProcessTarget,
        result: PostProcessed,
    ) -> anyhow::Result<()>;
    /// Stores the entry's word replacements and, when asked for
    /// (`context_entry_ids`), the entries sent along as context; its window
    /// stays (`HistoryManager::record_entry_context`).
    fn record_entry_context(
        &self,
        entry_id: i64,
        word_replacements: &[WordReplacement],
        context_entry_ids: Option<&[i64]>,
    ) -> anyhow::Result<()>;
    /// DanyWhere: stores what became of the entry's context in this
    /// post-processing: how many earlier dictations went along and from
    /// where, or why none did; `None`: no context was looked for
    /// (`HistoryManager::record_context_outcome`).
    fn record_context_outcome(
        &self,
        entry_id: i64,
        outcome: Option<&EntryContextOutcome>,
    ) -> anyhow::Result<()>;
    /// Marks the entry's selection as sent
    /// (`HistoryManager::mark_selection_sent`).
    fn mark_selection_sent(&self, entry_id: i64) -> anyhow::Result<()>;
    /// The entry's recording (`HistoryManager::recording_samples_in`).
    fn recording_samples(&self, entry: &HistoryEntry) -> anyhow::Result<Vec<f32>>;
    /// Transcribes `samples` with `settings`, after loading their model once
    /// the current work is done
    /// (`TranscriptionManager::load_wanted_model_after_current`,
    /// `transcribe_batch`).
    fn transcribe(
        &self,
        samples: Vec<f32>,
        settings: &AppSettings,
    ) -> anyhow::Result<Transcription>;
    /// Replaces the entry's stack with a new transcription and its
    /// post-processing, if any (`HistoryManager::update_transcription`).
    fn update_transcription(
        &self,
        entry_id: i64,
        transcription: String,
        post_processed: Option<String>,
        prompt: Option<String>,
        made_with: TranscribedWith,
        post_process_requested: bool,
    ) -> anyhow::Result<()>;
}

/// Where a redo goes: the target profile, its values, the end it takes
/// there, and whether an instruction key was pressed during the
/// dictation's recording.
struct RedoTarget<'a> {
    id: &'a str,
    values: &'a ProfileValues,
    end: &'a EndKey,
    instruction_key: bool,
}

/// Looks at inserting `entry` into the application in front now: redoes it
/// for that application's profile when needed (`show` tells the overlay
/// what runs; its pills keep the look of `look`, the settings of the
/// dictation they show or of the one in progress). `None` while choosing
/// by application is off or the application is unknown: insert as before.
pub fn for_insert(
    ports: &dyn RedoPorts,
    entry: &HistoryEntry,
    look: &AppSettings,
    show: &dyn Fn(Working),
) -> Option<ForInsert> {
    let settings = ports.stored_settings();
    let frontmost = crate::app_profiles::frontmost_if_choosing(&settings, ports.frontmost());
    let (target_id, target_values) = target_for(&settings, frontmost.as_deref())?;
    let Some(made) = ports.made_with(entry.id) else {
        return Some(ForInsert {
            text: None,
            end: crate::end_keys::fallback_end(&target_values),
            values: target_values,
            post_process_failure: None,
        });
    };
    let target_end = end_in(&target_values, &made.end);
    // DanyWhere: after an instruction key a dictation post-processes
    // wherever it goes, with its spoken instruction, unless the target never
    // post-processes.
    let instruction_key = instruction_key_of(entry, Some(&made));
    let from = redo_from_with_instruction(
        &settings,
        &made.values,
        &target_values,
        &made.end,
        &target_end,
        instruction_key,
    );
    let target_post_processes = post_processes_in(&target_values, instruction_key, &target_end);
    let plan = plan(from, entry, target_post_processes);
    if plan != RedoPlan::Keep {
        info!(
            "Inserting into {} (profile {target_id}), made with profile {}: {from:?} differs, {plan:?}",
            frontmost.as_deref().unwrap_or("?"),
            made.profile_id
        );
        ports.surface().set_dictation_profile(
            look,
            crate::app_profiles::dictation_overlay_profile(
                &settings,
                &target_id,
                &crate::profiles::default_profile_name(&settings),
            ),
        );
    }
    let target = RedoTarget {
        id: &target_id,
        values: &target_values,
        end: &target_end,
        instruction_key,
    };
    let (text, post_process_failure) = run(ports, entry, &target, plan, show);
    Some(ForInsert {
        text,
        values: target_values,
        end: target_end,
        post_process_failure,
    })
}

/// [`for_insert`] for an insert outside a dictation ("Paste Last
/// Transcript", the "Insert Last Dictation" service): the overlay shows a
/// redo while it runs and goes away after it, unless a dictation started
/// meanwhile; a failed post-processing raises its notice instead.
pub fn for_insert_outside_dictation(
    ports: &dyn RedoPorts,
    entry: &HistoryEntry,
) -> Option<ForInsert> {
    let shown = std::cell::Cell::new(false);
    let show = |working: Working| {
        shown.set(true);
        match working {
            Working::Transcribing => ports.surface().show_transcribing_overlay(),
            Working::PostProcessing => ports.surface().show_processing_overlay(),
        }
    };
    // The pills keep the look of a dictation in progress, if any.
    let look = ports.dictation_look(&ports.stored_settings());
    let insert = for_insert(ports, entry, &look, &show)?;
    let dictating = ports.surface().dictation_in_progress();
    if let Some(failure) = &insert.post_process_failure {
        // DanyWhere: naming why (`post_process_failure`).
        let notice = failure.notice(NoticeCode::PostProcessFailed, NoticeSource::Dictation);
        if dictating {
            ports.notices().raise_without_overlay(notice);
        } else {
            ports.notices().raise(notice);
        }
    } else if shown.get() && !dictating {
        ports.surface().hide_overlay();
    }
    Some(insert)
}

/// Carries out `plan` for `entry` with the target profile's values (over
/// the stored settings, read when it runs); returns the new text, if any,
/// and why its post-processing failed, if it did.
fn run(
    ports: &dyn RedoPorts,
    entry: &HistoryEntry,
    target: &RedoTarget<'_>,
    plan: RedoPlan,
    show: &dyn Fn(Working),
) -> (Option<String>, Option<PostProcessFailure>) {
    // The settings the redo runs with: the target profile's values over the
    // stored ones.
    let target_settings =
        || crate::app_profiles::with_values(&ports.stored_settings(), Some(target.values));
    let redone = || MadeWith {
        entry_id: entry.id,
        profile_id: target.id.to_string(),
        values: target.values.clone(),
        end: target.end.clone(),
        instruction_key: target.instruction_key,
    };
    match plan {
        RedoPlan::Keep => (None, None),
        RedoPlan::UseTranscription => (Some(transcript_text(entry).to_string()), None),
        RedoPlan::PostProcess(where_to) => {
            show(Working::PostProcessing);
            let transcription = transcript_text(entry);
            match post_process_again(
                ports,
                &target_settings(),
                entry,
                transcription,
                where_to,
                target.end.send_context,
                target.id,
            ) {
                Ok(text) => {
                    ports.remember(redone());
                    (Some(text), None)
                }
                Err(failure) => {
                    warn!(
                        "Post-processing entry {} for profile {} failed: {:?}",
                        entry.id, target.id, failure.reason
                    );
                    (Some(transcription.to_string()), Some(failure))
                }
            }
        }
        RedoPlan::Transcribe => {
            show(Working::Transcribing);
            let (post_process, with_context) = post_processing_after_transcribing_again(
                target.values,
                target.instruction_key,
                target.end,
            );
            match transcribe_again(
                ports,
                &target_settings(),
                entry,
                post_process,
                with_context,
                show,
            ) {
                Ok((text, failure)) => {
                    ports.remember(redone());
                    (Some(text), failure)
                }
                Err(e) => {
                    warn!(
                        "Transcribing entry {} for profile {} failed: {e}",
                        entry.id, target.id
                    );
                    (None, None)
                }
            }
        }
    }
}

/// DanyWhere: whether a redo that transcribes a dictation again for the
/// profile with `target`, where it ends with `target_end`, post-processes
/// the new transcript: as the dictation decides there
/// ([`post_processes_in`], with `instruction_key`, whether an instruction
/// key was pressed during its recording), so never in a profile set to
/// "never", spoken instruction or not; and whether earlier dictations go
/// along as context (only then, and as the end says).
fn post_processing_after_transcribing_again(
    target: &ProfileValues,
    instruction_key: bool,
    target_end: &EndKey,
) -> (bool, bool) {
    let post_process = post_processes_in(target, instruction_key, target_end);
    (post_process, post_process && target_end.send_context)
}

/// Post-processes `transcription` with `settings`, those of the profile
/// `profile_id`, with earlier dictations as context if `with_context` (the
/// end shortcut's), and stores the result as `where_to` says. Errors with
/// the reason when no text came out; a result that can't be stored fails
/// for no known reason.
fn post_process_again(
    ports: &dyn RedoPorts,
    settings: &AppSettings,
    entry: &HistoryEntry,
    transcription: &str,
    where_to: PostProcessTarget,
    with_context: bool,
    profile_id: &str,
) -> Result<String, PostProcessFailure> {
    // The word list's hint goes along with the transcription it was made in.
    // DanyWhere: and the selection, as the target's end says.
    let query = redo_query(
        entry,
        transcription,
        entry.window_context.word_replacements.clone(),
        with_context,
    );
    // DanyWhere: the dictation's spoken instruction goes along.
    let instruction = instruction_of(entry);
    let processed = ports.post_process(settings, transcription, true, &query, instruction);
    let Some(text) = processed.post_processed_text else {
        return Err(processed
            .post_process_failure
            .unwrap_or_else(PostProcessFailure::unknown));
    };
    ports
        .store_post_processing(
            entry.id,
            where_to,
            PostProcessed {
                text: text.clone(),
                prompt: processed.post_process_prompt,
                prompt_name: processed.post_process_prompt_name,
                spoken_instruction: instruction.is_some_and(|text| !text.trim().is_empty()),
                details: processed
                    .post_process_details
                    .in_profile(&ports.stored_settings().profiles, profile_id),
            },
        )
        .map_err(|e| {
            warn!(
                "Failed to store the post-processing of entry {}: {e}",
                entry.id
            );
            PostProcessFailure::unknown()
        })?;
    if with_context {
        if let Err(e) = ports.record_entry_context(
            entry.id,
            &entry.window_context.word_replacements,
            Some(&processed.context_entry_ids),
        ) {
            warn!("Failed to store the entry's context: {e}");
        }
    }
    // DanyWhere: what became of its context, with or without context asked
    // for: History says why none went along, too.
    if let Err(e) = ports.record_context_outcome(entry.id, processed.context_outcome.as_ref()) {
        warn!("Failed to store what became of the entry's context: {e}");
    }
    if processed.selection_sent.is_some() {
        if let Err(e) = ports.mark_selection_sent(entry.id) {
            warn!("Failed to mark the entry's selection as sent: {e}");
        }
    }
    Ok(text)
}

/// Transcribes the entry's recording again with `settings`, the target
/// profile's (loading its model), post-processes the result if
/// `post_process` (with context if `with_context`), and stores both as
/// "Transcribe Again" does. Returns the text and why the post-processing
/// failed, if it did.
fn transcribe_again(
    ports: &dyn RedoPorts,
    settings: &AppSettings,
    entry: &HistoryEntry,
    post_process: bool,
    with_context: bool,
    show: &dyn Fn(Working),
) -> anyhow::Result<(String, Option<PostProcessFailure>)> {
    let samples = ports.recording_samples(entry)?;
    if samples.is_empty() {
        anyhow::bail!("the recording has no audio");
    }
    let transcription = ports.transcribe(samples, settings)?;
    if transcription.text.trim().is_empty() {
        anyhow::bail!("the recording contains no speech for this profile");
    }
    if post_process {
        show(Working::PostProcessing);
    }
    // DanyWhere: with the language the new transcription names.
    let query = redo_query(
        entry,
        &transcription.text,
        transcription.word_replacements.clone(),
        with_context,
    )
    .with_dictation_language(
        transcription
            .language
            .as_ref()
            .and_then(|decision| decision.language.clone()),
    );
    // DanyWhere: the dictation's spoken instruction goes along.
    let processed = ports.post_process(
        settings,
        &transcription.text,
        post_process,
        &query,
        instruction_of(entry),
    );
    ports.update_transcription(
        entry.id,
        transcription.text,
        processed.post_processed_text,
        processed.post_process_prompt,
        TranscribedWith {
            language: transcription.language,
            model: transcription.model_id,
            server: transcription.server,
        },
        post_process,
    )?;
    if let Err(e) = ports.record_entry_context(
        entry.id,
        &transcription.word_replacements,
        with_context.then_some(processed.context_entry_ids.as_slice()),
    ) {
        warn!("Failed to store the entry's context: {e}");
    }
    // DanyWhere: and what became of its context in this post-processing;
    // none was looked for when it didn't post-process.
    if let Err(e) = ports.record_context_outcome(entry.id, processed.context_outcome.as_ref()) {
        warn!("Failed to store what became of the entry's context: {e}");
    }
    if processed.selection_sent.is_some() {
        if let Err(e) = ports.mark_selection_sent(entry.id) {
            warn!("Failed to mark the entry's selection as sent: {e}");
        }
    }
    Ok((processed.final_text, processed.post_process_failure))
}

/// A [`RedoPorts`] for tests.
#[cfg(any(test, feature = "test-support"))]
pub mod testing;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_versions::{test_entry, test_version};
    use crate::profiles::{ensure_profiles, DEFAULT_PROFILE_ID};
    use crate::settings::LLMPrompt;
    use crate::word_lists::WordList;

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    fn order_entry(id: &str, active: bool) -> crate::prompt_library::PromptOrderEntry {
        crate::prompt_library::PromptOrderEntry::new(id, active)
    }

    /// "formal" instead of "clean".
    fn formal(t: &mut ProfileValues) {
        t.post_process_prompt_order =
            vec![order_entry("formal", true), order_entry("clean", false)];
    }

    /// The default profile (active) and "mail", a copy of it assigned to
    /// Mail; tests change mail's values.
    fn settings_with_mail() -> AppSettings {
        let mut settings = AppSettings {
            selected_model: "parakeet".to_string(),
            post_process_mode: crate::settings::PostProcessMode::WithInstructionKey,
            post_process_provider_id: "anthropic".to_string(),
            post_process_prompts: vec![
                LLMPrompt {
                    id: "clean".to_string(),
                    name: "Clean".to_string(),
                    prompt: "Clean it up.".to_string(),
                },
                LLMPrompt {
                    id: "formal".to_string(),
                    name: "Formal".to_string(),
                    prompt: "Make it formal.".to_string(),
                },
            ],
            post_process_prompt_order: vec![
                order_entry("clean", true),
                order_entry("formal", false),
            ],
            word_lists: vec![
                WordList {
                    id: "names".to_string(),
                    name: "Names".to_string(),
                    words: strings(&["Sayuri"]),
                },
                WordList {
                    id: "places".to_string(),
                    name: "Places".to_string(),
                    words: strings(&["Grüningen"]),
                },
            ],
            active_word_list_id: Some("names".to_string()),
            end_keys: crate::end_keys::builtin(" ", false),
            ..Default::default()
        };
        settings
            .post_process_models
            .insert("anthropic".to_string(), "claude-haiku".to_string());
        ensure_profiles(&mut settings);
        let mut mail = crate::profiles::profile_for_test(&settings, "mail", "Mail", |_| {});
        mail.apps = strings(&["com.apple.mail"]);
        settings.profiles.push(mail);
        settings
    }

    fn default_values(settings: &AppSettings) -> ProfileValues {
        ProfileValues::from_settings(settings)
    }

    /// The end a dictation ended with, appending a space: the second
    /// built-in one (`second`) or the first.
    fn end_with(second: bool) -> EndKey {
        crate::end_keys::builtin(" ", false)[usize::from(second)].clone()
    }

    fn redo(change: impl FnOnce(&mut ProfileValues), requested: bool) -> RedoFrom {
        redo_all(|_| {}, change, |_| {}, requested)
    }

    /// [`redo`] where the end shortcut of the same id differs in the target
    /// as `change_end` says.
    fn redo_ending(
        change: impl FnOnce(&mut ProfileValues),
        change_end: impl FnOnce(&mut EndKey),
        requested: bool,
    ) -> RedoFrom {
        redo_all(|_| {}, change, change_end, requested)
    }

    /// [`redo`] on settings changed by `library` first, e.g. their prompts.
    fn redo_on(
        library: impl FnOnce(&mut AppSettings),
        change: impl FnOnce(&mut ProfileValues),
        requested: bool,
    ) -> RedoFrom {
        redo_all(library, change, |_| {}, requested)
    }

    /// [`redo`] with all three changes; `requested`: an instruction key was
    /// pressed during the dictation, which then post-processed.
    fn redo_all(
        library: impl FnOnce(&mut AppSettings),
        change: impl FnOnce(&mut ProfileValues),
        change_end: impl FnOnce(&mut EndKey),
        requested: bool,
    ) -> RedoFrom {
        let mut settings = settings_with_mail();
        library(&mut settings);
        let made = default_values(&settings);
        let mut target = made.clone();
        change(&mut target);
        let made_end = end_with(requested);
        let mut target_end = made_end.clone();
        change_end(&mut target_end);
        redo_from_with_instruction(&settings, &made, &target, &made_end, &target_end, requested)
    }

    // DanyWhere (strand Z1): a dictation with a spoken instruction.

    /// Variant b (user, 2026-11-26): the profile's mode decides, with the
    /// instruction key of the dictation; the end and the old switch don't.
    #[test]
    fn whether_a_redo_post_processes_follows_the_profiles_mode() {
        use crate::settings::PostProcessMode::*;
        let settings = settings_with_mail();
        let mut values = default_values(&settings);
        for (mode, without, with) in [
            (Never, false, false),
            (WithInstructionKey, false, true),
            (Always, true, true),
        ] {
            values.post_process_mode = mode;
            assert_eq!(
                post_processes_in(&values, false, &EndKey::default()),
                without,
                "{mode:?}"
            );
            assert_eq!(
                post_processes_in(&values, true, &EndKey::default()),
                with,
                "{mode:?}"
            );
        }
    }

    /// The box "Post-process" (user, 2026-12-06, question 1 (a) of sidecar
    /// qa 2026-12-06_0545): a redo takes the box of the end the dictation
    /// ended with, as that end is in the target profile.
    #[test]
    fn a_redo_takes_the_box_of_the_end_in_the_target() {
        let settings = settings_with_mail();
        let made = default_values(&settings);
        let target = made.clone();
        let made_end = end_with(false);
        let boxed = EndKey {
            post_processes: true,
            ..made_end.clone()
        };
        assert!(post_processes_in(&made, false, &boxed));
        assert!(!post_processes_in(&made, false, &made_end));
        assert_eq!(
            redo_from_with_instruction(&settings, &made, &target, &made_end, &boxed, false),
            RedoFrom::PostProcessing,
            "the end has the box in the target only"
        );
        assert_eq!(
            redo_from_with_instruction(&settings, &made, &target, &boxed, &made_end, false),
            RedoFrom::PostProcessing,
            "the end had the box where it was dictated only"
        );
        assert_eq!(
            redo_from_with_instruction(&settings, &made, &target, &boxed, &boxed, false),
            RedoFrom::Nothing
        );
    }

    #[test]
    fn a_redo_into_a_profile_that_never_post_processes_undoes_it() {
        use crate::settings::PostProcessMode::*;
        let settings = settings_with_mail();
        let mut made = default_values(&settings);
        made.post_process_mode = WithInstructionKey;
        let mut target = made.clone();
        target.post_process_mode = Never;
        let end = end_with(false);
        assert_eq!(
            redo_from_with_instruction(&settings, &made, &target, &end, &end, true),
            RedoFrom::PostProcessing
        );
        assert_eq!(
            redo_from_with_instruction(&settings, &made, &target, &end, &end, false),
            RedoFrom::Nothing,
            "without the instruction key neither post-processes"
        );
    }

    #[test]
    fn a_dictation_with_an_instruction_post_processes_again_whatever_its_end_says() {
        let settings = settings_with_mail();
        let made = default_values(&settings);
        let mut target = made.clone();
        formal(&mut target);
        let end = end_with(false);
        assert_eq!(
            redo_from(&settings, &made, &target, &end, &end),
            RedoFrom::Nothing
        );
        assert_eq!(
            redo_from_with_instruction(&settings, &made, &target, &end, &end, true),
            RedoFrom::PostProcessing
        );
        assert_eq!(
            redo_from_with_instruction(&settings, &made, &made.clone(), &end, &end, true),
            RedoFrom::Nothing,
            "the same profile redoes nothing"
        );
    }

    // DanyWhere (strand W6): a redo runs through its ports, without the app.

    /// Settings with "mail" assigned to Mail and choosing by application on;
    /// `change` changes mail's values.
    fn choosing_mail(change: impl FnOnce(&mut ProfileValues)) -> AppSettings {
        let mut settings = settings_with_mail();
        settings.profile_auto_by_app = true;
        let mail = settings
            .profiles
            .iter_mut()
            .find(|profile| profile.id == "mail")
            .expect("mail");
        change(&mut mail.values);
        settings
    }

    /// The last dictation, `entry_id`, made in the defaults with `end`.
    fn made_in_defaults(
        settings: &AppSettings,
        entry_id: i64,
        end: EndKey,
        instruction_key: bool,
    ) -> MadeWith {
        MadeWith {
            entry_id,
            profile_id: DEFAULT_PROFILE_ID.to_string(),
            values: default_values(settings),
            end,
            instruction_key,
        }
    }

    /// What `show` was told, in order.
    fn shown_while(run: impl FnOnce(&dyn Fn(Working))) -> Vec<Working> {
        let shown = std::cell::RefCell::new(Vec::new());
        run(&|working| shown.borrow_mut().push(working));
        shown.into_inner()
    }

    #[test]
    fn a_redo_post_processes_again_for_the_profile_of_the_application_in_front() {
        use testing::{FakeRedo, RedoCall};
        let settings = choosing_mail(formal);
        let e = entry(vec![
            transcription("hallo"),
            test_version("Hallo.", VersionAuthor::Ai),
        ]);
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        let mut insert = None;
        let shown = shown_while(|show| insert = for_insert(&ports, &e, &settings, show));
        let first = insert.take().expect("choosing by application");
        assert_eq!(first.text.as_deref(), Some("POLISHED"));
        assert_eq!(first.post_process_failure, None);
        assert_eq!(shown, vec![Working::PostProcessing]);
        assert_eq!(ports.front.asked(), 1);
        let calls = ports.take();
        assert!(
            matches!(
                calls.as_slice(),
                [
                    RedoCall::PostProcess { transcription, post_process: true, instruction: None, .. },
                    RedoCall::Store { text, .. },
                    RedoCall::Remember { profile_id, .. },
                ] if transcription == "hallo" && text == "POLISHED" && profile_id == "mail"
            ),
            "{calls:?}"
        );
        // The overlay's pills show the profile it goes to.
        assert!(ports.surface.take().iter().any(|call| matches!(
            call,
            crate::surface::testing::SurfaceCall::DictationProfile(Some(_))
        )));
        // What it made is remembered: inserting it there again redoes nothing.
        let shown = shown_while(|show| insert = for_insert(&ports, &e, &settings, show));
        assert_eq!(insert.expect("choosing").text, None);
        assert!(shown.is_empty());
        assert!(ports.take().is_empty());
    }

    /// DanyWhere: post-processed again, the dictation goes with the
    /// language its entry was transcribed in; transcribed again, with the
    /// language the new transcription names (`local_models::prompt_choice`).
    #[test]
    fn a_redo_goes_with_the_dictations_language() {
        use testing::FakeRedo;
        let settings = choosing_mail(formal);
        let mut e = entry(vec![
            transcription("hallo"),
            test_version("Hallo.", VersionAuthor::Ai),
        ]);
        e.language = Some("de".to_string());
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        let insert = for_insert(&ports, &e, &settings, &|_| {});
        assert!(insert.is_some());
        assert_eq!(ports.languages_sent(), [Some("de".to_string())]);

        let settings = choosing_mail(|mail| {
            mail.selected_model = "whisper".to_string();
        });
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        ports.heard_language = Some("es".to_string());
        let insert = for_insert(&ports, &e, &settings, &|_| {});
        assert!(insert.is_some());
        assert_eq!(ports.languages_sent(), [Some("es".to_string())]);
    }

    /// DanyWhere: a dictation transcribed again for the other profile keeps
    /// what a DanyWhere server had to do with the new transcription
    /// (`history_versions::VersionStep::server`).
    #[test]
    fn a_redo_that_transcribes_again_keeps_what_the_server_had_to_do_with_it() {
        use crate::history_versions::{ServerPart, StepServer};
        use testing::FakeRedo;
        let settings = choosing_mail(|mail| {
            mail.selected_model = "whisper".to_string();
        });
        let e = entry(vec![
            transcription("hallo"),
            test_version("Hallo.", VersionAuthor::Ai),
        ]);
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let part = StepServer::here(
            Some("trooper-frankfurt".to_string()),
            ServerPart::NotOffered,
            false,
        );
        let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        ports.heard_by = Some(part.clone());
        assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
        assert_eq!(ports.servers_kept(), [Some(part)]);
    }

    /// DanyWhere: what became of the context from earlier dictations goes
    /// with the entry at every post-processing a redo runs, whether or not
    /// the target's end sends context (History says why none went along).
    #[test]
    fn a_redo_stores_what_became_of_the_context() {
        use crate::dictation_context::ContextScope;
        use testing::{FakeRedo, RedoCall};
        let e = entry(vec![
            transcription("hallo"),
            test_version("Hallo.", VersionAuthor::Ai),
        ]);
        // Whether a post-processing ran among the requests since.
        let post_processed = |ports: &FakeRedo| {
            ports.take().iter().any(|call| match call {
                RedoCall::PostProcess { post_process, .. } => *post_process,
                _ => false,
            })
        };

        // Post-processed again for the other profile, whose end sends no
        // context.
        let settings = choosing_mail(formal);
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        assert!(!made.end.send_context);
        let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        ports.context_outcome = Some(EntryContextOutcome::NotAsked);
        assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
        assert!(post_processed(&ports));
        assert_eq!(
            ports.outcomes_kept(),
            [(e.id, Some(EntryContextOutcome::NotAsked))]
        );

        // Transcribed again for it, and post-processed.
        let sent = EntryContextOutcome::Sent {
            scope: ContextScope::Window,
            count: 2,
            oldest_at: Some(100),
        };
        let settings = choosing_mail(|mail| {
            mail.selected_model = "whisper".to_string();
        });
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        ports.context_outcome = Some(sent.clone());
        assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
        assert!(post_processed(&ports));
        assert_eq!(ports.outcomes_kept(), [(e.id, Some(sent))]);

        // Transcribed again without post-processing: no context was looked
        // for, and an outcome the entry had goes.
        let settings = choosing_mail(|mail| {
            mail.selected_model = "whisper".to_string();
            mail.post_process_mode = crate::settings::PostProcessMode::Never;
        });
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let mut ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        ports.context_outcome = Some(EntryContextOutcome::NotAsked);
        assert!(for_insert(&ports, &e, &settings, &|_| {}).is_some());
        assert!(!post_processed(&ports));
        assert_eq!(ports.outcomes_kept(), [(e.id, None)]);
    }

    #[test]
    fn the_profile_it_was_made_in_redoes_nothing() {
        use testing::FakeRedo;
        let settings = choosing_mail(formal);
        let e = entry(vec![transcription("hallo")]);
        let made = made_in_defaults(&settings, e.id, end_with(false), false);
        // An application without a profile of its own: the defaults.
        let ports = FakeRedo::new(settings.clone(), Some("com.example.notes"), Some(made));
        let insert = for_insert(&ports, &e, &settings, &|_| panic!("nothing runs"))
            .expect("choosing by application");
        assert_eq!(insert.text, None);
        assert!(ports.take().is_empty());
        assert!(ports.surface.take().is_empty());
    }

    #[test]
    fn without_choosing_by_application_the_application_in_front_is_not_asked() {
        use testing::FakeRedo;
        let mut settings = choosing_mail(formal);
        settings.profile_auto_by_app = false;
        let e = entry(vec![transcription("hallo")]);
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        assert_eq!(for_insert(&ports, &e, &settings, &|_| {}), None);
        assert_eq!(ports.front.asked(), 0);
        assert!(ports.take().is_empty());
    }

    #[test]
    fn an_unknown_dictation_takes_the_targets_end_and_redoes_nothing() {
        use testing::FakeRedo;
        let settings = choosing_mail(formal);
        let e = entry(vec![transcription("hallo")]);
        // After a restart the last dictation is unknown.
        let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), None);
        let insert = for_insert(&ports, &e, &settings, &|_| {}).expect("choosing");
        assert_eq!(insert.text, None);
        let mail = values_of(&settings, "mail").expect("mail");
        assert_eq!(insert.end, crate::end_keys::fallback_end(&mail));
        assert!(ports.take().is_empty());
    }

    #[test]
    fn outside_a_dictation_the_overlay_shows_the_redo_and_goes_away() {
        use crate::surface::testing::SurfaceCall;
        use testing::FakeRedo;
        let settings = choosing_mail(formal);
        let e = entry(vec![
            transcription("hallo"),
            test_version("Hallo.", VersionAuthor::Ai),
        ]);
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let ports = FakeRedo::new(settings, Some("com.apple.mail"), Some(made));
        let insert = for_insert_outside_dictation(&ports, &e).expect("choosing");
        assert_eq!(insert.text.as_deref(), Some("POLISHED"));
        let surface = ports.surface.take();
        assert!(
            surface.contains(&SurfaceCall::ShowProcessing),
            "{surface:?}"
        );
        assert_eq!(surface.last(), Some(&SurfaceCall::HideOverlay));
        assert!(ports.notices.take().is_empty());
    }

    #[test]
    fn outside_a_dictation_a_failed_post_processing_raises_its_notice() {
        use crate::notice_board::testing::NoticeCall;
        use crate::surface::testing::SurfaceCall;
        use testing::FakeRedo;
        let settings = choosing_mail(formal);
        let e = entry(vec![
            transcription("hallo"),
            test_version("Hallo.", VersionAuthor::Ai),
        ]);
        let made = made_in_defaults(&settings, e.id, end_with(false), true);
        let mut ports = FakeRedo::new(settings, Some("com.apple.mail"), Some(made.clone()));
        ports.post_processed = Err(PostProcessFailure::unknown());
        let insert = for_insert_outside_dictation(&ports, &e).expect("choosing");
        // The transcript goes in, and the notice says why.
        assert_eq!(insert.text.as_deref(), Some("hallo"));
        let notice = PostProcessFailure::unknown()
            .notice(NoticeCode::PostProcessFailed, NoticeSource::Dictation);
        assert_eq!(
            ports.notices.take(),
            vec![NoticeCall::Raise(notice.clone())]
        );
        assert!(!ports.surface.take().contains(&SurfaceCall::HideOverlay));
        // Nothing redone is remembered.
        assert!(!ports
            .take()
            .iter()
            .any(|call| matches!(call, testing::RedoCall::Remember { .. })));
        // While a dictation runs, the notice leaves its overlay alone.
        ports
            .surface
            .set_phase(crate::tray_state::TrayIconState::Recording);
        for_insert_outside_dictation(&ports, &e).expect("choosing");
        assert_eq!(
            ports.notices.take(),
            vec![NoticeCall::RaiseWithoutOverlay(notice)]
        );
    }

    /// DanyWhere (review of 2026-11-26, finding 1): an entry with a spoken
    /// instruction, inserted into an application whose profile has another
    /// model and never post-processes: it is transcribed again, and nothing
    /// is asked of a provider, its instruction neither. That nothing then
    /// leaves the computer is the app's half (`app_ports::redo`).
    #[test]
    fn transcribing_again_for_a_profile_set_to_never_sends_nothing() {
        use testing::{FakeRedo, RedoCall};
        let settings = choosing_mail(|mail| {
            mail.selected_model = "whisper".to_string();
            mail.post_process_mode = crate::settings::PostProcessMode::Never;
        });
        let mut made_end = end_with(false);
        made_end.send_context = true;
        let mut e = entry(vec![transcription("hallo")]);
        e.spoken_instruction = Some("translate it into Polish".to_string());
        let made = made_in_defaults(&settings, e.id, made_end, false);
        let ports = FakeRedo::new(settings.clone(), Some("com.apple.mail"), Some(made));
        let mut insert = None;
        let shown = shown_while(|show| insert = for_insert(&ports, &e, &settings, show));
        assert_eq!(insert.expect("choosing").text.as_deref(), Some("hallo"));
        assert_eq!(shown, vec![Working::Transcribing]);
        let calls = ports.take();
        assert_eq!(
            calls[..4],
            [
                RedoCall::Transcribe("whisper".to_string()),
                RedoCall::PostProcess {
                    transcription: "hallo".to_string(),
                    post_process: false,
                    with_context: false,
                    instruction: Some("translate it into Polish".to_string()),
                },
                RedoCall::UpdateTranscription {
                    entry_id: e.id,
                    transcription: "hallo".to_string(),
                    post_processed: None,
                    post_process_requested: false,
                },
                RedoCall::RecordContext {
                    entry_id: e.id,
                    context_entry_ids: None,
                },
            ],
            "{calls:?}"
        );
        assert!(matches!(
            &calls[4..],
            [RedoCall::Remember { profile_id, .. }] if profile_id == "mail"
        ));
    }

    /// DanyWhere: an entry dictated with context and a selection, from
    /// `transcript`, with `instruction` spoken.
    fn selected_entry(transcript: &str, instruction: Option<&str>) -> HistoryEntry {
        let mut entry = test_entry(vec![crate::history_versions::HistoryVersion::transcribed(
            transcript, None,
        )]);
        entry.window_context.window_app_id = Some("com.apple.mail".to_string());
        entry.window_context.window_title = Some("Kaffee".to_string());
        entry.window_context.context_requested = true;
        entry.spoken_instruction = instruction.map(str::to_string);
        entry.selection = Some(crate::history_entry::EntrySelection {
            text: "Hättest du Donnerstag Zeit?".to_string(),
            chars: 27,
            truncated: false,
            app_name: Some("Mail".to_string()),
            sent_at: Some(5),
        });
        entry
    }

    #[test]
    fn the_redo_for_another_profile_sends_the_selection() {
        use crate::prompt_frame::SelectionUse;
        let entry = selected_entry("ja Donnerstag passt mir", None);
        // The target's end sends context: the selection goes along again.
        let query = redo_query(&entry, "ja Donnerstag passt mir", Vec::new(), true);
        let selection = query.selection.expect("the selection");
        assert_eq!(selection.text, "Hättest du Donnerstag Zeit?");
        assert_eq!(selection.used, SelectionUse::Context);
        assert!(query.window.is_some());
        // It doesn't: neither goes.
        let query = redo_query(&entry, "ja Donnerstag passt mir", Vec::new(), false);
        assert_eq!(query.selection, None);
        assert_eq!(query.window, None);
        // A rework with the entry's instruction is reworked again.
        let reworked = selected_entry("", Some("mach das höflicher"));
        assert_eq!(
            redo_query(&reworked, "", Vec::new(), true)
                .selection
                .map(|selection| selection.used),
            Some(SelectionUse::Rework)
        );
    }

    #[test]
    fn a_redo_takes_the_entrys_instruction_along() {
        let mut e = entry(vec![transcription("a")]);
        assert_eq!(instruction_of(&e), None);
        e.spoken_instruction = Some("translate it into Polish".to_string());
        assert_eq!(instruction_of(&e), Some("translate it into Polish"));
    }

    #[test]
    fn the_same_values_redo_nothing() {
        assert_eq!(redo(|_| {}, true), RedoFrom::Nothing);
        assert_eq!(redo(|_| {}, false), RedoFrom::Nothing);
    }

    #[test]
    fn another_append_text_only_swaps_it() {
        assert_eq!(
            redo_ending(|_| {}, |e| e.append_text = "\\n{Enter}".to_string(), true),
            RedoFrom::Append
        );
    }

    #[test]
    fn another_model_or_language_transcribes_again() {
        assert_eq!(
            redo(|t| t.selected_model = "whisper".to_string(), false),
            RedoFrom::Transcription
        );
        assert_eq!(
            redo(|t| t.selected_language = "de".to_string(), false),
            RedoFrom::Transcription
        );
        assert_eq!(
            redo(|t| t.translate_to_english = true, false),
            RedoFrom::Transcription
        );
        // Ahead of every later step.
        assert_eq!(
            redo(
                |t| {
                    t.selected_model = "whisper".to_string();
                    formal(t);
                },
                true
            ),
            RedoFrom::Transcription
        );
    }

    #[test]
    fn only_the_word_list_in_use_counts() {
        assert_eq!(
            redo(
                |t| t.active_word_list_id = Some("places".to_string()),
                false
            ),
            RedoFrom::Transcription
        );
        assert_eq!(
            redo(|t| t.profile_words = strings(&["Grüezi"]), false),
            RedoFrom::Transcription
        );
        // A list that isn't in use changes nothing.
        assert_eq!(
            redo(|t| t.word_lists[1].words = strings(&["Zürich"]), false),
            RedoFrom::Nothing
        );
    }

    #[test]
    fn filler_words_transcribe_again() {
        assert_eq!(
            redo(
                |t| t.filler_word_removal_enabled = !t.filler_word_removal_enabled,
                false
            ),
            RedoFrom::Transcription
        );
    }

    /// `change` applied to the target through serde names.
    fn redo_with(extra: serde_json::Value, requested: bool) -> RedoFrom {
        redo(
            |target| *target = crate::profiles::testing::values_with(target, extra),
            requested,
        )
    }

    #[test]
    fn other_words_or_long_audio_handling_transcribe_again() {
        assert_eq!(
            redo_with(serde_json::json!({ "custom_words": ["Grüezi"] }), false),
            RedoFrom::Transcription
        );
        let chunking = settings_with_mail().long_form_chunking;
        assert_eq!(
            redo_with(
                serde_json::json!({ "long_form_chunking": !chunking }),
                false
            ),
            RedoFrom::Transcription
        );
    }

    #[test]
    fn another_custom_endpoint_post_processes_again() {
        let settings = settings_with_mail();
        let mut providers =
            serde_json::to_value(&settings.post_process_providers).expect("serializes");
        for provider in providers.as_array_mut().unwrap() {
            if provider["id"] == "anthropic" {
                provider["base_url"] = serde_json::json!("https://proxy.example.com/v1");
            }
        }
        assert_eq!(
            redo_with(
                serde_json::json!({ "post_process_providers": providers.clone() }),
                true
            ),
            RedoFrom::PostProcessing
        );
        // Without post-processing it makes no difference.
        assert_eq!(
            redo_with(
                serde_json::json!({ "post_process_providers": providers }),
                false
            ),
            RedoFrom::Nothing
        );
    }

    #[test]
    fn what_changes_no_text_redoes_nothing() {
        assert_eq!(
            redo_with(
                serde_json::json!({
                    "selected_microphone": "AirPods",
                    "audio_feedback": true,
                    "overlay_position": "top",
                    "paste_method": "direct",
                    "post_process_api_keys": { "anthropic": "sk-other" },
                    "post_process_timeout_secs": 5,
                }),
                true
            ),
            RedoFrom::Nothing
        );
    }

    #[test]
    fn another_prompt_post_processes_again_while_post_processing() {
        assert_eq!(redo(formal, true), RedoFrom::PostProcessing);
        // Without post-processing the prompt plays no part.
        assert_eq!(redo(formal, false), RedoFrom::Nothing);
        // The same prompt text under another id is the same.
        assert_eq!(
            redo_on(
                |s| s.post_process_prompts[1].prompt = "Clean it up.".to_string(),
                formal,
                true
            ),
            RedoFrom::Nothing
        );
    }

    // DanyWhere: the prompt library (`prompt_library`): the texts of the
    // active prompts count, in their order.
    #[test]
    fn another_active_prompt_or_order_post_processes_again() {
        let both = |t: &mut ProfileValues| {
            t.post_process_prompt_order =
                vec![order_entry("clean", true), order_entry("formal", true)]
        };
        assert_eq!(redo(both, true), RedoFrom::PostProcessing);
        let reversed = |s: &mut AppSettings| {
            s.post_process_prompt_order =
                vec![order_entry("clean", true), order_entry("formal", true)]
        };
        assert_eq!(
            redo_on(
                reversed,
                |t| {
                    t.post_process_prompt_order =
                        vec![order_entry("formal", true), order_entry("clean", true)]
                },
                true
            ),
            RedoFrom::PostProcessing
        );
        // Where an inactive prompt stands changes nothing.
        assert_eq!(
            redo(
                |t| {
                    t.post_process_prompt_order =
                        vec![order_entry("formal", false), order_entry("clean", true)]
                },
                true
            ),
            RedoFrom::Nothing
        );
    }

    #[test]
    fn switching_post_processing_on_or_off_post_processes_again() {
        assert_eq!(
            redo(
                |t| t.post_process_mode = crate::settings::PostProcessMode::Never,
                true
            ),
            RedoFrom::PostProcessing
        );
        // No instruction key was pressed: neither post-processes.
        assert_eq!(
            redo(
                |t| t.post_process_mode = crate::settings::PostProcessMode::Never,
                false
            ),
            RedoFrom::Nothing
        );
        // A target that always post-processes does it without one.
        assert_eq!(
            redo(
                |t| t.post_process_mode = crate::settings::PostProcessMode::Always,
                false
            ),
            RedoFrom::PostProcessing
        );
    }

    #[test]
    fn only_the_providers_own_model_and_effort_count() {
        assert_eq!(
            redo(
                |t| {
                    t.post_process_models
                        .insert("anthropic".to_string(), "claude-opus".to_string());
                },
                true
            ),
            RedoFrom::PostProcessing
        );
        assert_eq!(
            redo(
                |t| {
                    t.post_process_efforts
                        .insert("anthropic".to_string(), "high".to_string());
                },
                true
            ),
            RedoFrom::PostProcessing
        );
        assert_eq!(
            redo(
                |t| {
                    t.post_process_models
                        .insert("openai".to_string(), "gpt".to_string());
                },
                true
            ),
            RedoFrom::Nothing
        );
        assert_eq!(
            redo(|t| t.post_process_provider_id = "openai".to_string(), true),
            RedoFrom::PostProcessing
        );
    }

    #[test]
    fn context_counts_while_post_processing() {
        assert_eq!(
            redo_ending(|_| {}, |e| e.send_context = !e.send_context, true),
            RedoFrom::PostProcessing
        );
        assert_eq!(
            redo_ending(|_| {}, |e| e.send_context = !e.send_context, false),
            RedoFrom::Nothing
        );
    }

    // DanyWhere: where earlier dictations come from is part of the context
    // (`dictation_context::ContextScope`).
    #[test]
    fn the_context_scope_counts_while_context_goes_along() {
        use crate::dictation_context::ContextScope;
        let settings = settings_with_mail();
        let made = default_values(&settings);
        let mut target = made.clone();
        target.context_scope = ContextScope::App;
        // With "Send Context" on in both: another place, another context.
        let mut with_context = end_with(true);
        with_context.send_context = true;
        assert_eq!(
            redo_from_with_instruction(
                &settings,
                &made,
                &target,
                &with_context,
                &with_context,
                true
            ),
            RedoFrom::PostProcessing
        );
        // Without context the place changes nothing.
        let mut without_context = end_with(true);
        without_context.send_context = false;
        assert_eq!(
            redo_from_with_instruction(
                &settings,
                &made,
                &target,
                &without_context,
                &without_context,
                true
            ),
            RedoFrom::Nothing
        );
    }

    #[test]
    fn the_target_takes_its_end_shortcut_of_the_same_id_or_keeps_the_one_ended_with() {
        let settings = settings_with_mail();
        let mut target = default_values(&settings);
        target.end_keys[1].append_text = "\\n\\n".to_string();
        let made_end = end_with(true);
        assert_eq!(end_in(&target, &made_end).append_text, "\\n\\n");
        let own = EndKey {
            id: "send".to_string(),
            name: "Send".to_string(),
            append_text: "{Enter}".to_string(),
            ..EndKey::default()
        };
        assert_eq!(end_in(&target, &own), own);
    }

    #[test]
    fn a_dictation_ended_by_holding_takes_the_targets_hold_shortcut() {
        let settings = settings_with_mail();
        let made = default_values(&settings);
        let hold = crate::start_keys::HOLD_SPACE_ID;
        let made_end = crate::end_keys::resolve(
            &made,
            &crate::end_keys::EndChoice::Held(hold.to_string()),
            "hold_key:hold_space",
        );
        assert_eq!(made_end.id, format!("hold:{hold}"));
        let mut target = default_values(&settings);
        let there = target
            .hold_keys
            .iter_mut()
            .find(|key| key.id == hold)
            .expect("the factory hold shortcut");
        there.append_text = "{Tab}".to_string();
        there.send_context = true;
        let there = end_in(&target, &made_end);
        assert_eq!(there.append_text, "{Tab}");
        assert!(there.send_context);
    }

    /// An entry from before hold shortcuts (`held:<start binding>`) ends as
    /// the target's first, or second, hold shortcut.
    #[test]
    fn an_older_entry_ended_by_holding_takes_the_targets_hold_shortcut_alike() {
        let settings = settings_with_mail();
        let target = default_values(&settings);
        let old = |id: &str| crate::end_keys::EndKey {
            id: id.to_string(),
            ..Default::default()
        };
        assert_eq!(
            end_in(&target, &old("held:transcribe")).id,
            "hold:hold_space"
        );
        assert_eq!(
            end_in(&target, &old("held:transcribe_with_post_process")).id,
            "hold:hold_no_space"
        );
        // Anything else: the end it ended with.
        assert_eq!(end_in(&target, &old("held:gone")).id, "held:gone");
    }

    #[test]
    fn the_target_is_the_profile_of_the_app_in_front_while_choosing_by_app() {
        let mut settings = settings_with_mail();
        settings.profiles[0].values.end_keys[0].append_text = "\\n".to_string();
        let (id, values) = target_for(&settings, Some("com.apple.mail")).expect("mail");
        assert_eq!(id, "mail");
        assert_eq!(values.end_keys[0].append_text, "\\n");
        // An app without a profile gets the defaults in use, with their
        // latest values from the flat fields.
        settings.end_keys[0].append_text = "  ".to_string();
        let (id, values) = target_for(&settings, Some("com.apple.TextEdit")).expect("default");
        assert_eq!(id, DEFAULT_PROFILE_ID);
        assert_eq!(values.end_keys[0].append_text, "  ");
    }

    #[test]
    fn no_target_while_choosing_by_app_is_off_unused_or_the_app_unknown() {
        let mut settings = settings_with_mail();
        assert!(target_for(&settings, None).is_none());
        settings.profile_auto_by_app = false;
        assert!(target_for(&settings, Some("com.apple.mail")).is_none());
        settings.profile_auto_by_app = true;
        settings.profiles[0].apps.clear();
        assert!(target_for(&settings, Some("com.apple.mail")).is_none());
    }

    fn transcription(text: &str) -> HistoryVersion {
        HistoryVersion::transcription(text)
    }

    #[test]
    fn only_the_versions_a_dictation_made_are_redone() {
        assert!(redoable(&[transcription("a")]));
        assert!(redoable(&[
            transcription("a"),
            test_version("A", VersionAuthor::Ai)
        ]));
        assert!(!redoable(&[
            transcription("a"),
            test_version("A", VersionAuthor::User)
        ]));
        assert!(!redoable(&[
            transcription("a"),
            test_version("A", VersionAuthor::Ai),
            test_version("AA", VersionAuthor::Ai)
        ]));
        assert!(!redoable(&[]));
    }

    #[test]
    fn a_stack_the_user_rearranged_is_not_redone() {
        // The transcription moved up, or deleted under the user's text.
        assert!(!redoable(&[
            test_version("A", VersionAuthor::Ai),
            transcription("a")
        ]));
        assert!(!redoable(&[
            test_version("mine", VersionAuthor::User),
            test_version("A", VersionAuthor::Ai)
        ]));
        assert!(!redoable(&[test_version("A", VersionAuthor::Ai)]));
        // Transcribed again from History.
        assert!(!redoable(&[transcription("a"), transcription("b")]));
        // The transcription changed in place by the user.
        let mut edited = transcription("a, mine");
        edited.steps = vec![
            crate::history_versions::VersionStep {
                by: VersionAuthor::Transcription,
                at: None,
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
            },
            crate::history_versions::VersionStep {
                by: VersionAuthor::User,
                at: Some(1),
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
            },
        ];
        assert!(!redoable(&[edited]));
    }

    #[test]
    fn the_transcript_is_found_by_its_step() {
        let moved = entry(vec![
            test_version("A", VersionAuthor::Ai),
            transcription("a"),
        ]);
        assert_eq!(transcript_text(&moved), "a");
        let deleted = entry(vec![test_version("A", VersionAuthor::Ai)]);
        assert_eq!(transcript_text(&deleted), "A");
    }

    fn entry(versions: Vec<HistoryVersion>) -> HistoryEntry {
        test_entry(versions)
    }

    #[test]
    fn nothing_or_append_keeps_the_text() {
        let e = entry(vec![
            transcription("a"),
            test_version("A", VersionAuthor::Ai),
        ]);
        assert_eq!(plan(RedoFrom::Nothing, &e, true), RedoPlan::Keep);
        assert_eq!(plan(RedoFrom::Append, &e, true), RedoPlan::Keep);
    }

    #[test]
    fn post_processing_again_replaces_the_dictations_own_or_goes_on_top() {
        let processed = entry(vec![
            transcription("a"),
            test_version("A", VersionAuthor::Ai),
        ]);
        assert_eq!(
            plan(RedoFrom::PostProcessing, &processed, true),
            RedoPlan::PostProcess(PostProcessTarget::InPlaceOfAiTop)
        );
        let bare = entry(vec![transcription("a")]);
        assert_eq!(
            plan(RedoFrom::PostProcessing, &bare, true),
            RedoPlan::PostProcess(PostProcessTarget::OnTop)
        );
    }

    #[test]
    fn a_target_without_post_processing_takes_the_transcription() {
        let processed = entry(vec![
            transcription("a"),
            test_version("A", VersionAuthor::Ai),
        ]);
        assert_eq!(
            plan(RedoFrom::PostProcessing, &processed, false),
            RedoPlan::UseTranscription
        );
        let bare = entry(vec![transcription("a")]);
        assert_eq!(plan(RedoFrom::PostProcessing, &bare, false), RedoPlan::Keep);
    }

    #[test]
    fn another_transcription_transcribes_again_while_the_recording_exists() {
        let processed = entry(vec![
            transcription("a"),
            test_version("A", VersionAuthor::Ai),
        ]);
        assert_eq!(
            plan(RedoFrom::Transcription, &processed, true),
            RedoPlan::Transcribe
        );
        let mut gone = processed.clone();
        gone.recording_removed = true;
        assert_eq!(
            plan(RedoFrom::Transcription, &gone, true),
            RedoPlan::PostProcess(PostProcessTarget::InPlaceOfAiTop)
        );
        assert_eq!(
            plan(RedoFrom::Transcription, &gone, false),
            RedoPlan::UseTranscription
        );
    }

    #[test]
    fn an_entry_the_user_changed_is_kept() {
        let edited = entry(vec![
            transcription("a"),
            test_version("A", VersionAuthor::User),
        ]);
        assert_eq!(plan(RedoFrom::Transcription, &edited, true), RedoPlan::Keep);
        assert_eq!(
            plan(RedoFrom::PostProcessing, &edited, true),
            RedoPlan::Keep
        );
    }

    #[test]
    fn only_the_last_dictation_is_remembered() {
        let settings = settings_with_mail();
        let made = |entry_id| MadeWith {
            entry_id,
            profile_id: "mail".to_string(),
            values: default_values(&settings),
            end: end_with(true),
            instruction_key: false,
        };
        let last = LastDictation::default();
        last.remember(made(41));
        last.remember(made(42));
        assert_eq!(last.made_with(42), Some(made(42)));
        assert_eq!(last.made_with(41), None);
    }

    #[test]
    fn two_owners_remember_their_own_last_dictation() {
        let settings = settings_with_mail();
        let made = |entry_id| MadeWith {
            entry_id,
            profile_id: "mail".to_string(),
            values: default_values(&settings),
            end: end_with(true),
            instruction_key: false,
        };
        let one = LastDictation::default();
        let other = LastDictation::default();
        one.remember(made(43));
        assert_eq!(one.made_with(43), Some(made(43)));
        assert_eq!(other.made_with(43), None, "the other owner knows nothing");
    }
}
