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
//! applies ([`end_in`]), a box's own end only where it is that one
//! (`end_keys::find_end_taken`): without it the text asks nobody there it didn't
//! ask as it was dictated. Whether it post-processes follows the target's mode,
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
use crate::end_keys::{find_end_taken, EndChoice, EndKey};
use crate::history_entry::{HistoryEntry, TranscribedWith};
use crate::history_versions::{HistoryVersion, PostProcessTarget, PostProcessed, VersionAuthor};
use crate::notice_board::NoticeBoard;
use crate::notices::{NoticeCode, NoticeSource};
use crate::post_process_failure::PostProcessFailure;
use crate::post_processing::ProcessedTranscription;
use crate::profiles::ProfileValues;
use crate::server_sign::{RedoSign, RunAudio, SignRun};
use crate::settings::{AppSettings, LLMPrompt};
use crate::surface::Surface;
use crate::transcription_result::Transcription;
use crate::workflow::stored::check_names::End;
use crate::workflow::stored::{model_at_end, TakenExit};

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

/// DanyWhere: the text of the prompt of `library` that `end` post-processes
/// with, if any (`end_steps::key_prompt`, stage 1 of the workflows).
fn end_prompt<'a>(library: &'a [LLMPrompt], end: &EndKey) -> Option<&'a str> {
    crate::end_steps::key_prompt(end, library).map(|prompt| prompt.prompt.trim())
}

/// Whether post-processing with `a` (ending with `a_end`) can come out other
/// than with `b` (ending with `b_end`), both post-processing with the
/// prompts of `library`: another provider or endpoint, the provider's model
/// or effort, other instructions (the texts of the active prompts in their
/// order, and the end's prompt), or other context. The key and the time
/// limit don't change the text.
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
        || end_prompt(library, a_end) != end_prompt(library, b_end)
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
    // As the dictation decided, and as it would decide in the target.
    redo_from_decided(
        base,
        (made_with, made_end),
        (target, target_end),
        post_processes_in(base, made_with, instruction_key, made_end),
        post_processes_in(base, target, instruction_key, target_end),
    )
}

