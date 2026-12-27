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
//! and nothing asks first (H4); a deleted one comes back with "Undo" for ten
//! seconds ([`deleted`]). A version doesn't remember which one it was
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
    /// DanyWhere: for an AI step that sent a selection along, what for: a
    /// build before's, or a redo's of an entry that kept one, which sends it
    /// as its last piece (`dictation_context::KeptSelection`); `None`
    /// without one, and for every dictation of today, which reads no
    /// selection. Left out of the column when `None`.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub selection: Option<crate::text_selection::SelectionUse>,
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
    /// DanyWhere: for an AI step, how many text pieces its request carried
    /// with what was spoken (`context_collection::text`), which History's
    /// line "Sent" names; 0 without them, and left out of the column then,
    /// so stacks stored without it read the same.
    #[serde(skip_serializing_if = "is_zero", default)]
    pub text_pieces: u32,
    /// DanyWhere: an AI step History or the redo added later, which says
    /// nothing of the dictation's own; false for steps kept before this.
    #[serde(skip_serializing_if = "is_false", default)]
    pub added_later: bool,
    /// DanyWhere: for an AI step, how long it took, in milliseconds, from
    /// its request to the answer or the end of the wait; `None` before it
    /// was recorded. Left out of the column when `None`.
    #[serde(skip_serializing_if = "Option::is_none", default)]
    pub took_ms: Option<u32>,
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
    /// The selection an entry of a build before kept, where the step's
    /// request carried it, and what for.
    pub selection: Option<crate::text_selection::SelectionUse>,
    pub request: Option<SentRequest>,
    /// What a DanyWhere server had to do with it (`post_process_place`):
    /// it ran the step, or it was to and this computer did. `None`: no
    /// server was to run it.
    pub server: Option<StepServer>,
    /// How long it took, in milliseconds (`VersionStep::took_ms`).
    pub took_ms: Option<u32>,
    /// How many text pieces its request carried with what was spoken.
    pub text_pieces: u32,
}

impl AiStepDetails {
    /// The details of a request that carried `count` text pieces.
    pub fn with_text_pieces(mut self, count: usize) -> Self {
        self.text_pieces = u32::try_from(count).unwrap_or(u32::MAX);
        self
    }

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

/// For serde: a count of zero is left out.
fn is_zero(count: &u32) -> bool {
    *count == 0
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
            text_pieces: 0,
            added_later: false,
            took_ms: None,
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
        self.took_ms = details.took_ms;
        self.text_pieces = details.text_pieces;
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
    /// DanyWhere: a chain of kept steps deeper than `serde_json` reads is
    /// read all the same (`deep`), and every chain comes back compacted
    /// (`replaced::compact_stack`).
    fn stored(&self) -> Option<Stored> {
        let json = self.versions?;
        let mut stored = match serde_json::from_str(json) {
            Ok(stored) => stored,
            Err(e) => match deep::read(json, &e) {
                Some(stored) => stored,
                None => {
                    warn!("Ignoring the stored versions of a History entry: {e}");
                    return None;
                }
            },
        };
        match &mut stored {
            Stored::Whole { stack } | Stored::Above(stack) => replaced::compact_stack(stack),
        }
        Some(stored)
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

/// DanyWhere: an entry's text as it goes in again, and whether the text
/// pieces its dictation took stand in it ([`entry_text_with_pieces`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryText {
    pub text: String,
    /// Its pieces stand in `text`: putting it in or copying it uses them up.
    pub pieces_in: bool,
}

/// DanyWhere: the entry's text as it goes in again ("Paste Last
/// Transcript", "Copy Last Transcript", "Insert Last Dictation"), with
/// whether its text pieces (`pieces`) stand in it. Its top version: one the
/// speech model made, also corrected by hand since, goes with the pieces as
/// the dictation put them in ([`pieces_stand_beside`], the rule History's
/// wand follows), unless the dictation's own post-processing failed, after
/// which only what was spoken went in and the pieces stayed collected, as
/// its notice said; one post-processed has them in where its request
/// carried them; any other is the person's own text.
pub fn entry_text_with_pieces(
    entry: &HistoryEntry,
    pieces: &crate::history_entry::EntryTextPieces,
) -> EntryText {
    let failed = entry
        .dictation
        .as_ref()
        .is_some_and(|record| record.post_process_failure.is_some());
    let (text, pieces_in) = match entry.versions.last() {
        Some(top) if pieces_stand_beside(top) => {
            if failed {
                (top.text.clone(), false)
            } else {
                (pieces.text_with(&top.text), true)
            }
        }
        Some(top) => (
            top.text.clone(),
            top.steps
                .iter()
                .any(|step| step.by == VersionAuthor::Ai && step.text_pieces > 0),
        ),
        None if failed => (entry.transcription_text.clone(), false),
        None => (pieces.text_with(&entry.transcription_text), true),
    };
    EntryText {
        text,
        pieces_in: pieces_in && !pieces.is_empty(),
    }
}

/// DanyWhere: whether an entry's text pieces stand beside `version`, as
/// beside what was spoken: where the speech model made it, the newest
/// transcript or one "Transcribe Again" put beneath, also corrected by hand
/// since. Post-processing it again puts them in, and so does putting it in.
pub fn pieces_stand_beside(version: &HistoryVersion) -> bool {
    version.made_by(VersionAuthor::Transcription)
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

/// The stack without version `index`, while one is left (`replaced::remove`).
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
/// again post-processes only then; `None` leaves the mark as it is. One that
/// didn't count (`requested`) never does for a version less.
pub fn requested_after_delete(
    before: &[HistoryVersion],
    requested: bool,
    index: u32,
    after: &[HistoryVersion],
) -> Option<bool> {
    before
        .get(index as usize)
        .is_some_and(|version| has_ai_step(std::slice::from_ref(version)))
        .then(|| requested && has_ai_step(after))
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
        text_parts: Vec::new(),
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
        recording_servers: Vec::new(),
        recording_servers_unreadable: false,
    }
}

/// A version made by `by` alone, without a time, for tests.
#[cfg(any(test, feature = "test-support"))]
pub fn test_version(text: &str, by: VersionAuthor) -> HistoryVersion {
    HistoryVersion::made_of(text, VersionStep::new(by, None))
}

mod deep;
pub mod deleted;
pub mod named;
#[cfg(test)]
mod offer_cases;
pub mod replaced;

// Helpers shared with the app's tests (`test-support`); the tests
// themselves run only in this crate's own test build.
#[cfg(any(test, feature = "test-support"))]
#[cfg_attr(not(test), allow(unused_imports, dead_code))]
pub mod tests;
