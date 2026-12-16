//! Versions of a History entry (DanyWhere): a stack of texts. The speech
//! model's transcription is one version; every post-processing (✨) and every
//! edit the user saves as new (✎) puts another one on top. The top version is
//! what the entry "is": what History shows by default, what is copied, pasted
//! again and sent along as context.
//!
//! One rule makes every version (user, 2026-11-19, H1): post-processing any
//! version, saving an edit of any version as new, and transcribing again put
//! their result on top; nothing is deleted on the way. Only the top version
//! can be changed in place. All versions are alike (H3): any can be moved
//! anywhere and deleted, the transcription included, as long as one is left,
//! and nothing asks first (H4). A version doesn't remember which one it was
//! made from (H7), but it keeps its steps (who, when, with which prompt).
//!
//! Storage. While the column `versions` is NULL, the stack is derived from
//! the columns of before (see [`StackColumns`]), so a dictation needs no
//! change to Handy's code: one with post-processing is [transcription, ✨].
//! DanyWhere 0.2 stored the versions above the transcription as a JSON array,
//! the transcription itself in `transcription_text`; that is still read. Once
//! anything changes a stack, the whole stack is stored as `{"stack": [...]}`
//! and Handy's columns follow it, so that a deleted text stays nowhere:
//!
//! - `transcription_text` holds the entry's transcript, the version the
//!   speech model made last ([`transcript_index`]). When the user deleted
//!   every transcription it holds the top version's text instead, so Handy's
//!   checks for an entry with text still hold. Code that needs the transcript
//!   finds it by its step, never by its position ([`transcript`]).
//! - `post_processed_text` and `post_process_prompt` keep the latest
//!   post-processing only while the stack still has its text.
//! - the corrections from before versions are cleared: the stack holds what
//!   is left of them.
//!
//! Two things still replace versions, both outside History's buttons and
//! only while the stack is still the one a dictation made (`profile_redo`,
//! the redo of a dictation for the application it goes into): Handy's
//! `update_transcription` starts the stack anew, and the redo's
//! post-processing replaces the dictation's own ([`PostProcessTarget`]).
//!
//! The stacks are read and written in the database by the adapter
//! `managers::history_stack` (layer rework, strand W4b); this module
//! decides what they hold.

use std::borrow::Cow;
use std::fmt;

use anyhow::Result;
use log::warn;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::history_entry::HistoryEntry;
use crate::language_decision::LanguageDecision;

/// Who made a version, or one step of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum VersionAuthor {
    /// The speech model.
    Transcription,
    /// Post-processing.
    Ai,
    /// The user, editing it in History.
    User,
}

/// One change that made a version what it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct VersionStep {
    pub by: VersionAuthor,
    /// Unix milliseconds; None where it isn't known (steps from before
    /// versions existed that happened after the entry was made).
    pub at: Option<i64>,
    /// For an AI step: the prompt's name, when known.
    pub prompt_name: Option<String>,
    /// DanyWhere: for a transcription step, the id of the speech model that
    /// made it; for an AI step, the id of the language model it was sent to
    /// (the provider's model as set up). `None` where it isn't known (before
    /// it was recorded). Left out of the column when `None`, so stacks
    /// stored without it read the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// DanyWhere: for an AI step, whether it ran with the instruction
    /// spoken for the dictation (`HistoryEntry::spoken_instruction`); History
    /// names the step "… + spoken instruction". Left out of the column when
    /// false. An instruction typed in History leaves it false and is only in
    /// [`Self::instruction`].
    // `default` last: specta reads the attributes in order, and only
    // `default` makes the field optional in `bindings.ts`, as it is.
    #[serde(skip_serializing_if = "is_false", default)]
    pub spoken_instruction: bool,
    /// DanyWhere: for an AI step, every prompt it ran with, in order, with
    /// its text as it was sent then, so History can show what made a
    /// version after the prompt was changed or deleted (user, 2026-11-29).
    /// Empty before it was recorded, and for a step with an instruction
    /// alone; [`Self::prompt_name`] still names them.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub prompts: Vec<StepPrompt>,
    /// DanyWhere: for an AI step, the profile it ran in, as it was named
    /// then; `None` before it was recorded.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub profile: Option<StepProfile>,
    /// DanyWhere: for an AI step, the id of the provider it was sent to;
    /// `None` before it was recorded.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub provider: Option<String>,
    /// DanyWhere: for an AI step, the instruction it ran with, as sent: the
    /// one spoken for the dictation ([`Self::spoken_instruction`]) or one
    /// typed in History; `None` without one, or before it was recorded.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub instruction: Option<String>,
    /// DanyWhere: for an AI step, the selected text it ran with, and what
    /// for (`selected_text`); `None` without one, or before it was
    /// recorded. Left out of the column when `None`.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub selection: Option<crate::prompt_frame::SelectionUse>,
    /// DanyWhere: for an AI step, the request it sent to the language
    /// model, word for word (user, 2026-12-06); `None` before it was
    /// recorded. Left out of the column when `None`.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub request: Option<SentRequest>,
    /// DanyWhere: what a DanyWhere server had to do with the step, kept for
    /// every step made while a server was set: whether it computed the step,
    /// and why this computer did where it didn't. `None` for a step made
    /// without a server set, or before it was recorded. Left out of the
    /// column when `None`, so stacks stored without it read the same.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub server: Option<StepServer>,
    /// DanyWhere: an AI step History or the redo added later, which says
    /// nothing of the dictation's own; false for steps kept before this.
    #[serde(skip_serializing_if = "is_false", default)]
    pub added_later: bool,
    /// DanyWhere: the dictation's own AI step it took the place of (`replaced`).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    #[specta(type = VersionStep)] // the exporter finds no end in an Option of itself
    pub replaced: Option<Box<VersionStep>>,
}

/// DanyWhere: a DanyWhere server's part in a step ([`VersionStep::server`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StepServer {
    /// The server's name as its operator set it, as the app knew it then;
    /// `None` when no session had told it yet (and left out of the column).
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub name: Option<String>,
    /// Whether the server computed the step, or why this computer did.
    pub part: ServerPart,
    /// Whether what the step was made from reached the server (a
    /// recording's audio, a request): always when it computed the step, and
    /// when it got it and this computer computed it all the same.
    // `default` last, as for `VersionStep::spoken_instruction`.
    #[serde(skip_serializing_if = "is_false", default)]
    pub sent: bool,
    /// Whether the job the server got carried the profile's API key: a job
    /// to hand on to the profile's provider that reached the server, whether
    /// the server handed it on or didn't get it done. Never for a model of
    /// the server's own, and never for a recording. Left out of the column
    /// when false: a step stored before this was kept reads as keyless.
    #[serde(skip_serializing_if = "is_false", default)]
    pub with_key: bool,
    /// Whether [`Self::sent`] isn't sure: a session took the job and lost
    /// the connection before an answer. An older build reads it as sent.
    #[serde(skip_serializing_if = "is_false", default)]
    pub unsure: bool,
}

/// DanyWhere: a DanyWhere server's part in a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ServerPart {
    /// The server computed the step.
    Ran,
    /// This computer did: there was no session with the server.
    Unreachable,
    /// This computer did: the server took it and didn't get it done.
    Failed,
    /// This computer did: the server is there and doesn't offer the model.
    NotOffered,
    /// This computer did, unasked: by what it runs with (a model file of
    /// the user's, a compute device named for it).
    NotAsked,
}

impl StepServer {
    /// The server `name` computed the step.
    pub fn ran(name: Option<String>) -> Self {
        Self {
            name,
            part: ServerPart::Ran,
            sent: true,
            with_key: false,
            unsure: false,
        }
    }

    /// This computer computed the step although the server `name` was set,
    /// as `part` says; `sent`: the server got what it was made from.
    pub fn here(name: Option<String>, part: ServerPart, sent: bool) -> Self {
        Self {
            name,
            part,
            sent,
            with_key: false,
            unsure: false,
        }
    }

    /// The same step of a job the server may have got ([`Self::unsure`]).
    pub fn sent_unsure(self) -> Self {
        Self {
            unsure: self.sent,
            ..self
        }
    }

    /// The same step of a post-processing whose job was one to hand on to
    /// the profile's provider (`to_hand_on`): such a job carries the
    /// profile's API key, so the key went to the server if the job did
    /// (`with_key`); a job for a model of the server's own carries none.
    pub fn of_a_job(self, to_hand_on: bool) -> Self {
        Self {
            with_key: to_hand_on && self.sent,
            ..self
        }
    }

    /// What the step of a transcription says whose runs (its pieces) say
    /// `runs`, each for itself; `None` where none of them was made with a
    /// server set. The server computed the step when it computed every
    /// piece; else this computer did, for the reason of the first piece it
    /// computed, and the server got something as soon as it got one piece.
    pub fn of_runs(runs: impl IntoIterator<Item = Option<Self>>) -> Option<Self> {
        let runs: Vec<Option<Self>> = runs.into_iter().collect();
        if runs.iter().all(Option::is_none) {
            return None;
        }
        let name = runs.iter().flatten().find_map(|run| run.name.clone());
        let sent = runs.iter().flatten().any(|run| run.sent);
        let here = runs
            .iter()
            .flatten()
            .map(|run| run.part)
            .find(|part| *part != ServerPart::Ran)
            // A piece made before a server was set was none of its.
            .or_else(|| {
                runs.iter()
                    .any(Option::is_none)
                    .then_some(ServerPart::NotAsked)
            });
        Some(match here {
            None => Self::ran(name),
            Some(part) => Self::here(name, part, sent),
        })
    }

    /// `place`, the step of a recording's transcription, once the recording
    /// also went to a server for its preview: the server got the audio,
    /// whoever wrote the text. A step that says nothing of a server says
    /// from then on that one got the audio and wasn't asked for the text.
    pub fn heard_by_a_server(place: Option<Self>) -> Option<Self> {
        Some(match place {
            Some(place) => Self {
                sent: true,
                ..place
            },
            None => Self::here(None, ServerPart::NotAsked, true),
        })
    }
}