/// [`redo_from_with_instruction`] where whether the dictation was
/// post-processed (`made_post_processed`) and whether it is in the target
/// (`target_post_processes`) are known: a changed exit of either decides
/// it by its steps (`dictation_snapshot::carried_post_processes`).
fn redo_from_decided(
    base: &AppSettings,
    (made_with, made_end): (&ProfileValues, &EndKey),
    (target, target_end): (&ProfileValues, &EndKey),
    made_post_processed: bool,
    target_post_processes: bool,
) -> RedoFrom {
    if transcription_differs(base, made_with, target) {
        return RedoFrom::Transcription;
    }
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

/// DanyWhere: `from`, or the transcription where only the switch for the
/// word list check (`word_list_llm_check`) can change the text of the
/// dictation `made`: the switch differs in the profile with `target`, the
/// dictation isn't post-processed there (`target_post_processes`; a
/// post-processed dictation is never checked, switch or not), and its
/// transcript had a candidate after a model without vocabulary
/// ([`MadeWith::misheard`]). The check runs on the transcript as heard, so
/// it is transcribed again; in every other case `from` stays.
pub fn with_word_list_check(
    from: RedoFrom,
    made: &MadeWith,
    target: &ProfileValues,
    target_post_processes: bool,
) -> RedoFrom {
    let switch_matters = made.values.word_list_llm_check != target.word_list_llm_check
        && !target_post_processes
        && made.misheard;
    if switch_matters {
        RedoFrom::Transcription
    } else {
        from
    }
}

/// DanyWhere: whether a dictation post-processes in the profile with
/// `values` over the stored settings `base`, after an instruction key
/// (`instruction_key`) or without one, ending with `end` there, whose box
/// "Post-process" counts (`dictation_snapshot::wants_post_processing`), as
/// the dictation itself decides: a new installation's end without a setup
/// goes in as dictated once the notice was told
/// (`not_set_up_notice::stays_quiet`).
pub fn post_processes_in(
    base: &AppSettings,
    values: &ProfileValues,
    instruction_key: bool,
    end: &EndKey,
) -> bool {
    let settings = crate::app_profiles::with_values(base, Some(values));
    crate::dictation_snapshot::wants_post_processing(values, instruction_key, end.post_processes)
        && !crate::not_set_up_notice::stays_quiet(&settings, instruction_key, &end.id)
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

/// DanyWhere: the collected context a redo of `entry` sends where it
/// post-processes: the pieces the entry keeps, those that went along with
/// its dictation, when the target's `end` lets them go along; never those
/// collected since.
fn pieces_for(
    ports: &dyn RedoPorts,
    entry: &HistoryEntry,
    end: &EndKey,
) -> Vec<crate::collected_context::ContextPiece> {
    if end.send_collected_context {
        ports.entry_pieces(entry.id)
    } else {
        Vec::new()
    }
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
    /// DanyWhere: whether its transcript, as its speech model wrote it, had
    /// a word that resembles a word list's term after a model that didn't
    /// take the lists as vocabulary (`word_list_check::Names::misheard`),
    /// so that the switch for the word list check could change its text.
    pub misheard: bool,
    /// DanyWhere: the recording session of the dictation that made it
    /// (`dictation_state::RecordingSessions`), which a redo of it counts
    /// its audio for and tells the overlay's ➤ of; `None` where it isn't
    /// known.
    pub session: Option<u64>,
    /// DanyWhere: whether what came before its spoken instruction's key was
    /// a pause, not transcribed (`dictation_flow::ports::HeardBefore`): the
    /// redo doesn't transcribe its recording again by itself, which would
    /// make a word of the pause; "Transcribe Again" by hand still may.
    pub pause: bool,
    /// DanyWhere: how its recording ended, by which a redo reads the exit
    /// that stands for the same end in the target profile's workflow, where
    /// a person changed it (`workflow::stored::end_steps`); `None` where it
    /// isn't known: the target's end goes by its entry of the lists.
    pub choice: Option<crate::end_keys::EndChoice>,
    /// DanyWhere: whether its recording went on to a spoken instruction,
    /// so that its end took an exit out of the instruction's circle.
    pub spoken: bool,
    /// DanyWhere: the exit its recording ended through, which says it in the
    /// target's workflow too, where that has it with the same actions; where it
    /// hasn't, or it isn't known, [`Self::choice`] alone does.
    pub ended_through: Option<TakenExit>,
    /// DanyWhere: whether it was post-processed, where the exit it ended
    /// through, one a person changed, decided it
    /// (`dictation_snapshot::carried_post_processes`); `None`: its end's
    /// entry decided it, as [`post_processes_in`] says again.
    pub post_processed: Option<bool>,
}

impl MadeWith {
    /// This with `misheard` as what its transcript had ([`Self::misheard`]).
    pub fn with_misheard(self, misheard: bool) -> Self {
        Self { misheard, ..self }
    }

    /// This with `pause` as what came before its instruction ([`Self::pause`]).
    pub fn with_pause(self, pause: bool) -> Self {
        Self { pause, ..self }
    }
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
    /// The application in front has another profile than the one the
    /// dictation was made with (or that isn't known): its text goes by
    /// that profile's end. `false`: the dictation's own profile, whose end
    /// carries out the steps of the exit the dictation ended through.
    pub other_profile: bool,
    /// The steps of the exit that stands for the dictation's end in the
    /// target profile's workflow where a person changed it, which the text
    /// goes by in place of [`Self::end`]'s, where it goes into an
    /// application of another profile ([`Self::other_profile`]).
    pub carried: Option<Vec<crate::workflow::Step>>,
}

/// DanyWhere: what a redo needs from the app (layer rework, strand W6): the
/// stored settings, the application in front, the overlay and the tray,
/// the notices, the last dictation, post-processing, the word list check
/// (`word_list_check::CheckNames`), History and the speech model. Each method does one thing the redo did inline before, so the
/// decisions stay here. The app's side is `app_redo::AppRedo`; tests put
/// [`testing::FakeRedo`] in its place.
pub trait RedoPorts: crate::word_list_check::CheckNames {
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
    /// for. `sign`: the redo's run on the overlay, whose ➤ is told at the
    /// moment the profile's provider takes the post-processing over from
    /// the server (`DictationState::redo_fell_back`), as a dictation's own
    /// post-processing tells it.
    fn post_process(
        &self,
        settings: &AppSettings,
        transcription: &str,
        post_process: bool,
        query: &ContextQuery,
        instruction: Option<&str>,
        sign: RedoSign,
    ) -> ProcessedTranscription;
    /// The newest recording session (`RecordingSessions::current`): a redo
    /// outside a dictation reads it before it looks whether a dictation
    /// runs, so that its look takes no pills of a dictation begun since
    /// (`DictationState::redo_run`).
    fn recording_session(&self) -> u64;
    /// A redo's new transcript is in, written as `written` says (what the
    /// transcription says a server had to do with it), and showed whether
    /// its check of the names asks somebody (`asks`): its cloud and ➤
    /// follow, on the run `sign` says (`DictationState::redo_name_check`).
    fn name_check_decided(
        &self,
        sign: RedoSign,
        asks: bool,
        written: Option<&crate::history_versions::StepServer>,
    );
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
    /// DanyWhere: adds the request of a post-processing that gave no text
    /// to the entry's failed requests, for History's line "Sent"
    /// (`HistoryManager::add_failed_request`).
    fn add_failed_request(
        &self,
        entry_id: i64,
        request: &crate::failed_request::FailedRequest,
    ) -> anyhow::Result<()>;
    /// DanyWhere: keeps `step` as the entry's last post-processing that
    /// gave no text, in the place of the one it kept
    /// (`HistoryManager::keep_failed_step`).
    fn keep_failed_step(
        &self,
        entry_id: i64,
        step: &crate::failed_step::FailedStep,
    ) -> anyhow::Result<()>;
    /// DanyWhere: the collected context's pieces entry `entry_id` keeps,
    /// those that went along with its dictation, in their order
    /// (`HistoryManager::entry_pieces`); none when it keeps none or they
    /// can't be read.
    fn entry_pieces(&self, entry_id: i64) -> Vec<crate::collected_context::ContextPiece>;
    /// DanyWhere: the text pieces entry `entry_id`'s dictation put in with
    /// what was spoken (`HistoryManager::entry_text_pieces`); none when it
    /// had none or they can't be read.
    fn entry_text_pieces(&self, _entry_id: i64) -> crate::history_entry::EntryTextPieces {
        crate::history_entry::EntryTextPieces::default()
    }
    /// DanyWhere: stores `pieces` as entry `entry_id`'s text pieces in
    /// place of what it kept (`HistoryManager::record_entry_text_pieces`):
    /// after its recording was transcribed again, where they stand in the
    /// new transcript.
    fn record_entry_text_pieces(
        &self,
        _entry_id: i64,
        _pieces: &crate::history_entry::EntryTextPieces,
    ) -> anyhow::Result<()> {
        Ok(())
    }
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
    /// `text_pieces`: how many text pieces the request that made
    /// `post_processed` carried with what was spoken, for its step's line
    /// "Sent" (`VersionStep::text_pieces`).
    #[allow(clippy::too_many_arguments)]
    fn update_transcription(
        &self,
        entry_id: i64,
        transcription: String,
        post_processed: Option<String>,
        prompt: Option<String>,
        made_with: TranscribedWith,
        post_process_requested: bool,
        text_pieces: usize,
    ) -> anyhow::Result<()>;
}

/// Where a redo goes: the target profile, its values, the end it takes
/// there, and whether an instruction key was pressed during the
/// dictation's recording.
struct RedoTarget<'a> {
    id: &'a str,
    values: &'a ProfileValues,
    /// The settings the redo runs with: [`Self::values`] over the stored
    /// ones, read once when it starts; the overlay's sign asks with them.
    settings: &'a AppSettings,
    end: &'a EndKey,
    instruction_key: bool,
    /// Whether the dictation's transcript had a candidate of the word list
    /// check ([`MadeWith::misheard`]).
    misheard: bool,
    /// The dictation's session ([`MadeWith::session`]).
    session: Option<u64>,
    /// Whether a pause came before its instruction ([`MadeWith::pause`]).
    pause: bool,
    /// Whether it post-processes there: as the target's changed exit says
    /// where [`Self::carried`], else as its end's entry says.
    post_processes: bool,
    /// Whether an exit of the target's workflow a person changed decides
    /// it ([`ForInsert::carried`]), or the dictation's own end, which isn't
    /// there.
    carried: bool,
    /// How the dictation's recording ended, and whether it went on to a
    /// spoken instruction ([`MadeWith::choice`], [`MadeWith::spoken`]).
    choice: Option<crate::end_keys::EndChoice>,
    spoken: bool,
    /// The exit it ended through ([`MadeWith::ended_through`]).
    ended_through: Option<TakenExit>,
    /// Its run on the overlay, which hears whom its text goes to
    /// ([`RedoPorts::post_process`], [`RedoPorts::name_check_decided`]).
    sign: RedoSign,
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
    redo_for_insert(ports, entry, look, show, Within::Dictation, None)
}

/// Where a redo runs, for the overlay's signs (`server_sign::told`): at the
/// end of a dictation, whose run it takes the place of, its own audio the
/// cloud goes on saying where the redo sends none itself; outside one with
/// no dictation running, where only the redo's own audio counts; or outside
/// one while a dictation runs ("Paste Last Transcript" during a
/// recording). Outside a dictation's end it has a run of its own on the
/// board, beside any other, whose signs add up (`SignTold::redo`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Within {
    Dictation,
    Nothing,
    Beside,
}