/// DanyWhere: the request an AI step sent, as it went out (user, 2026-12-06).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct SentRequest {
    /// The system message; `None` when everything went in one message.
    pub system: Option<String>,
    /// The user message, or the one message.
    pub user: String,
    /// The earlier entries that went along as context; empty without.
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub context_entry_ids: Vec<i64>,
}

/// DanyWhere: a prompt an AI step ran with, as it was then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StepPrompt {
    pub name: String,
    /// Its text, as it went into the request.
    pub text: String,
}

/// DanyWhere: the profile an AI step ran in, as it was then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct StepProfile {
    pub id: String,
    /// Its name then; empty for a profile without one (the defaults in a
    /// store from before them, shown translated).
    pub name: String,
}

/// DanyWhere: what made an AI step, beyond its prompt's name and its time
/// (see the fields of [`VersionStep`] of the same names), the request it
/// sent included.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AiStepDetails {
    pub prompts: Vec<StepPrompt>,
    pub profile: Option<StepProfile>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub instruction: Option<String>,
    pub selection: Option<crate::prompt_frame::SelectionUse>,
    pub request: Option<SentRequest>,
    /// What a DanyWhere server had to do with it (`post_process_place`):
    /// it ran the step, or it was to and this computer did. `None`: no
    /// server was to run it.
    pub server: Option<StepServer>,
}

impl AiStepDetails {
    /// The details with the profile `id` of `profiles`, as it is named now.
    pub fn in_profile(mut self, profiles: &[crate::profiles::Profile], id: &str) -> Self {
        self.profile = Some(StepProfile {
            id: id.to_string(),
            name: profiles
                .iter()
                .find(|profile| profile.id == id)
                .map(|profile| profile.name.clone())
                .unwrap_or_default(),
        });
        self
    }
}

/// For serde: a flag that is off is left out.
fn is_false(flag: &bool) -> bool {
    !*flag
}

/// One version of an entry's text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct HistoryVersion {
    pub text: String,
    /// What made it, oldest first; never empty.
    pub steps: Vec<VersionStep>,
}

/// What saving an edited version does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SaveVersionMode {
    /// The top version gets the new text and one more step.
    Replace,
    /// The new text is a new version on top.
    New,
}

/// Why a stack can't change as asked. The commands return its
/// [`code`](VersionError::code).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VersionError {
    /// A version can't be empty.
    Blank,
    /// The entry has no version with that number.
    NoSuchVersion,
    /// Only the top version is changed in place; an edit of a version below
    /// it is saved as a new version on top.
    NotTop,
    /// The entry's only version can't be deleted; deleting the entry can.
    LastVersion,
}

impl VersionError {
    pub fn code(self) -> &'static str {
        match self {
            VersionError::Blank => "blank",
            VersionError::NoSuchVersion => "no_such_version",
            VersionError::NotTop => "not_top",
            VersionError::LastVersion => "last_version",
        }
    }
}

impl fmt::Display for VersionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl std::error::Error for VersionError {}

impl VersionStep {
    pub fn new(by: VersionAuthor, at: Option<i64>) -> Self {
        Self {
            by,
            at,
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
            added_later: false,
            replaced: None,
        }
    }

    /// DanyWhere: the AI step of `result`, made at `at`.
    pub fn ai(at: Option<i64>, result: &PostProcessed) -> Self {
        let mut step = Self::new(VersionAuthor::Ai, at);
        step.prompt_name = result.prompt_name.clone();
        step.spoken_instruction = result.spoken_instruction;
        step.describe(&result.details);
        step
    }

    /// DanyWhere: gives the step `details`.
    fn describe(&mut self, details: &AiStepDetails) {
        self.prompts = details.prompts.clone();
        self.profile = details.profile.clone();
        self.provider = details.provider.clone();
        self.model = details.model.clone();
        self.instruction = details.instruction.clone();
        self.selection = details.selection;
        self.request = details.request.clone();
        self.server = details.server.clone();
    }
}

impl HistoryVersion {
    /// A transcription as the speech model `model` (its id, when known)
    /// wrote it at `at` (Unix milliseconds, when known).
    pub fn transcribed_by(text: &str, at: Option<i64>, model: Option<&str>) -> Self {
        let mut step = VersionStep::new(VersionAuthor::Transcription, at);
        step.model = model.map(str::to_string);
        Self::made_of(text, step)
    }

    /// A transcription by a model not known, for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn transcribed(text: &str, at: Option<i64>) -> Self {
        Self::transcribed_by(text, at, None)
    }

    /// A transcription without a time, for tests.
    #[cfg(any(test, feature = "test-support"))]
    pub fn transcription(text: &str) -> Self {
        Self::transcribed(text, None)
    }

    fn made_of(text: &str, step: VersionStep) -> Self {
        Self {
            text: text.to_string(),
            steps: vec![step],
        }
    }

    /// Whether `by` made it (its first step).
    pub fn made_by(&self, by: VersionAuthor) -> bool {
        self.steps.first().is_some_and(|step| step.by == by)
    }

    /// Whether the user changed it, in any step.
    pub fn edited_by_user(&self) -> bool {
        self.steps.iter().any(|step| step.by == VersionAuthor::User)
    }
}

/// `text` unless it is blank.
fn non_blank(text: Option<&str>) -> Option<&str> {
    text.filter(|text| !text.trim().is_empty())
}

/// The column `versions` as stored.
#[derive(Deserialize)]
#[serde(untagged)]
enum Stored {
    /// The whole stack, bottom to top.
    Whole { stack: Vec<HistoryVersion> },
    /// DanyWhere 0.2's: the versions above `transcription_text`.
    Above(Vec<HistoryVersion>),
}

/// The whole stack as the column stores it.
#[derive(Serialize)]
struct WholeStack<'a> {
    stack: &'a [HistoryVersion],
}

/// The columns an entry's stack is read from.
#[derive(Clone, Copy, Debug, Default)]
pub struct StackColumns<'a> {
    pub transcription: &'a str,
    /// The stack as stored; `None` (NULL): derived from the rest.
    pub versions: Option<&'a str>,
    /// The user's correction of the transcription, from before versions.
    pub transcription_correction: Option<&'a str>,
    pub post_processed: Option<&'a str>,
    /// The user's correction of the post-processing, from before versions.
    pub post_processed_correction: Option<&'a str>,
    /// The transcription's correction the post-processing was made from.
    pub from_correction: Option<&'a str>,
    /// When the entry was made (Unix milliseconds): the time of the steps
    /// derived without one that happened then, the transcription and a
    /// dictation's own post-processing.
    pub made_at: Option<i64>,
    /// A transcribed file's entry, whose post-processing may have come later.
    pub is_file: bool,
    /// The id of the speech model that made `transcription`, when known.
    pub transcription_model: Option<&'a str>,
}

impl<'a> StackColumns<'a> {
    /// The transcription of `transcription_text`.
    fn transcription_version(&self) -> HistoryVersion {
        HistoryVersion::transcribed_by(self.transcription, self.made_at, self.transcription_model)
    }

    /// The versions above the transcription of an entry from before
    /// versions existed, oldest first, with when they were made where that
    /// is known: with a post-processing, the correction it was made from (if
    /// any), the post-processing (✨) and its correction (if any); without
    /// one, the transcription's correction (if any). A correction of the
    /// transcription the post-processing was not made from fits no stack,
    /// so it is left out. Blank texts count as none. A dictation's own
    /// post-processing ran when it was made; one made from a correction came
    /// later, as may a file's.
    fn derived(&self) -> Vec<(VersionAuthor, &'a str, Option<i64>)> {
        let mut versions = Vec::new();
        match non_blank(self.post_processed) {
            Some(post_processed) => {
                let from = non_blank(self.from_correction);
                if let Some(from) = from {
                    versions.push((VersionAuthor::User, from, None));
                }
                let at = if from.is_none() && !self.is_file {
                    self.made_at
                } else {
                    None
                };
                versions.push((VersionAuthor::Ai, post_processed, at));
                if let Some(correction) = non_blank(self.post_processed_correction) {
                    versions.push((VersionAuthor::User, correction, None));
                }
            }
            None => {
                if let Some(correction) = non_blank(self.transcription_correction) {
                    versions.push((VersionAuthor::User, correction, None));
                }
            }
        }
        versions
    }

    /// The column `versions` as stored; `None` when it is NULL or can't be
    /// read.
    fn stored(&self) -> Option<Stored> {
        let json = self.versions?;
        match serde_json::from_str(json) {
            Ok(stored) => Some(stored),
            Err(e) => {
                warn!("Ignoring the stored versions of a History entry: {e}");
                None
            }
        }
    }

    /// The whole stack, bottom to top.
    pub fn versions(&self) -> Vec<HistoryVersion> {
        match self.stored() {
            Some(Stored::Whole { stack }) if !stack.is_empty() => stack,
            Some(Stored::Whole { .. }) => vec![self.transcription_version()],
            Some(Stored::Above(above)) => std::iter::once(self.transcription_version())
                .chain(above)
                .collect(),
            None => {
                std::iter::once(self.transcription_version())
                    .chain(self.derived().into_iter().map(|(by, text, at)| {
                        HistoryVersion::made_of(text, VersionStep::new(by, at))
                    }))
                    .collect()
            }
        }
    }

    /// The texts of [`Self::versions`], copied only when they are stored.
    pub fn texts(&self) -> Vec<Cow<'a, str>> {
        match self.stored() {
            Some(Stored::Whole { stack }) if !stack.is_empty() => {
                stack.into_iter().map(|v| Cow::Owned(v.text)).collect()
            }
            Some(Stored::Whole { .. }) => vec![Cow::Borrowed(self.transcription)],
            Some(Stored::Above(above)) => std::iter::once(Cow::Borrowed(self.transcription))
                .chain(above.into_iter().map(|v| Cow::Owned(v.text)))
                .collect(),
            None => std::iter::once(Cow::Borrowed(self.transcription))
                .chain(self.derived().into_iter().map(|(_, t, _)| Cow::Borrowed(t)))
                .collect(),
        }
    }
}

/// The stack of an entry just made at `made_at` (Unix milliseconds) by the
/// speech model `model`, as reading it back gives it.
pub fn versions_of_new_entry(
    transcription: &str,
    post_processed: Option<&str>,
    made_at: Option<i64>,
    model: Option<&str>,
) -> Vec<HistoryVersion> {
    StackColumns {
        transcription,
        post_processed,
        made_at,
        transcription_model: model,
        ..Default::default()
    }
    .versions()
}

/// DanyWhere: names the prompt `prompt_name` in the ✨ steps of a new
/// entry's `versions`, made by its own post-processing, as a
/// post-processing made later in History names it.
pub fn name_the_prompt(versions: &mut [HistoryVersion], prompt_name: Option<&str>) {
    let Some(name) = prompt_name.filter(|name| !name.trim().is_empty()) else {
        return;
    };
    for step in versions
        .iter_mut()
        .flat_map(|version| version.steps.iter_mut())
        .filter(|step| step.by == VersionAuthor::Ai)
    {
        step.prompt_name = Some(name.to_string());
    }
}

/// DanyWhere: marks the ✨ steps of a new entry's `versions`, made by its own
/// post-processing, as run with the instruction spoken for the dictation.
pub fn mark_spoken_instruction(versions: &mut [HistoryVersion]) {
    for step in versions
        .iter_mut()
        .flat_map(|version| version.steps.iter_mut())
        .filter(|step| step.by == VersionAuthor::Ai)
    {
        step.spoken_instruction = true;
    }
}

/// DanyWhere: gives the ✨ steps of a new entry's `versions`, made by its
/// own post-processing, the `details` of what made them.
pub fn describe_ai_steps(versions: &mut [HistoryVersion], details: &AiStepDetails) {
    for step in versions
        .iter_mut()
        .flat_map(|version| version.steps.iter_mut())
        .filter(|step| step.by == VersionAuthor::Ai)
    {
        step.describe(details);
    }
}

/// DanyWhere: says of the transcription in a new entry's `versions` what a
/// DanyWhere server had to do with it ([`VersionStep::server`]); nothing
/// changes without a server set (`None`). The entry's columns of before
/// don't hold it, so its whole stack is stored then
/// ([`column_of_new_entry`]).
pub fn note_the_server(versions: &mut [HistoryVersion], server: Option<&StepServer>) {
    let Some(server) = server else {
        return;
    };
    let step = transcript_index(versions).and_then(|index| versions[index].steps.first_mut());
    if let Some(step) = step {
        step.server = Some(server.clone());
    }
}

/// DanyWhere: what the column `versions` stores for a new `entry`: nothing
/// (NULL) while its other columns give its stack back, as for every entry
/// made before; else the whole stack, such as one whose ✨ step names its
/// prompt ([`name_the_prompt`]), which those columns don't hold.
pub fn column_of_new_entry(entry: &HistoryEntry) -> Result<Option<String>> {
    let derived = StackColumns {
        transcription: &entry.transcription_text,
        post_processed: entry.post_processed_text.as_deref(),
        made_at: Some(entry.timestamp.saturating_mul(1000)),
        is_file: entry.source_name.is_some(),
        transcription_model: entry.transcription_model.as_deref(),
        ..Default::default()
    }
    .versions();
    if derived == entry.versions {
        Ok(None)
    } else {
        stored_json(&entry.versions).map(Some)
    }
}

/// What the entry "is": the text of its top version.
pub fn entry_text(entry: &HistoryEntry) -> &str {
    entry
        .versions
        .last()
        .map_or(entry.transcription_text.as_str(), |top| top.text.as_str())
}

/// Whether any version has a step made by post-processing.
pub fn has_ai_step(versions: &[HistoryVersion]) -> bool {
    versions
        .iter()
        .flat_map(|version| &version.steps)
        .any(|step| step.by == VersionAuthor::Ai)
}

/// The index of the entry's transcript: of the versions the speech model
/// made, the one it made last (a step without a time counts as the oldest;
/// of equal times, the higher one wins). `None` once the user deleted every
/// transcription.
pub fn transcript_index(versions: &[HistoryVersion]) -> Option<usize> {
    versions
        .iter()
        .enumerate()
        .filter(|(_, version)| version.made_by(VersionAuthor::Transcription))
        .max_by_key(|(index, version)| (version.steps.first().and_then(|step| step.at), *index))
        .map(|(index, _)| index)
}

/// The entry's transcript (see [`transcript_index`]).
pub fn transcript(versions: &[HistoryVersion]) -> Option<&HistoryVersion> {
    transcript_index(versions).map(|index| &versions[index])
}

/// What `transcription_text` holds for a stack: its transcript, or the top
/// version's text once no transcription is left.
pub fn transcript_column(versions: &[HistoryVersion]) -> &str {
    transcript(versions)
        .or_else(|| versions.last())
        .map_or("", |version| version.text.as_str())
}

/// The stack after the user saved `text` (trimmed), an edit of version
/// `base`, at `at` (Unix milliseconds); `None`: nothing changes. `New` puts
/// it on top as a new version, whichever version it was made from;
/// `Replace` gives the top version the text and a ✎ step, and only the top.
/// A text equal to the one of `base` or of the top changes nothing.
pub fn save_version(
    versions: &[HistoryVersion],
    base: u32,
    text: &str,
    mode: SaveVersionMode,
    at: i64,
) -> std::result::Result<Option<Vec<HistoryVersion>>, VersionError> {
    let base = base as usize;
    let (Some(base_version), Some(top)) = (versions.get(base), versions.last()) else {
        return Err(VersionError::NoSuchVersion);
    };
    let text = text.trim();
    if text.is_empty() {
        return Err(VersionError::Blank);
    }
    if mode == SaveVersionMode::Replace && base + 1 != versions.len() {
        return Err(VersionError::NotTop);
    }
    if text == base_version.text.trim() || text == top.text.trim() {
        return Ok(None);
    }
    let step = VersionStep::new(VersionAuthor::User, Some(at));
    let mut saved = versions.to_vec();
    match (mode, saved.last_mut()) {
        (SaveVersionMode::Replace, Some(top)) => {
            top.text = text.to_string();
            top.steps.push(step);
        }
        _ => saved.push(HistoryVersion::made_of(text, step)),
    }
    Ok(Some(saved))
}

/// The stack without version `index`. Any version can go, the
/// transcription too, as long as one is left (`replaced::remove`).
pub fn delete_version(
    versions: &[HistoryVersion],
    index: u32,
) -> std::result::Result<Vec<HistoryVersion>, VersionError> {
    let index = index as usize;
    if index >= versions.len() {
        return Err(VersionError::NoSuchVersion);
    }
    if versions.len() == 1 {
        return Err(VersionError::LastVersion);
    }
    let mut left = versions.to_vec();
    replaced::remove(&mut left, index);
    Ok(left)
}

/// The stack with version `from` moved to place `to` (both counted from
/// the bottom, `to` as it is afterwards); `None`: it is there already.
pub fn move_version(
    versions: &[HistoryVersion],
    from: u32,
    to: u32,
) -> std::result::Result<Option<Vec<HistoryVersion>>, VersionError> {
    let (from, to) = (from as usize, to as usize);
    if from >= versions.len() || to >= versions.len() {
        return Err(VersionError::NoSuchVersion);
    }
    if from == to {
        return Ok(None);
    }
    let mut moved = versions.to_vec();
    let version = moved.remove(from);
    moved.insert(to, version);
    Ok(Some(moved))
}

/// Where a post-processing's result goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostProcessTarget {
    /// On top, as a new version: every post-processing from History.
    OnTop,
    /// In place of the top version while a post-processing made it and the
    /// user didn't change it, else on top: the redo of a dictation for the
    /// application it goes into, which replaces the dictation's own
    /// post-processing (`profile_redo`).
    InPlaceOfAiTop,
}

/// The number of the version a post-processing starts from: `version`, or
/// the top when it is `None`.
pub fn post_processing_input(
    versions: &[HistoryVersion],
    version: Option<u32>,
) -> std::result::Result<usize, VersionError> {
    let input = match version {
        Some(version) => version as usize,
        None => versions
            .len()
            .checked_sub(1)
            .ok_or(VersionError::NoSuchVersion)?,
    };
    if input < versions.len() {
        Ok(input)
    } else {
        Err(VersionError::NoSuchVersion)
    }
}

/// The stack with a post-processing's `text` (trimmed) applied as `target`
/// says, to the stack as it is when the post-processing ends; `None` when
/// it stays as it is. A result equal to the top's text adds no version, which
/// History tells the user; its request stays on the top (`replaced`).
pub fn apply_post_processing(
    versions: &[HistoryVersion],
    target: PostProcessTarget,
    text: &str,
    mut step: VersionStep,
) -> Option<Vec<HistoryVersion>> {
    let text = text.trim();
    let mut applied = versions.to_vec();
    let replaces_top = target == PostProcessTarget::InPlaceOfAiTop
        && applied
            .last()
            .is_some_and(|top| top.made_by(VersionAuthor::Ai) && !top.edited_by_user());
    if replaces_top {
        step.replaced = applied.pop().and_then(replaced::kept);
    }
    match applied.last_mut() {
        Some(top) if top.text.trim() == text => replaced::keep_on_top(top, step),
        _ => applied.push(HistoryVersion::made_of(text, step)),
    }
    (applied != versions).then_some(applied)
}

/// The whole stack as the column `versions` stores it.
pub fn stored_json(versions: &[HistoryVersion]) -> Result<String> {
    Ok(serde_json::to_string(&WholeStack { stack: versions })?)
}

/// What a post-processing came back with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PostProcessed {
    pub text: String,
    /// The prompt's text, for Handy's `post_process_prompt`.
    pub prompt: Option<String>,
    /// The prompt's name, for the ✨ step.
    pub prompt_name: Option<String>,
    /// DanyWhere: it ran with the entry's spoken instruction, so its ✨
    /// step says so (History's wand, a redo for another application's
    /// profile).
    pub spoken_instruction: bool,
    /// DanyWhere: what else made it, for its ✨ step: the prompts with
    /// their texts, the profile, provider and model, the instruction.
    pub details: AiStepDetails,
}