/// A redo's own run on the board of signs, over when it is dropped
/// (`Surface::redo_sign_over`), also where the redo fails or panics.
struct RedoRun<'a> {
    surface: &'a dyn Surface,
    id: u64,
}

impl Drop for RedoRun<'_> {
    fn drop(&mut self) {
        self.surface.redo_sign_over(self.id);
    }
}

/// [`for_insert`], `within` a dictation or outside one; `session`: the
/// recording session that was the newest when the redo outside a dictation
/// looked whether one runs (`None` at a dictation's end, whose own session
/// it is).
fn redo_for_insert(
    ports: &dyn RedoPorts,
    entry: &HistoryEntry,
    look: &AppSettings,
    show: &dyn Fn(Working),
    within: Within,
    session: Option<u64>,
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
            other_profile: true,
            carried: None,
        });
    };
    // DanyWhere: a box's own end is the target's only where it is the one the
    // dictation took; another of its number isn't it.
    let there = crate::workflow::stored::followed(&settings, target_values.clone());
    let through = made.ended_through.as_ref();
    let is_there = !matches!(made.choice, Some(EndChoice::OfBox(_)))
        || find_end_taken(&there, &made.end.id, &made.end.shortcut, through).is_some();
    let mut target_end = end_in(&target_values, &made.end);
    if !is_there {
        target_end = made.end.clone();
    }
    // DanyWhere: after an instruction key a dictation post-processes
    // wherever it goes, with its spoken instruction, unless the target never
    // post-processes.
    let instruction_key = instruction_key_of(entry, Some(&made));
    // DanyWhere: the exit that stands for the dictation's end in the
    // target's workflow, where a person changed it, decides there as it
    // would decide a dictation's end: its own values, its prompt and what
    // goes along, whether it post-processes and how the text goes in.
    let its_exit = made.choice.as_ref().filter(|_| is_there);
    let exit = its_exit.and_then(|choice| {
        crate::dictation_snapshot::changed_exit(
            &settings,
            &target_values,
            choice,
            made.spoken,
            through,
        )
    });
    // Where the exit says nothing itself, the target's workflow's defaults.
    let defaults = crate::workflow::stored::defaults_for(&settings, &target_values);
    let listed = crate::end_steps::ExitSteps::of_end(&target_end, target_values.post_process_mode);
    let (target_values, target_end, carried) = match exit {
        Some(exit) => {
            let steps = exit.steps.clone();
            let taken = exit.over(listed).values_in(&target_values, &defaults);
            let post_processes =
                crate::dictation_snapshot::carried_post_processes(&steps, &taken.values);
            let end = crate::dictation_snapshot::end_as_exit(target_end, &taken, post_processes);
            (taken.values, end, Some(steps))
        }
        None => {
            let taken = listed.values_in(&target_values, &defaults);
            let end = crate::dictation_snapshot::end_taking_along(target_end, &taken);
            (target_values, end, None)
        }
    };
    let mut target_values = target_values;
    // Who recognizes it there, by the one rule a dictation's end follows; an end
    // that isn't there counts as one nobody chose.
    let asked = its_exit.unwrap_or(&EndChoice::AsSpoken);
    let model = model_at_end(&settings, &there, asked, made.spoken, through);
    target_values.selected_model = model.unwrap_or(there.selected_model);
    // Whether the target's end checks the names, by the one rule a
    // dictation's end follows (`word_list_check::names_checked`).
    let step = crate::dictation_snapshot::names_step(
        &settings,
        &target_values,
        match &made.choice {
            Some(choice) => End::Choice(choice),
            None => End::Id(&target_end.id),
        },
        made.spoken,
        through,
    );
    target_values.word_list_llm_check =
        crate::word_list_check::names_checked(step, target_values.word_list_llm_check);
    let mut target_post_processes = match &carried {
        Some(steps) => {
            crate::dictation_snapshot::carried_post_processes(steps, &target_values)
                && !crate::not_set_up_notice::stays_quiet(
                    &crate::app_profiles::with_values(&settings, Some(&target_values)),
                    instruction_key,
                    &target_end.id,
                )
        }
        None => post_processes_in(&settings, &target_values, instruction_key, &target_end),
    };
    // What the dictation's own exit decided, where a person changed it.
    let made_post_processed = made
        .post_processed
        .unwrap_or_else(|| post_processes_in(&settings, &made.values, instruction_key, &made.end));
    // Where its end isn't there, its text asks nobody it didn't ask as it was
    // dictated: no language model, and none about the names.
    if !is_there {
        target_post_processes &= made_post_processed;
        target_values.word_list_llm_check &= made.values.word_list_llm_check;
    }
    let from = redo_from_decided(
        &settings,
        (&made.values, &made.end),
        (&target_values, &target_end),
        made_post_processed,
        target_post_processes,
    );
    let from = with_word_list_check(from, &made, &target_values, target_post_processes);
    // A pause before the instruction isn't heard again: the redo
    // post-processes what the entry has (`MadeWith::pause`).
    let from = match from {
        RedoFrom::Transcription if made.pause => RedoFrom::PostProcessing,
        from => from,
    };
    let plan = plan(from, entry, target_post_processes);
    // DanyWhere: its text was asked for (`insert_now`): it goes in as it is,
    // with the target's values, and nothing is transcribed or asked again.
    let plan = match plan {
        // In the profile it was made with, by an end that has moved or gone.
        _ if !is_there && target_id == made.profile_id => RedoPlan::Keep,
        RedoPlan::PostProcess(_) | RedoPlan::Transcribe if crate::insert_now::asked() => {
            RedoPlan::Keep
        }
        plan => plan,
    };
    // The settings the redo runs with: the target profile's values over the
    // stored ones. The overlay's sign asks about the very same run.
    let run_settings = crate::app_profiles::with_values(&settings, Some(&target_values));
    // Its run on the board of signs: its dictation's at that one's end,
    // else one of its own, read in the session that was the newest when it
    // looked whether a dictation runs.
    let at_end = made.session.filter(|_| within == Within::Dictation);
    let session = session
        .or(at_end)
        .unwrap_or_else(|| ports.recording_session());
    let mut sign = RedoSign { run: None };
    // Its own run ends with the redo, however it ends.
    let mut own_run: Option<RedoRun<'_>> = None;
    if plan != RedoPlan::Keep {
        info!(
            "Inserting into {} (profile {target_id}), made with profile {}: {from:?} differs, {plan:?}",
            crate::app_profiles::logged_app(frontmost.as_deref()),
            made.profile_id
        );
        let audio = match (plan, within) {
            // The recording goes out again, with the target's model: within
            // a dictation it is the dictation's, outside one the redo's own.
            (RedoPlan::Transcribe, _) => Some(RunAudio {
                settings: &run_settings,
                dictation: within == Within::Dictation,
            }),
            // No audio of the redo's own: within a dictation the cloud goes
            // on saying what the dictation's did; beside one that runs, the
            // dictation's cloud shows with the redo's text.
            (_, Within::Dictation) => Some(RunAudio {
                settings: look,
                dictation: true,
            }),
            (_, Within::Nothing | Within::Beside) => None,
        };
        // Its text goes out with the target profile's settings, where it
        // post-processes.
        let run = SignRun {
            audio,
            text: &run_settings,
            post_process: Some(match plan {
                RedoPlan::PostProcess(_) => true,
                RedoPlan::Transcribe => target_post_processes,
                RedoPlan::Keep | RedoPlan::UseTranscription => false,
            }),
            // Only a redo that transcribes again has a check of its own.
            transcribed: plan != RedoPlan::Transcribe,
        };
        let profile = crate::app_profiles::dictation_overlay_profile(
            &settings,
            &target_id,
            &crate::profiles::default_profile_name(&settings),
        );
        sign.run = match (at_end, within) {
            (Some(session), _) => ports
                .surface()
                .redo_at_end_sign(session, look, profile, run),
            (None, within) => {
                // Beside a dictation that runs, its profile stays; the
                // signs of both add up.
                let outside = (within != Within::Beside).then_some(look);
                let id = ports.surface().redo_sign(session, outside, profile, run);
                own_run = id.map(|id| RedoRun {
                    surface: ports.surface(),
                    id,
                });
                id
            }
        };
    }
    let target = RedoTarget {
        id: &target_id,
        values: &target_values,
        settings: &run_settings,
        end: &target_end,
        instruction_key,
        misheard: made.misheard,
        session: made.session,
        pause: made.pause,
        post_processes: target_post_processes,
        carried: carried.is_some() || !is_there,
        choice: made.choice.clone(),
        spoken: made.spoken,
        ended_through: made.ended_through.clone(),
        sign,
    };
    let (text, post_process_failure) = run(ports, entry, &target, plan, show);
    // An instruction alone has no transcript a failed redo could fall back
    // to: an empty text would go in over what is selected there. What the
    // dictation came to stays, and nothing is said of the redo's failure.
    let (text, post_process_failure) = match text {
        Some(text) if text.trim().is_empty() => (None, None),
        text => (text, post_process_failure),
    };
    drop(own_run);
    Some(ForInsert {
        text,
        values: target_values,
        end: target_end,
        post_process_failure,
        other_profile: target_id != made.profile_id,
        carried,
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
    // The session first: a dictation that begins right after the look
    // whether one runs has a session of its own, whose overlay the redo
    // leaves alone.
    let session = ports.recording_session();
    // A dictation that runs keeps its signs.
    let within = if ports.surface().dictation_in_progress() {
        Within::Beside
    } else {
        Within::Nothing
    };
    let insert = redo_for_insert(ports, entry, &look, &show, within, Some(session))?;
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

/// Carries out `plan` for `entry` with the target profile's settings
/// (`target.settings`, its values over the stored settings, read when the
/// redo started); returns the new text, if any,
/// and why its post-processing failed, if it did.
fn run(
    ports: &dyn RedoPorts,
    entry: &HistoryEntry,
    target: &RedoTarget<'_>,
    plan: RedoPlan,
    show: &dyn Fn(Working),
) -> (Option<String>, Option<PostProcessFailure>) {
    let redone = |misheard: bool| MadeWith {
        entry_id: entry.id,
        profile_id: target.id.to_string(),
        values: target.values.clone(),
        end: target.end.clone(),
        instruction_key: target.instruction_key,
        misheard,
        session: target.session,
        pause: target.pause,
        choice: target.choice.clone(),
        spoken: target.spoken,
        ended_through: target.ended_through.clone(),
        post_processed: target.carried.then_some(target.post_processes),
    };
    match plan {
        RedoPlan::Keep => (None, None),
        // DanyWhere: with the entry's text pieces, as its dictation put them
        // in.
        // An instruction alone has no transcript: its pieces, untouched by
        // a profile that doesn't post-process, aren't what the dictation
        // came to, which goes in instead, and they stay collected.
        RedoPlan::UseTranscription => (
            Some(if transcript_text(entry).trim().is_empty() {
                String::new()
            } else {
                ports
                    .entry_text_pieces(entry.id)
                    .text_with(transcript_text(entry))
            }),
            None,
        ),
        RedoPlan::PostProcess(where_to) => {
            show(Working::PostProcessing);
            let transcription = transcript_text(entry);
            // DanyWhere: the text pieces go in with what was spoken; where
            // post-processing fails, what was spoken goes in alone.
            let text = ports.entry_text_pieces(entry.id).text_with(transcription);
            match post_process_again(ports, target, entry, &text, where_to) {
                Ok(Some(text)) => {
                    // Its transcript stays the one it had.
                    ports.remember(redone(target.misheard));
                    (Some(text), None)
                }
                // DanyWhere: the text was asked for before the answer came
                // (`insert_now`): the one the dictation came to goes in.
                Ok(None) => (None, None),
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
            let (post_process, with_context) =
                post_processing_after_transcribing_again(target.post_processes, target.end);
            match transcribe_again(
                ports,
                target.settings,
                entry,
                (post_process, with_context),
                target.end,
                show,
                target.sign,
            ) {
                Ok(TranscribedAgain {
                    text,
                    failure,
                    misheard,
                }) => {
                    ports.remember(redone(misheard));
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

/// DanyWhere: whether a redo that transcribes a dictation again for a
/// profile where it ends with `target_end` post-processes the new
/// transcript: `post_process`, as the dictation decides there
/// ([`post_processes_in`], with whether an instruction key was pressed
/// during its recording, or the steps of the exit a person changed there,
/// `dictation_snapshot::carried_post_processes`), so never in a profile
/// set to "never", spoken instruction or not; and whether earlier
/// dictations go along as context (only then, and as the end says).
fn post_processing_after_transcribing_again(
    post_process: bool,
    target_end: &EndKey,
) -> (bool, bool) {
    (post_process, post_process && target_end.send_context)
}

/// Post-processes `transcription` with the settings of `target`, as it ends
/// with its end there: with earlier dictations as context if the end sends
/// context, and with the end's prompt in a spoken instruction's place;
/// stores the result as `where_to` says. Errors with the reason when no
/// text came out; a result that can't be stored fails for no known reason.
/// `None`: the dictation's text was asked for before the answer came
/// (`insert_now`).
fn post_process_again(
    ports: &dyn RedoPorts,
    target: &RedoTarget<'_>,
    entry: &HistoryEntry,
    transcription: &str,
    where_to: PostProcessTarget,
) -> Result<Option<String>, PostProcessFailure> {
    let (settings, end, profile_id, sign) = (target.settings, target.end, target.id, target.sign);
    let with_context = end.send_context;
    // DanyWhere: the entry's collected context, and the selection an entry
    // from a build before kept, as the target's end says.
    let query = crate::dictation_context::redo_query(
        entry,
        entry.window_context.word_replacements.clone(),
        with_context,
    )
    .with_pieces(pieces_for(ports, entry, end))
    // DanyWhere: the parts of its text, each by itself, as its dictation
    // sent them.
    .with_text_parts(
        ports
            .entry_text_pieces(entry.id)
            .parts_with(transcript_text(entry)),
    );
    // DanyWhere: the dictation's spoken instruction goes along, after the
    // prompt of the end it takes in the target (`end_steps`).
    let instruction = instruction_of(entry);
    let request = crate::end_steps::request_instruction(
        end,
        &settings.post_process_prompts,
        transcription,
        instruction,
    );
    let processed = ports.post_process(
        settings,
        transcription,
        true,
        &query,
        request.as_deref(),
        sign,
    );
    let selection_went =
        crate::dictation_context::kept_selection_went(&query, &processed.pieces_sent);
    // DanyWhere: whom a request that gave no text went to, for History's
    // line "Sent" (`failed_request`).
    keep_failed_request(ports, entry.id, &processed, Some(profile_id));
    if processed.let_go {
        return Ok(None);
    }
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
                    .in_profile(&ports.stored_settings().profiles, profile_id)
                    .with_text_pieces(ports.entry_text_pieces(entry.id).pieces.len()),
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
    if selection_went {
        if let Err(e) = ports.mark_selection_sent(entry.id) {
            warn!("Failed to mark the entry's selection as sent: {e}");
        }
    }
    Ok(Some(text))
}

/// DanyWhere: keeps the request of `processed`, a post-processing of entry
/// `entry_id` that gave no text, in its failed requests, as the dictation's
/// own (`failed_request`), and its step as the entry's last failed one
/// (`failed_step`), in the profile `profile_id` where it ran in one.
fn keep_failed_request(
    ports: &dyn RedoPorts,
    entry_id: i64,
    processed: &ProcessedTranscription,
    profile_id: Option<&str>,
) {
    if let Some(request) = processed.failed_request() {
        if let Err(e) = ports.add_failed_request(entry_id, request) {
            warn!("Failed to keep where the failed post-processing of entry {entry_id} went: {e}");
        }
    }
    if let Some(step) = processed
        .post_process_failure
        .as_ref()
        .and(processed.post_process_failed_step.clone())
    {
        let step = match profile_id {
            Some(id) => step.in_profile(&ports.stored_settings().profiles, id),
            None => step,
        };
        if let Err(e) = ports.keep_failed_step(entry_id, &step.from_history()) {
            warn!("Failed to keep the failed post-processing of entry {entry_id}: {e}");
        }
    }
}

/// What transcribing an entry again for another profile gave.
struct TranscribedAgain {
    /// The text to insert.
    text: String,
    /// Why its post-processing failed, if it did.
    failure: Option<PostProcessFailure>,
    /// Whether the new transcript had a candidate of the word list check
    /// ([`MadeWith::misheard`]).
    misheard: bool,
}

/// Transcribes the entry's recording again with `settings`, the target
/// profile's (loading its model), treats the word lists' names in it as a
/// dictation does (`word_list_check::Names`: the check where it is
/// wanted), post-processes the
/// result if `post_process` (with context if `with_context`, and with the
/// prompt of `end`, the end it takes there), and stores both as
/// "Transcribe Again" does.
fn transcribe_again(
    ports: &dyn RedoPorts,
    settings: &AppSettings,
    entry: &HistoryEntry,
    (post_process, with_context): (bool, bool),
    end: &EndKey,
    show: &dyn Fn(Working),
    sign: RedoSign,
) -> anyhow::Result<TranscribedAgain> {
    let samples = ports.recording_samples(entry)?;
    if samples.is_empty() {
        anyhow::bail!("the recording has no audio");
    }
    // DanyWhere: a server that got the recording and gave no text still got
    // it: History's line "Sent" names it (`sent_recording`).
    let keep_recording = |server: Option<crate::history_versions::StepServer>| {
        let at = chrono::Utc::now().timestamp();
        if let Some(request) = crate::sent_recording::request_of(server, at, false) {
            if let Err(e) = ports.add_failed_request(entry.id, &request) {
                warn!(
                    "Failed to keep where the recording of entry {} went: {e}",
                    entry.id
                );
            }
        }
    };
    // DanyWhere: the text pieces the entry's dictation put in with what was
    // spoken, which stay its own: the recording is heard again in the
    // parts they cut it into, at the samples its dictation cut it
    // (`heard_again`).
    let text_pieces = ports.entry_text_pieces(entry.id);
    let heard = crate::heard_again::hear(
        samples,
        &text_pieces,
        &mut |part| ports.transcribe(part, settings).map(Some),
        &|| false,
    );
    let crate::heard_again::HeardAgain {
        transcription: transcribed,
        mut parts,
        places,
    } = match heard {
        Ok(Some(heard)) => heard,
        Ok(None) => anyhow::bail!("the transcription was cancelled"),
        Err(error) => {
            let (error, server) = crate::sent_recording::RecordingSent::split(error);
            keep_recording(server);
            return Err(error);
        }
    };
    let Transcription {
        text,
        language,
        mut word_replacements,
        model_id,
        takes_vocabulary,
        server,
    } = transcribed;
    if text_pieces.heard_nothing_stops(&text, &entry.transcription_text) {
        keep_recording(server);
        anyhow::bail!("the recording contains no speech for this profile");
    }
    let names = crate::word_list_check::Names::of(
        settings,
        &text,
        takes_vocabulary,
        post_process,
        &crate::word_list_check::ServerSide::of(ports.server_offer(), server.as_ref()),
    );
    // The cloud is the transcript's now, and ➤ said that the check may go;
    // it follows whom it asks.
    ports.name_check_decided(sign, names.checks(), server.as_ref());
    if names.checks() {
        // The check shows as post-processing does, as in a dictation.
        show(Working::PostProcessing);
    }
    // A redo is never cut short itself: "Insert" and a cancel end its waits
    // (`insert_now`), and a cancelled dictation's text then doesn't go in.
    let mut check_sent = None;
    // DanyWhere: the names it confirms replaced in each part too.
    let checked = crate::word_list_check::settle_waiting_in_parts(
        ports,
        settings,
        &names,
        text,
        &mut parts,
        &mut word_replacements,
        &|| false,
        &mut check_sent,
    );
    // DanyWhere: the check's request, which no step keeps.
    if let Some(request) = &check_sent {
        if let Err(e) = ports.add_failed_request(entry.id, request) {
            warn!(
                "Failed to keep where the word list check of entry {} went: {e}",
                entry.id
            );
        }
    }
    let Some(text) = checked else {
        anyhow::bail!("the word list check was cancelled");
    };
    if let [part] = parts.as_mut_slice() {
        part.text = text.clone();
    }
    let transcription = Transcription {
        text,
        language,
        word_replacements,
        model_id,
        takes_vocabulary,
        server,
    };
    // DanyWhere: the text was asked for during the check (`insert_now`):
    // the new transcript is the last finished one.
    let post_process = post_process && !crate::insert_now::asked();
    if post_process {
        show(Working::PostProcessing);
    }
    // DanyWhere: the text with its pieces, each where its dictation had it,
    // where the transcript alone went.
    let joined = text_pieces.text_with_parts(&parts);
    // DanyWhere: with the language the new transcription names.
    let query = crate::dictation_context::redo_query(
        entry,
        transcription.word_replacements.clone(),
        with_context,
    )
    .with_dictation_language(
        transcription
            .language
            .as_ref()
            .and_then(|decision| decision.language.clone()),
    )
    .with_pieces(if post_process {
        pieces_for(ports, entry, end)
    } else {
        Vec::new()
    })
    // DanyWhere: the parts of its text, each by itself, with the new
    // transcript in the parts it was heard in.
    .with_text_parts(text_pieces.parts_of(&parts));
    // DanyWhere: the dictation's spoken instruction goes along, after the
    // prompt of the end it takes in the target when it post-processes
    // (`end_steps`).
    let request = if post_process {
        crate::end_steps::request_instruction(
            end,
            &settings.post_process_prompts,
            &joined,
            instruction_of(entry),
        )
    } else {
        instruction_of(entry).map(str::to_string)
    };
    let processed = ports.post_process(
        settings,
        &joined,
        post_process,
        &query,
        request.as_deref(),
        sign,
    );
    let selection_went =
        crate::dictation_context::kept_selection_went(&query, &processed.pieces_sent);
    keep_failed_request(ports, entry.id, &processed, None);
    // DanyWhere: the pieces its request carried, where it gave a text.
    let pieces_carried = if processed.post_processed_text.is_some() {
        text_pieces.pieces.len()
    } else {
        0
    };
    ports.update_transcription(
        entry.id,
        transcription.text.clone(),
        processed.post_processed_text,
        processed.post_process_prompt,
        TranscribedWith {
            language: transcription.language,
            model: transcription.model_id,
            server: transcription.server,
        },
        post_process && !processed.let_go,
        pieces_carried,
    )?;
    // DanyWhere: its pieces where they stand in the new transcript.
    if !text_pieces.is_empty() {
        let placed = text_pieces
            .clone()
            .placed(&places, &parts, &transcription.text);
        if let Err(e) = ports.record_entry_text_pieces(entry.id, &placed) {
            warn!("Failed to store where the entry's text pieces stand: {e}");
        }
    }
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
    if selection_went {
        if let Err(e) = ports.mark_selection_sent(entry.id) {
            warn!("Failed to mark the entry's selection as sent: {e}");
        }
    }
    Ok(TranscribedAgain {
        // DanyWhere: a post-processing that failed puts in what was spoken
        // alone, without the pieces.
        text: if processed.post_process_failure.is_some() && !text_pieces.is_empty() {
            transcription.text
        } else {
            processed.final_text
        },
        failure: processed.post_process_failure,
        misheard: names.misheard(),
    })
}

pub mod on_its_way;

/// A [`RedoPorts`] for tests.
#[cfg(any(test, feature = "test-support"))]
pub mod testing;

#[cfg(test)]
mod tests;