/// What storing a post-processing did.
#[derive(Clone, Debug)]
pub struct StoredPostProcessing {
    /// The entry as it is now.
    pub entry: HistoryEntry,
    /// Whether the stack stayed as it was: the result equals the top's text
    /// ([`apply_post_processing`]). History says so, since no version came.
    pub unchanged: bool,
}

/// A transcription made again from History ("Transcribe Again"), or a
/// file's first one.
#[derive(Clone, Debug, Default)]
pub struct NewTranscription {
    pub text: String,
    pub language: Option<LanguageDecision>,
    /// Its post-processing, when one ran and came back with text.
    pub post_processed: Option<PostProcessed>,
    /// Whether the entry counts as post-processed from now on.
    pub post_process_requested: bool,
    /// The id of the speech model that made it.
    pub model: Option<String>,
    /// DanyWhere: what a DanyWhere server had to do with it
    /// ([`VersionStep::server`]); `None` without a server set.
    pub server: Option<StepServer>,
    /// DanyWhere: the entry's spoken instruction, heard again from its audio
    /// ("Transcribe Again", F6 ii); `None` keeps the one the entry has.
    pub spoken_instruction: Option<String>,
    /// DanyWhere: its post-processing ran with the entry's spoken
    /// instruction, so its ✨ step says so. Strand Z sets it once
    /// post-processing takes the instruction.
    pub instruction_applied: bool,
}

/// Handy's `post_processed_text` and `post_process_prompt` for `versions`
/// stored as the stack of `entry`: a new post-processing's text and prompt,
/// else the latest one only while the stack still has its text.
pub fn post_processed_columns<'a>(
    entry: &'a HistoryEntry,
    versions: &[HistoryVersion],
    post_processed: Option<(&'a str, Option<&'a str>)>,
) -> (Option<&'a str>, Option<&'a str>) {
    match post_processed {
        Some((text, prompt)) => (Some(text), prompt),
        None => {
            let kept = entry
                .post_processed_text
                .as_deref()
                .filter(|text| versions.iter().any(|v| v.text.trim() == text.trim()));
            (kept, kept.and(entry.post_process_prompt.as_deref()))
        }
    }
}

/// Whether the entry counts as post-processed once version `index` of
/// `before` is deleted, leaving `after`: when the version deleted had a ✨
/// step, only while another version with one stays, so transcribing it
/// again post-processes only then; `None` leaves the mark as it is.
pub fn requested_after_delete(
    before: &[HistoryVersion],
    index: u32,
    after: &[HistoryVersion],
) -> Option<bool> {
    before
        .get(index as usize)
        .is_some_and(|version| has_ai_step(std::slice::from_ref(version)))
        .then(|| has_ai_step(after))
}

/// Refuses a new transcription without text and without a post-processing.
/// DanyWhere: an entry made of a spoken instruction alone (F5 i) has no
/// text; its post-processing still goes on top.
pub fn refuse_blank(new: &NewTranscription) -> std::result::Result<(), VersionError> {
    if new.text.trim().is_empty() && new.post_processed.is_none() {
        Err(VersionError::Blank)
    } else {
        Ok(())
    }
}

/// The stack `versions` with `new` put on top at `at` (Unix milliseconds),
/// and its post-processing on top of it; the versions there stay, except
/// an empty transcription (of an entry not transcribed yet: a file, a
/// dictation whose transcription failed). A text equal to the top's adds
/// nothing.
pub fn with_new_transcription(
    versions: &[HistoryVersion],
    new: &NewTranscription,
    at: i64,
) -> Vec<HistoryVersion> {
    let text = new.text.trim();
    let mut versions: Vec<HistoryVersion> = versions
        .iter()
        .filter(|version| !version.text.trim().is_empty())
        .cloned()
        .collect();
    if !text.is_empty() && versions.last().is_none_or(|top| top.text.trim() != text) {
        let mut version = HistoryVersion::transcribed_by(text, Some(at), new.model.as_deref());
        // DanyWhere: and what a DanyWhere server had to do with it.
        if let Some(step) = version.steps.first_mut() {
            step.server = new.server.clone();
        }
        versions.push(version);
    }
    if let Some(post_processed) = &new.post_processed {
        let mut step = VersionStep::ai(Some(at), post_processed);
        step.spoken_instruction = new.instruction_applied;
        // DanyWhere: History's, not the dictation's own.
        step.added_later = true;
        if let Some(applied) = apply_post_processing(
            &versions,
            PostProcessTarget::OnTop,
            &post_processed.text,
            step,
        ) {
            versions = applied;
        }
    }
    versions
}

/// An entry with `versions` and nothing else of note, for tests.
#[cfg(any(test, feature = "test-support"))]
pub fn test_entry(versions: Vec<HistoryVersion>) -> HistoryEntry {
    HistoryEntry {
        id: 1,
        file_name: "handy-1.opus".to_string(),
        timestamp: 0,
        saved: false,
        title: String::new(),
        transcription_text: transcript_column(&versions).to_string(),
        post_processed_text: None,
        post_process_prompt: None,
        post_process_requested: false,
        own_post_process_requested: None,
        source_name: None,
        language: None,
        language_source: None,
        transcription_model: None,
        recording_removed: false,
        recording_not_saved: false,
        versions,
        window_context: Default::default(),
        spoken_instruction: None,
        spoken_instruction_file: None,
        selection: None,
        dictation: None,
    }
}

/// A version made by `by` alone, without a time, for tests.
#[cfg(any(test, feature = "test-support"))]
pub fn test_version(text: &str, by: VersionAuthor) -> HistoryVersion {
    HistoryVersion::made_of(text, VersionStep::new(by, None))
}

#[cfg(test)]
mod offer_cases;
pub mod replaced;

// Helpers shared with the app's tests (`test-support`); the tests
// themselves run only in this crate's own test build.
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(unused_imports, dead_code))]
pub mod tests {

    use super::*;

    use VersionAuthor::{Ai, Transcription, User};

    pub fn v(text: &str, by: VersionAuthor) -> HistoryVersion {
        test_version(text, by)
    }

    pub fn step(by: VersionAuthor, at: i64) -> VersionStep {
        VersionStep {
            by,
            at: Some(at),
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
            added_later: false,
            replaced: None,
        }
    }

    pub fn texts(versions: &[HistoryVersion]) -> Vec<&str> {
        versions.iter().map(|v| v.text.as_str()).collect()
    }

    pub fn authors(versions: &[HistoryVersion]) -> Vec<Vec<VersionAuthor>> {
        versions
            .iter()
            .map(|v| v.steps.iter().map(|s| s.by).collect())
            .collect()
    }

    pub fn times(versions: &[HistoryVersion]) -> Vec<Vec<Option<i64>>> {
        versions
            .iter()
            .map(|v| v.steps.iter().map(|s| s.at).collect())
            .collect()
    }

    pub fn old<'a>(
        transcription: &'a str,
        transcription_correction: Option<&'a str>,
        post_processed: Option<&'a str>,
        from_correction: Option<&'a str>,
        post_processed_correction: Option<&'a str>,
    ) -> Vec<HistoryVersion> {
        StackColumns {
            transcription,
            versions: None,
            transcription_correction,
            post_processed,
            post_processed_correction,
            from_correction,
            ..Default::default()
        }
        .versions()
    }

    // ---- Derived from the columns of before ------------------------------

    #[test]
    fn without_post_processing_or_correction_the_transcription_is_alone() {
        let versions = old("raw", None, None, None, None);
        assert_eq!(versions, vec![HistoryVersion::transcription("raw")]);
        assert_eq!(authors(&versions), vec![vec![Transcription]]);
    }

    #[test]
    fn a_corrected_transcription_is_a_users_version() {
        let versions = old("raw", Some("raw fixed"), None, None, None);
        assert_eq!(texts(&versions), vec!["raw", "raw fixed"]);
        assert_eq!(authors(&versions), vec![vec![Transcription], vec![User]]);
    }

    #[test]
    fn a_post_processing_is_an_ai_version() {
        let versions = old("raw", None, Some("Clean."), None, None);
        assert_eq!(texts(&versions), vec!["raw", "Clean."]);
        assert_eq!(authors(&versions), vec![vec![Transcription], vec![Ai]]);
    }

    #[test]
    fn a_post_processing_made_from_a_correction_sits_on_it() {
        let versions = old(
            "raw",
            Some("raw fixed"),
            Some("Clean."),
            Some("raw fixed"),
            None,
        );
        assert_eq!(texts(&versions), vec!["raw", "raw fixed", "Clean."]);
        assert_eq!(
            authors(&versions),
            vec![vec![Transcription], vec![User], vec![Ai]]
        );
    }

    #[test]
    fn a_correction_the_post_processing_was_not_made_from_is_left_out() {
        // Corrected after the post-processing ("outdated" before versions).
        let after = old("raw", Some("raw fixed"), Some("Clean."), None, None);
        assert_eq!(texts(&after), vec!["raw", "Clean."]);
        // Corrected again after the post-processing was made from the first.
        let again = old(
            "raw",
            Some("raw fixed again"),
            Some("Clean."),
            Some("raw fixed"),
            None,
        );
        assert_eq!(texts(&again), vec!["raw", "raw fixed", "Clean."]);
    }

    #[test]
    fn a_corrected_post_processing_is_a_users_version_on_top() {
        let versions = old("raw", None, Some("Clean."), None, Some("Cleaner."));
        assert_eq!(texts(&versions), vec!["raw", "Clean.", "Cleaner."]);
        assert_eq!(
            authors(&versions),
            vec![vec![Transcription], vec![Ai], vec![User]]
        );
        let all = old(
            "raw",
            Some("raw fixed"),
            Some("Clean."),
            Some("raw fixed"),
            Some("Cleaner."),
        );
        assert_eq!(texts(&all), vec!["raw", "raw fixed", "Clean.", "Cleaner."]);
    }

    #[test]
    fn blank_texts_count_as_none() {
        assert_eq!(
            texts(&old("raw", Some("raw fixed"), Some("  \n"), None, None)),
            vec!["raw", "raw fixed"]
        );
        assert_eq!(texts(&old("raw", Some(" "), None, None, None)), vec!["raw"]);
        assert_eq!(
            texts(&old("raw", None, Some("Clean."), Some(" "), Some("\n"))),
            vec!["raw", "Clean."]
        );
    }

    #[test]
    fn derived_steps_without_the_entrys_time_have_none_and_no_prompt() {
        let versions = old(
            "raw",
            Some("raw fixed"),
            Some("Clean."),
            Some("raw fixed"),
            Some("Cleaner."),
        );
        assert_eq!(versions.len(), 4);
        for step in versions.iter().flat_map(|v| &v.steps) {
            assert_eq!(step.at, None);
            assert_eq!(step.prompt_name, None);
        }
    }

    #[test]
    fn derived_steps_that_happened_when_the_entry_was_made_get_its_time() {
        let columns = |is_file| StackColumns {
            transcription: "raw",
            post_processed: Some("Clean."),
            post_processed_correction: Some("Cleaner."),
            made_at: Some(5_000),
            is_file,
            ..Default::default()
        };
        // A dictation post-processed right away.
        assert_eq!(
            times(&columns(false).versions()),
            vec![vec![Some(5_000)], vec![Some(5_000)], vec![None]]
        );
        // A file's post-processing may have come later.
        assert_eq!(
            times(&columns(true).versions()),
            vec![vec![Some(5_000)], vec![None], vec![None]]
        );
        // So did one made from a correction.
        let from_correction = StackColumns {
            transcription_correction: Some("raw fixed"),
            from_correction: Some("raw fixed"),
            ..columns(false)
        };
        assert_eq!(
            times(&from_correction.versions()),
            vec![vec![Some(5_000)], vec![None], vec![None], vec![None]]
        );
    }

    #[test]
    fn a_new_entry_has_the_stack_reading_it_back_gives() {
        assert_eq!(
            texts(&versions_of_new_entry("raw", None, None, None)),
            vec!["raw"]
        );
        let processed = versions_of_new_entry("raw", Some("Clean."), Some(7_000), None);
        assert_eq!(texts(&processed), vec!["raw", "Clean."]);
        assert_eq!(authors(&processed), vec![vec![Transcription], vec![Ai]]);
        assert_eq!(
            times(&processed),
            vec![vec![Some(7_000)], vec![Some(7_000)]]
        );
    }

    // ---- Stored ------------------------------------------------------------

    fn stored<'a>(transcription: &'a str, json: &'a str) -> StackColumns<'a> {
        StackColumns {
            transcription,
            versions: Some(json),
            transcription_correction: Some("old correction"),
            post_processed: Some("Old post-processing."),
            post_processed_correction: Some("Old correction of it."),
            ..Default::default()
        }
    }

    /// The versions above the transcription as DanyWhere 0.2 stored them.
    pub fn above_json(versions: &[HistoryVersion]) -> String {
        serde_json::to_string(versions).unwrap()
    }

    #[test]
    fn the_versions_above_the_transcription_from_before_are_still_read() {
        let json = above_json(&[v("Clean.", Ai), v("Clean, mine.", User)]);
        let columns = stored("raw", &json);
        let versions = columns.versions();
        assert_eq!(texts(&versions), vec!["raw", "Clean.", "Clean, mine."]);
        assert_eq!(
            authors(&versions),
            vec![vec![Transcription], vec![Ai], vec![User]]
        );
        assert_eq!(texts(&stored("raw", "[]").versions()), vec!["raw"]);
    }

    #[test]
    fn a_whole_stack_is_read_as_stored_without_the_transcription_column() {
        let json = stored_json(&[v("Clean.", Ai), HistoryVersion::transcription("raw")]).unwrap();
        let versions = stored("stale", &json).versions();
        assert_eq!(texts(&versions), vec!["Clean.", "raw"]);
        assert_eq!(authors(&versions), vec![vec![Ai], vec![Transcription]]);
    }

    #[test]
    fn an_empty_whole_stack_is_the_transcription_alone() {
        let versions = stored("raw", r#"{"stack":[]}"#).versions();
        assert_eq!(versions, vec![HistoryVersion::transcription("raw")]);
    }

    #[test]
    fn unreadable_stored_versions_fall_back_to_the_columns_of_before() {
        let columns = stored("raw", "{not json");
        assert_eq!(
            texts(&columns.versions()),
            vec!["raw", "Old post-processing.", "Old correction of it."]
        );
    }

    #[test]
    fn the_texts_are_those_of_the_versions() {
        let derived = StackColumns {
            transcription: "raw",
            transcription_correction: Some("raw fixed"),
            post_processed: Some("Clean."),
            from_correction: Some("raw fixed"),
            ..Default::default()
        };
        let above = above_json(&[v("one", User), v("two", Ai)]);
        let whole = stored_json(&[v("two", Ai), HistoryVersion::transcription("raw")]).unwrap();
        for columns in [derived, stored("raw", &above), stored("stale", &whole)] {
            let versions = columns.versions();
            let texts_only: Vec<String> =
                columns.texts().into_iter().map(Cow::into_owned).collect();
            assert_eq!(texts_only, texts(&versions));
            assert!(versions.len() > 1);
        }
    }

    #[test]
    fn the_column_stores_the_whole_stack() {
        let json = stored_json(&[
            HistoryVersion::transcription("raw"),
            HistoryVersion::made_of(
                "Clean.",
                VersionStep {
                    by: Ai,
                    at: Some(1_700_000_000_123),
                    prompt_name: Some("E-Mail".to_string()),
                    model: None,
                    spoken_instruction: false,
                    prompts: Vec::new(),
                    profile: None,
                    provider: None,
                    instruction: None,
                    selection: None,
                    request: None,
                    server: None,
                    added_later: false,
                    replaced: None,
                },
            ),
        ])
        .unwrap();
        assert_eq!(
            json,
            r#"{"stack":[{"text":"raw","steps":[{"by":"transcription","at":null,"prompt_name":null}]},{"text":"Clean.","steps":[{"by":"ai","at":1700000000123,"prompt_name":"E-Mail"}]}]}"#
        );
    }

    #[test]
    fn the_column_stores_the_model_of_a_transcription() {
        let json = stored_json(&[HistoryVersion::transcribed_by(
            "raw",
            Some(5),
            Some("canary-1b-v2"),
        )])
        .unwrap();
        assert_eq!(
            json,
            r#"{"stack":[{"text":"raw","steps":[{"by":"transcription","at":5,"prompt_name":null,"model":"canary-1b-v2"}]}]}"#
        );
    }

    // DanyWhere: what a DanyWhere server had to do with a transcription
    // (`VersionStep::server`), from its runs to the entry's column.

    /// The server of these tests computed it.
    fn the_server_ran() -> StepServer {
        StepServer::ran(Some("trooper-frankfurt".into()))
    }

    /// This computer computed it although that server was set.
    fn here_for(part: ServerPart, sent: bool) -> StepServer {
        StepServer::here(Some("trooper-frankfurt".into()), part, sent)
    }

    #[test]
    fn the_runs_of_a_transcription_say_together_what_the_server_had_to_do_with_it() {
        // No run was made with a server set.
        assert_eq!(StepServer::of_runs([None, None]), None);
        assert_eq!(StepServer::of_runs(Vec::new()), None);
        // The server ran every piece.
        assert_eq!(
            StepServer::of_runs([Some(the_server_ran()), Some(the_server_ran())]),
            Some(the_server_ran())
        );
        // It failed the second piece: this computer wrote the text for that
        // reason, and the server got audio.
        assert_eq!(
            StepServer::of_runs([
                Some(the_server_ran()),
                Some(here_for(ServerPart::Failed, true)),
                Some(here_for(ServerPart::Failed, false)),
            ]),
            Some(here_for(ServerPart::Failed, true))
        );
        // The model left the server after the first piece: the piece it ran
        // it got.
        assert_eq!(
            StepServer::of_runs([
                Some(the_server_ran()),
                Some(here_for(ServerPart::NotOffered, false)),
            ]),
            Some(here_for(ServerPart::NotOffered, true))
        );
        // This computer ran every piece, and the server got nothing.
        assert_eq!(
            StepServer::of_runs([
                Some(here_for(ServerPart::Unreachable, false)),
                Some(here_for(ServerPart::Unreachable, false)),
            ]),
            Some(here_for(ServerPart::Unreachable, false))
        );
        // The reason is the first one given, the name the first one known.
        assert_eq!(
            StepServer::of_runs([
                Some(StepServer::here(None, ServerPart::Unreachable, false)),
                Some(here_for(ServerPart::NotOffered, false)),
            ]),
            Some(here_for(ServerPart::Unreachable, false))
        );
        // A server set in the middle of a recording: the pieces before it
        // were none of its.
        assert_eq!(
            StepServer::of_runs([None, Some(here_for(ServerPart::NotOffered, false))]),
            Some(here_for(ServerPart::NotOffered, false))
        );
        assert_eq!(
            StepServer::of_runs([None, Some(the_server_ran())]),
            Some(here_for(ServerPart::NotAsked, true))
        );
    }

    // DanyWhere (user, 2026-12-08): whether the job a server got carried the
    // profile's API key (`StepServer::with_key`), for History's line "Sent".

    #[test]
    fn a_job_to_hand_on_takes_the_key_to_the_server_wherever_it_goes() {
        // Handed on: the key went with it.
        assert!(the_server_ran().of_a_job(true).with_key);
        // Got and not done: the server has the key all the same.
        assert!(here_for(ServerPart::Failed, true).of_a_job(true).with_key);
        assert!(
            here_for(ServerPart::Unreachable, true)
                .of_a_job(true)
                .with_key
        );
        // Never sent: no key left this computer.
        for part in [
            ServerPart::Unreachable,
            ServerPart::Failed,
            ServerPart::NotOffered,
        ] {
            assert!(!here_for(part, false).of_a_job(true).with_key, "{part:?}");
        }
        // A model of the server's own is asked without a key.
        assert!(!the_server_ran().of_a_job(false).with_key);
        assert!(!here_for(ServerPart::Failed, true).of_a_job(false).with_key);
        // Nothing else of the step changes.
        assert_eq!(
            StepServer {
                with_key: false,
                ..the_server_ran().of_a_job(true)
            },
            the_server_ran()
        );
        // A recording carries none: its step is made of its runs.
        assert_eq!(
            StepServer::of_runs([Some(the_server_ran())]).map(|step| step.with_key),
            Some(false)
        );
    }

    #[test]
    fn the_key_is_kept_in_the_column_only_where_one_went() {
        let with_key = the_server_ran().of_a_job(true);
        let kept = serde_json::to_string(&with_key).unwrap();
        assert_eq!(
            kept,
            r#"{"name":"trooper-frankfurt","part":"ran","sent":true,"with_key":true}"#
        );
        assert_eq!(serde_json::from_str::<StepServer>(&kept).unwrap(), with_key);
        // Without one the column reads as it did before the key was kept,
        // and a step stored then reads as one without a key.
        let before = r#"{"name":"trooper-frankfurt","part":"ran","sent":true}"#;
        assert_eq!(serde_json::to_string(&the_server_ran()).unwrap(), before);
        let stored_before: StepServer = serde_json::from_str(before).unwrap();
        assert!(!stored_before.with_key);
        assert_eq!(stored_before, the_server_ran());
    }

    #[test]
    fn a_recording_a_server_previewed_says_that_the_server_got_its_audio() {
        assert_eq!(
            StepServer::heard_by_a_server(Some(the_server_ran())),
            Some(the_server_ran())
        );
        assert_eq!(
            StepServer::heard_by_a_server(Some(here_for(ServerPart::NotOffered, false))),
            Some(here_for(ServerPart::NotOffered, true))
        );
        // Nothing said of a server, and one got the audio all the same.
        assert_eq!(
            StepServer::heard_by_a_server(None),
            Some(StepServer::here(None, ServerPart::NotAsked, true))
        );
    }

    #[test]
    fn a_new_entry_keeps_what_the_server_had_to_do_with_its_transcription() {
        let made = || versions_of_new_entry("raw", Some("Clean."), Some(5_000), Some("ultra"));
        let mut versions = made();
        note_the_server(&mut versions, Some(&the_server_ran()));
        assert_eq!(versions[0].steps[0].server, Some(the_server_ran()));
        assert_eq!(
            versions[1].steps[0].server, None,
            "the ✨ step says of itself where it ran"
        );
        // The entry's columns of before don't hold it: its stack is stored.
        let mut entry = test_entry(versions.clone());
        entry.timestamp = 5;
        entry.post_processed_text = Some("Clean.".into());
        entry.transcription_model = Some("ultra".into());
        let column = column_of_new_entry(&entry)
            .unwrap()
            .expect("the stack is stored");
        assert!(
            column.contains(r#""server":{"name":"trooper-frankfurt","part":"ran","sent":true}"#),
            "{column}"
        );
        assert_eq!(stored("raw", &column).versions(), versions);

        // Without a server set nothing changes, and the column stays empty.
        let mut plain = made();
        note_the_server(&mut plain, None);
        assert_eq!(plain, made());
        entry.versions = plain;
        assert_eq!(column_of_new_entry(&entry).unwrap(), None);
    }

    #[test]
    fn a_transcription_made_again_keeps_what_the_server_had_to_do_with_it() {
        let old = [HistoryVersion::transcribed("old", Some(1))];
        let new = NewTranscription {
            text: "new".into(),
            model: Some("ultra".into()),
            server: Some(here_for(ServerPart::Failed, true)),
            ..Default::default()
        };
        let versions = with_new_transcription(&old, &new, 9);
        assert_eq!(texts(&versions), vec!["old", "new"]);
        assert_eq!(
            versions[1].steps[0].server,
            Some(here_for(ServerPart::Failed, true))
        );
        assert_eq!(
            versions[0].steps[0].server, None,
            "the older one keeps what it says"
        );
    }

    // ---- What an entry is ------------------------------------------------

    #[test]
    fn the_entry_is_its_top_version() {
        let entry = test_entry(vec![
            HistoryVersion::transcription("raw"),
            v("Clean.", Ai),
            v("Clean, mine.", User),
        ]);
        assert_eq!(entry_text(&entry), "Clean, mine.");
        let alone = test_entry(vec![HistoryVersion::transcription("raw")]);
        assert_eq!(entry_text(&alone), "raw");
    }

    #[test]
    fn has_ai_step_looks_at_every_step() {
        let mut edited = v("Clean.", User);
        edited.steps.push(step(Ai, 1));
        assert!(has_ai_step(&[HistoryVersion::transcription("raw"), edited]));
        assert!(!has_ai_step(&[
            HistoryVersion::transcription("raw"),
            v("mine", User)
        ]));
    }

    #[test]
    fn the_transcript_is_found_by_its_step_wherever_it_is() {
        let moved = [v("Clean.", Ai), HistoryVersion::transcription("raw")];
        assert_eq!(transcript_index(&moved), Some(1));
        assert_eq!(transcript(&moved).map(|v| v.text.as_str()), Some("raw"));
        assert_eq!(transcript_index(&[v("Clean.", Ai), v("mine", User)]), None);
        assert_eq!(transcript_index(&[]), None);
    }

    #[test]
    fn the_transcript_is_the_one_the_speech_model_made_last() {
        let again = [
            HistoryVersion::transcribed("old", Some(1)),
            v("Old.", Ai),
            HistoryVersion::transcribed("new", Some(5)),
        ];
        assert_eq!(transcript_index(&again), Some(2));
        // Moved below the old one, it is still the last one made.
        let moved = [
            HistoryVersion::transcribed("new", Some(5)),
            HistoryVersion::transcribed("old", Some(1)),
        ];
        assert_eq!(transcript_index(&moved), Some(0));
        // One without a time is the oldest; of equal times the higher one.
        let untimed = [
            HistoryVersion::transcribed("timed", Some(1)),
            HistoryVersion::transcription("untimed"),
        ];
        assert_eq!(transcript_index(&untimed), Some(0));
        let equal = [
            HistoryVersion::transcription("a"),
            HistoryVersion::transcription("b"),
        ];
        assert_eq!(transcript_index(&equal), Some(1));
    }

    #[test]
    fn handys_transcription_column_holds_the_transcript_else_the_top() {
        assert_eq!(
            transcript_column(&[v("Clean.", Ai), HistoryVersion::transcription("raw")]),
            "raw"
        );
        assert_eq!(
            transcript_column(&[v("mine", User), v("Clean.", Ai)]),
            "Clean."
        );
        assert_eq!(transcript_column(&[]), "");
    }

    // ---- Saving the user's edit ------------------------------------------

    pub fn stack() -> Vec<HistoryVersion> {
        vec![
            HistoryVersion::transcription("raw"),
            v("Clean.", Ai),
            v("Clean, mine.", User),
        ]
    }

    #[test]
    fn a_new_version_on_the_transcription() {
        let versions = save_version(
            &[HistoryVersion::transcription("raw")],
            0,
            "raw fixed",
            SaveVersionMode::New,
            42,
        )
        .unwrap()
        .expect("changed");
        assert_eq!(texts(&versions), vec!["raw", "raw fixed"]);
        assert_eq!(versions[1].steps, vec![step(User, 42)]);
    }

    #[test]
    fn an_edit_of_any_version_saved_as_new_goes_on_top() {
        for base in 0..3 {
            let versions = save_version(&stack(), base, "Other.", SaveVersionMode::New, 42)
                .unwrap()
                .expect("changed");
            assert_eq!(
                texts(&versions),
                vec!["raw", "Clean.", "Clean, mine.", "Other."],
                "base {base}"
            );
        }
    }

    #[test]
    fn replacing_the_top_keeps_its_steps_and_adds_one() {
        let versions = save_version(
            &stack()[..2],
            1,
            "Clean, fixed.",
            SaveVersionMode::Replace,
            42,
        )
        .unwrap()
        .expect("changed");
        assert_eq!(texts(&versions), vec!["raw", "Clean, fixed."]);
        assert_eq!(
            versions[1].steps,
            vec![VersionStep::new(Ai, None), step(User, 42)]
        );
    }

    #[test]
    fn only_the_top_is_replaced() {
        for base in [0, 1] {
            assert_eq!(
                save_version(&stack(), base, "Other.", SaveVersionMode::Replace, 42),
                Err(VersionError::NotTop),
                "base {base}"
            );
        }
    }

    #[test]
    fn a_transcription_on_top_is_replaced_like_any_version() {
        let versions = save_version(
            &[HistoryVersion::transcription("raw")],
            0,
            "raw fixed",
            SaveVersionMode::Replace,
            42,
        )
        .unwrap()
        .expect("changed");
        assert_eq!(texts(&versions), vec!["raw fixed"]);
        assert_eq!(authors(&versions), vec![vec![Transcription, User]]);
    }

    #[test]
    fn replacing_the_top_with_the_text_below_keeps_both() {
        let versions = save_version(&stack(), 2, "Clean.", SaveVersionMode::Replace, 42)
            .unwrap()
            .expect("changed");
        assert_eq!(texts(&versions), vec!["raw", "Clean.", "Clean."]);
    }

    #[test]
    fn an_unchanged_text_changes_nothing() {
        assert_eq!(
            save_version(&stack(), 1, " Clean.\n", SaveVersionMode::New, 42),
            Ok(None)
        );
        assert_eq!(
            save_version(&stack(), 2, "Clean, mine.", SaveVersionMode::Replace, 42),
            Ok(None)
        );
        assert_eq!(
            save_version(&stack(), 0, "raw", SaveVersionMode::New, 42),
            Ok(None)
        );
    }

    #[test]
    fn a_new_version_equal_to_the_top_changes_nothing() {
        assert_eq!(
            save_version(&stack(), 0, "Clean, mine.", SaveVersionMode::New, 42),
            Ok(None)
        );
    }

    #[test]
    fn a_blank_text_is_refused() {
        for mode in [SaveVersionMode::Replace, SaveVersionMode::New] {
            assert_eq!(
                save_version(&stack(), 2, " \n ", mode, 42),
                Err(VersionError::Blank)
            );
        }
    }

    #[test]
    fn an_unknown_version_is_refused() {
        assert_eq!(
            save_version(&stack(), 3, "x", SaveVersionMode::New, 42),
            Err(VersionError::NoSuchVersion)
        );
    }

    #[test]
    fn a_saved_text_keeps_its_line_breaks_but_not_outer_blanks() {
        let versions = save_version(&stack(), 2, "  first\nsecond \n", SaveVersionMode::New, 42)
            .unwrap()
            .expect("changed");
        assert_eq!(versions[3].text, "first\nsecond");
    }

    #[test]
    fn the_errors_reach_the_frontend_as_codes() {
        assert_eq!(VersionError::Blank.to_string(), "blank");
        assert_eq!(VersionError::NoSuchVersion.to_string(), "no_such_version");
        assert_eq!(VersionError::NotTop.to_string(), "not_top");
        assert_eq!(VersionError::LastVersion.to_string(), "last_version");
        assert_eq!(
            anyhow::Error::from(VersionError::Blank).to_string(),
            "blank"
        );
    }

    #[test]
    fn the_modes_reach_the_frontend_in_snake_case() {
        assert_eq!(
            serde_json::to_string(&SaveVersionMode::Replace).unwrap(),
            "\"replace\""
        );
        assert_eq!(
            serde_json::to_string(&SaveVersionMode::New).unwrap(),
            "\"new\""
        );
        assert_eq!(
            serde_json::to_string(&Transcription).unwrap(),
            "\"transcription\""
        );
    }

    // ---- Deleting and moving ---------------------------------------------

    #[test]
    fn any_version_can_be_deleted_the_transcription_too() {
        let cases = [
            (0, vec!["Clean.", "Clean, mine."]),
            (1, vec!["raw", "Clean, mine."]),
            (2, vec!["raw", "Clean."]),
        ];
        for (index, left) in cases {
            let versions = delete_version(&stack(), index).expect("deleted");
            assert_eq!(texts(&versions), left, "version {index}");
        }
    }

    #[test]
    fn the_last_version_is_never_deleted() {
        assert_eq!(
            delete_version(&[HistoryVersion::transcription("raw")], 0),
            Err(VersionError::LastVersion)
        );
        assert_eq!(
            delete_version(&stack(), 3),
            Err(VersionError::NoSuchVersion)
        );
    }

    #[test]
    fn a_version_moves_to_any_place() {
        let moved =
            |from, to| texts(&move_version(&stack(), from, to).unwrap().unwrap()).join(" | ");
        assert_eq!(moved(0, 2), "Clean. | Clean, mine. | raw");
        assert_eq!(moved(2, 0), "Clean, mine. | raw | Clean.");
        assert_eq!(moved(1, 2), "raw | Clean, mine. | Clean.");
        assert_eq!(moved(1, 0), "Clean. | raw | Clean, mine.");
    }

    #[test]
    fn a_moved_version_keeps_its_steps() {
        let mut versions = stack();
        versions[1].steps.push(step(User, 3));
        let moved = move_version(&versions, 1, 2).unwrap().unwrap();
        assert_eq!(moved[2], versions[1]);
        assert_eq!(moved[1], versions[2]);
    }

    #[test]
    fn moving_a_version_to_its_place_changes_nothing() {
        assert_eq!(move_version(&stack(), 1, 1), Ok(None));
        assert_eq!(
            move_version(&stack(), 3, 0),
            Err(VersionError::NoSuchVersion)
        );
        assert_eq!(
            move_version(&stack(), 0, 3),
            Err(VersionError::NoSuchVersion)
        );
    }

    // ---- Post-processing -----------------------------------------------------

    use PostProcessTarget::{InPlaceOfAiTop, OnTop};

    #[test]
    fn post_processing_starts_from_the_version_chosen_or_the_top() {
        assert_eq!(post_processing_input(&stack(), None), Ok(2));
        assert_eq!(post_processing_input(&stack(), Some(0)), Ok(0));
        assert_eq!(post_processing_input(&stack(), Some(1)), Ok(1));
        assert_eq!(
            post_processing_input(&stack(), Some(3)),
            Err(VersionError::NoSuchVersion)
        );
        assert_eq!(
            post_processing_input(&[], None),
            Err(VersionError::NoSuchVersion)
        );
    }

    #[test]
    fn post_processing_puts_its_result_on_top() {
        let versions = apply_post_processing(&stack(), OnTop, "Polished.", step(Ai, 9))
            .expect("a new version");
        assert_eq!(
            texts(&versions),
            vec!["raw", "Clean.", "Clean, mine.", "Polished."]
        );
        assert_eq!(versions[3].steps, vec![step(Ai, 9)]);
    }

    #[test]
    fn a_result_equal_to_the_top_changes_nothing() {
        assert_eq!(
            apply_post_processing(&stack(), OnTop, " Clean, mine. ", step(Ai, 9)),
            None
        );
        // Equal to a version below the top, it still goes on top.
        let applied = apply_post_processing(&stack(), OnTop, "Clean.", step(Ai, 9));
        assert_eq!(
            applied.as_deref().map(texts),
            Some(vec!["raw", "Clean.", "Clean, mine.", "Clean."])
        );
    }

    #[test]
    fn the_redo_for_another_application_replaces_the_dictations_post_processing() {
        let processed = [HistoryVersion::transcription("raw"), v("Clean.", Ai)];
        let versions = apply_post_processing(&processed, InPlaceOfAiTop, "Again.", step(Ai, 9))
            .expect("in place");
        assert_eq!(texts(&versions), vec!["raw", "Again."]);
        // DanyWhere: keeping where the dictation's own went (`replaced`).
        let (mut redone, own) = (versions[1].steps.clone(), &processed[1].steps);
        assert_eq!(redone[0].replaced.take().as_deref(), own.first());
        assert_eq!(redone, vec![step(Ai, 9)]);
        // Without one, or over the user's text, it goes on top.
        let bare = [HistoryVersion::transcription("raw")];
        let edited = [HistoryVersion::transcription("raw"), v("mine", User)];
        for versions in [&bare[..], &edited[..]] {
            let applied = apply_post_processing(versions, InPlaceOfAiTop, "Again.", step(Ai, 9))
                .expect("on top");
            assert_eq!(applied.len(), versions.len() + 1);
            assert_eq!(applied.last().map(|v| v.text.as_str()), Some("Again."));
        }
    }

    // ---- Which speech model made a transcription ---------------------------

    #[test]
    fn the_derived_transcription_names_its_model() {
        let derived = StackColumns {
            transcription: "raw",
            transcription_model: Some("canary-1b-v2"),
            ..Default::default()
        }
        .versions();
        assert_eq!(derived[0].steps[0].model.as_deref(), Some("canary-1b-v2"));
    }

    #[test]
    fn a_stack_stored_before_models_reads_without_one() {
        let json = r#"{"stack":[{"text":"raw","steps":[{"by":"transcription","at":1000,"prompt_name":null}]}]}"#;
        // The column names the latest transcription's model, which need not
        // be the one that made a stored version.
        let stack = StackColumns {
            transcription: "not read",
            versions: Some(json),
            transcription_model: Some("turbo"),
            ..Default::default()
        }
        .versions();
        assert_eq!(texts(&stack), vec!["raw"]);
        assert_eq!(stack[0].steps[0].model, None);
    }

    /// What made a post-processing, as the request carried it.
    pub fn details() -> AiStepDetails {
        AiStepDetails {
            prompts: vec![
                StepPrompt {
                    name: "Grammar".into(),
                    text: "Fix the grammar.".into(),
                },
                StepPrompt {
                    name: "Formal".into(),
                    text: "Make it formal.".into(),
                },
            ],
            profile: Some(StepProfile {
                id: "profile_1795300000001".into(),
                name: "Arbeit".into(),
            }),
            provider: Some("anthropic".into()),
            model: Some("claude-sonnet-4-5".into()),
            instruction: Some("translate it into English".into()),
            selection: None,
            request: Some(SentRequest {
                system: Some("The frame.\n\nInstructions:\nFix the grammar.".into()),
                user: "<transcript>\nraw\n</transcript>".into(),
                context_entry_ids: vec![3, 7],
            }),
            server: None,
        }
    }

    #[test]
    fn a_step_keeps_what_made_it_in_the_column_and_reads_as_before_without() {
        let mut with = step(Ai, 5);
        with.describe(&details());
        let json = stored_json(&[
            HistoryVersion::transcription("raw"),
            HistoryVersion::made_of("Clean.", with.clone()),
        ])
        .unwrap();
        for key in [
            "prompts",
            "profile",
            "provider",
            "instruction",
            "model",
            "request",
        ] {
            assert!(json.contains(&format!("\"{key}\":")), "{key} in {json}");
        }
        assert_eq!(stored("raw", &json).versions()[1].steps, vec![with]);
        // Without them the column reads and writes as before.
        let plain = stored_json(&[HistoryVersion::made_of("Clean.", step(Ai, 5))]).unwrap();
        for key in [
            "prompts",
            "profile",
            "provider",
            "instruction",
            "model",
            "request",
        ] {
            assert!(!plain.contains(key), "{key} in {plain}");
        }
        let old =
            r#"{"stack":[{"text":"Clean.","steps":[{"by":"ai","at":5,"prompt_name":"E-Mail"}]}]}"#;
        let read = stored("raw", old).versions();
        assert_eq!(read[0].steps[0].prompt_name.as_deref(), Some("E-Mail"));
        assert!(read[0].steps[0].prompts.is_empty());
        assert_eq!(read[0].steps[0].profile, None);
    }

    // DanyWhere: what a DanyWhere server had to do with a step
    // (`speech_server`).
    #[test]
    fn a_step_a_server_computed_keeps_the_server_in_the_column() {
        let mut ran = step(Transcription, 5);
        ran.server = Some(StepServer::ran(Some("trooper-frankfurt".into())));
        let json = stored_json(&[HistoryVersion::made_of("raw", ran.clone())]).unwrap();
        assert!(
            json.contains(r#""server":{"name":"trooper-frankfurt","part":"ran","sent":true}"#),
            "{json}"
        );
        assert_eq!(stored("raw", &json).versions()[0].steps, vec![ran]);
    }

    #[test]
    fn a_step_this_computer_computed_with_a_server_set_keeps_why() {
        for (part, code) in [
            (ServerPart::Unreachable, "unreachable"),
            (ServerPart::Failed, "failed"),
            (ServerPart::NotOffered, "not_offered"),
            (ServerPart::NotAsked, "not_asked"),
        ] {
            // A name not known and nothing sent are left out.
            let mut here = step(Transcription, 5);
            here.server = Some(StepServer::here(None, part, false));
            let json = stored_json(&[HistoryVersion::made_of("raw", here.clone())]).unwrap();
            assert!(
                json.contains(&format!(r#""server":{{"part":"{code}"}}"#)),
                "{json}"
            );
            assert_eq!(stored("raw", &json).versions()[0].steps, vec![here]);
        }
        // The server got the audio and this computer wrote the text.
        let mut sent = step(Transcription, 5);
        sent.server = Some(StepServer::here(
            Some("trooper-frankfurt".into()),
            ServerPart::Failed,
            true,
        ));
        let json = stored_json(&[HistoryVersion::made_of("raw", sent.clone())]).unwrap();
        assert!(
            json.contains(r#""server":{"name":"trooper-frankfurt","part":"failed","sent":true}"#),
            "{json}"
        );
        assert_eq!(stored("raw", &json).versions()[0].steps, vec![sent]);
    }

    #[test]
    fn a_step_made_without_a_server_set_reads_and_writes_as_before() {
        let plain = stored_json(&[HistoryVersion::made_of("raw", step(Transcription, 5))]).unwrap();
        assert!(!plain.contains("server"), "{plain}");
        let old = r#"{"stack":[{"text":"raw","steps":[{"by":"transcription","at":5,"prompt_name":null}]}]}"#;
        let read = stored("raw", old).versions();
        assert_eq!(read[0].steps[0].server, None);
        assert_eq!(read[0].steps, vec![step(Transcription, 5)]);
    }

    #[test]
    fn a_server_that_computed_a_step_got_what_the_step_was_made_from() {
        let ran = StepServer::ran(Some("trooper-frankfurt".into()));
        assert_eq!((ran.part, ran.sent), (ServerPart::Ran, true));
        assert_eq!(ran.name.as_deref(), Some("trooper-frankfurt"));
        // This computer's step says itself whether the server got anything.
        let here = StepServer::here(None, ServerPart::Unreachable, false);
        assert_eq!(
            (here.part, here.sent, here.name),
            (ServerPart::Unreachable, false, None)
        );
        assert!(StepServer::here(None, ServerPart::Failed, true).sent);
    }

    // DanyWhere: what a DanyWhere server had to do with an AI step
    // (`post_process_place`).
    #[test]
    fn an_ai_step_says_what_a_server_had_to_do_with_it() {
        // The server ran it: a model of its own has no provider.
        let ran_there = StepServer::ran(Some("trooper-frankfurt".into()));
        let mut ran = step(Ai, 5);
        ran.describe(&AiStepDetails {
            provider: None,
            model: Some("gemma-4-12b".into()),
            server: Some(ran_there.clone()),
            ..details()
        });
        assert_eq!(ran.server, Some(ran_there));
        assert_eq!(ran.provider, None);
        assert_eq!(ran.model.as_deref(), Some("gemma-4-12b"));
        let json = stored_json(&[
            HistoryVersion::transcription(""),
            HistoryVersion::made_of("Polite.", ran.clone()),
        ])
        .unwrap();
        assert!(
            json.contains(r#""server":{"name":"trooper-frankfurt","part":"ran","sent":true}"#),
            "{json}"
        );
        assert_eq!(stored("", &json).versions()[1].steps, vec![ran]);

        // The server was to and didn't; the profile's provider did.
        let not_there = StepServer::here(None, ServerPart::Unreachable, false);
        let mut here = step(Ai, 5);
        here.describe(&AiStepDetails {
            server: Some(not_there.clone()),
            ..details()
        });
        assert_eq!(here.server, Some(not_there));
        assert_eq!(here.provider.as_deref(), Some("anthropic"));

        // A step no server was to run has no such key.
        let mut plain = step(Ai, 5);
        plain.describe(&details());
        assert_eq!(plain.server, None);
        let json = stored_json(&[HistoryVersion::made_of("Clean.", plain)]).unwrap();
        assert!(!json.contains("\"server\""), "{json}");
    }

    // DanyWhere: the selected text an AI step ran with (`selected_text`).
    #[test]
    fn an_ai_step_with_the_selection_says_so_and_older_stacks_read_as_before() {
        use crate::prompt_frame::SelectionUse;
        let mut with = step(Ai, 5);
        with.describe(&AiStepDetails {
            selection: Some(SelectionUse::Rework),
            ..details()
        });
        assert_eq!(with.selection, Some(SelectionUse::Rework));
        let json = stored_json(&[
            HistoryVersion::transcription(""),
            HistoryVersion::made_of("Polite.", with.clone()),
        ])
        .unwrap();
        assert!(json.contains("\"selection\":\"rework\""), "{json}");
        assert_eq!(stored("", &json).versions()[1].steps, vec![with]);
        // As context.
        let mut context = step(Ai, 5);
        context.describe(&AiStepDetails {
            selection: Some(SelectionUse::Context),
            ..details()
        });
        assert_eq!(context.selection, Some(SelectionUse::Context));
        // Without one the column has no such key; older stacks read as none.
        let plain = stored_json(&[HistoryVersion::made_of("Clean.", step(Ai, 5))]).unwrap();
        assert!(!plain.contains("selection"), "{plain}");
        let old =
            r#"{"stack":[{"text":"Clean.","steps":[{"by":"ai","at":5,"prompt_name":"E-Mail"}]}]}"#;
        assert_eq!(stored("raw", old).versions()[0].steps[0].selection, None);
    }

    // DanyWhere (user, 2026-12-06): an AI step keeps the request it sent,
    // word for word, for History's "Show what was sent".
    #[test]
    fn an_ai_step_keeps_the_request_it_sent_and_older_stacks_read_without() {
        let mut with = step(Ai, 5);
        with.describe(&details());
        assert_eq!(with.request, details().request);
        let json = stored_json(&[
            HistoryVersion::transcription("raw"),
            HistoryVersion::made_of("Clean.", with.clone()),
        ])
        .unwrap();
        assert!(
            json.contains(
                r#""request":{"system":"The frame.\n\nInstructions:\nFix the grammar.","user":"<transcript>\nraw\n</transcript>","context_entry_ids":[3,7]}"#
            ),
            "{json}"
        );
        assert_eq!(stored("raw", &json).versions()[1].steps, vec![with]);
        // One message without context: no system message, no ids.
        let mut single = step(Ai, 5);
        single.describe(&AiStepDetails {
            request: Some(SentRequest {
                system: None,
                user: "all of it".into(),
                context_entry_ids: Vec::new(),
            }),
            ..details()
        });
        let json = stored_json(&[HistoryVersion::made_of("Clean.", single.clone())]).unwrap();
        assert!(
            json.contains(r#""request":{"system":null,"user":"all of it"}"#),
            "{json}"
        );
        assert_eq!(stored("raw", &json).versions()[0].steps, vec![single]);
        // Without one the column has no such key; older stacks read as none.
        let plain = stored_json(&[HistoryVersion::made_of("Clean.", step(Ai, 5))]).unwrap();
        assert!(!plain.contains("request"), "{plain}");
        let old =
            r#"{"stack":[{"text":"Clean.","steps":[{"by":"ai","at":5,"prompt_name":"E-Mail"}]}]}"#;
        assert_eq!(stored("raw", old).versions()[0].steps[0].request, None);
    }

    // A post-processing from History or "Transcribe Again" gets its step
    // through `VersionStep::ai`, a dictation's through `describe_ai_steps`.
    #[test]
    fn every_way_to_an_ai_step_keeps_the_request() {
        let result = PostProcessed {
            text: "Clean.".into(),
            details: details(),
            ..Default::default()
        };
        assert_eq!(VersionStep::ai(Some(5), &result).request, details().request);
        let mut versions = versions_of_new_entry("raw", Some("Clean."), Some(5), None);
        describe_ai_steps(&mut versions, &details());
        assert_eq!(versions[1].steps[0].request, details().request);
        assert_eq!(versions[0].steps[0].request, None, "not the transcription");
    }

    #[test]
    fn a_step_names_its_profile_as_it_is_named_then() {
        let profiles = vec![crate::profiles::Profile::new(
            "profile_1795300000001",
            "Arbeit",
            crate::profiles::ProfileValues::default(),
        )];
        let named = AiStepDetails::default().in_profile(&profiles, "profile_1795300000001");
        assert_eq!(
            named.profile,
            Some(StepProfile {
                id: "profile_1795300000001".into(),
                name: "Arbeit".into(),
            })
        );
        // A profile that is gone keeps its id, without a name.
        let gone = AiStepDetails::default().in_profile(&profiles, "profile_1795300000009");
        assert_eq!(gone.profile.map(|p| p.name), Some(String::new()));
    }

    #[test]
    fn a_step_with_the_instruction_keeps_the_flag_in_the_column() {
        let mut with = step(Ai, 5);
        with.spoken_instruction = true;
        let json = stored_json(&[
            HistoryVersion::transcription("raw"),
            HistoryVersion::made_of("Clean.", with.clone()),
        ])
        .unwrap();
        assert!(json.contains(r#""spoken_instruction":true"#), "{json}");
        let read = stored("raw", &json).versions();
        assert_eq!(read[1].steps, vec![with]);
        // Without one the column reads as before.
        let plain = stored_json(&[HistoryVersion::made_of("Clean.", step(Ai, 5))]).unwrap();
        assert!(!plain.contains("spoken_instruction"), "{plain}");
    }
}
