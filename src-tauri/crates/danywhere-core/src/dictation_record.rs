//! DanyWhere: what a dictation's History entry keeps of how it was made and
//! where its text went (V6 of the sidecar note
//! `qa/2026-12-06_0515_verlauf-angaben-einheitlich.md`; user, 2026-12-06:
//! "Grundsätzlich folge ich Deinen Empfehlungen", as the second step): the
//! profile it ended with, the end it took, why its post-processing failed,
//! and how and where its text was inserted, word for word, so the entry
//! still shows what went into the app after its version was changed in
//! History.
//!
//! Only dictations made since have it: an entry from before, a file's, or a
//! dictation that ended before its text was delivered lacks what it didn't
//! get to. Storage keeps each part in a nullable TEXT column of its own
//! (`danywhere_storage::dictation_record_history`), so released builds still
//! open the database.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::end_keys::EndKey;
use crate::failed_request::FailedRequest;
use crate::history_versions::StepProfile;
use crate::post_process_failure::PostProcessFailure;
use crate::server_dictation::ServerNeeded;
use crate::settings::PasteMethod;

/// What a dictation's entry keeps of its making and delivery; every part
/// `None` when it wasn't recorded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct DictationRecord {
    /// The profile the dictation ended with, as it was named then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<StepProfile>,
    /// The end it took (`end_keys::resolve`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<RecordedEnd>,
    /// Why its post-processing, asked for, failed: the detail of the notice
    /// that said so (`PostProcessFailure::notice_detail`, read by the
    /// frontend's `postProcessFailure.ts`), `"{}"` for a reason not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_process_failure: Option<String>,
    /// How and where its text went.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivered: Option<RecordedDelivery>,
    /// DanyWhere: the requests of its post-processings that gave no text,
    /// the dictation's and History's, oldest first: whom each was for and
    /// whether it reached them (`failed_request`), so that History's line
    /// "Sent" names them. A failure kept before this was reads as what its
    /// reason tells (`FailedRequest::inferred`, by the storage).
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub failed_requests: Vec<FailedRequest>,
    /// DanyWhere: why the server didn't write the text of a dictation whose
    /// speech model has no files here, as its notice said when it ended
    /// (`server_dictation::why_not_written`), so that History says it after
    /// the notice is gone; dropped once the entry is transcribed. A kind
    /// this build doesn't know reads as [`ServerNeeded::Unknown`].
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "server_needed_or_unknown"
    )]
    pub server_needed: Option<ServerNeeded>,
    /// DanyWhere: its last post-processing that gave no text, the
    /// dictation's or History's, as History shows it beside the steps that
    /// worked (`failed_step`). Only the last: a later failure replaces it,
    /// a later success leaves it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed_step: Option<crate::failed_step::FailedStep>,
    /// DanyWhere: no transcription of its recording has ended yet: the app's
    /// end cut the recording or its transcription short, or nothing was said
    /// in it and it went to no model. History then says "not transcribed", not
    /// "failed"; forgotten once a transcription of it ended, with or without
    /// a text. An entry from before this was kept has it not.
    #[serde(skip_serializing_if = "std::ops::Not::not", default)]
    pub not_transcribed: bool,
}

/// Reads [`DictationRecord::server_needed`] by its id, a kind a later
/// build wrote as [`ServerNeeded::Unknown`].
fn server_needed_or_unknown<'de, D>(deserializer: D) -> Result<Option<ServerNeeded>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?
        .as_deref()
        .map(ServerNeeded::from_id))
}

impl DictationRecord {
    /// The record of a dictation saved in History: it ended in profile
    /// `profile_id` of `profiles` with `end`, and its post-processing
    /// failed with `failure`, if it did, its request going as `failed`
    /// says. Its delivery comes later.
    pub fn of_dictation(
        profiles: &[crate::profiles::Profile],
        profile_id: &str,
        end: &EndKey,
        failure: Option<&PostProcessFailure>,
        failed: Option<&FailedRequest>,
    ) -> Self {
        Self::of_recorded_end(profiles, profile_id, RecordedEnd::of(end), failure, failed)
    }

    /// [`DictationRecord::of_dictation`] with its end as it is kept: a
    /// dictation's end keeps the prompt its post-processing step named
    /// (`DictationSnapshot::recorded_end`).
    pub fn of_recorded_end(
        profiles: &[crate::profiles::Profile],
        profile_id: &str,
        end: RecordedEnd,
        failure: Option<&PostProcessFailure>,
        failed: Option<&FailedRequest>,
    ) -> Self {
        Self {
            profile: Some(StepProfile {
                id: profile_id.to_string(),
                name: profiles
                    .iter()
                    .find(|profile| profile.id == profile_id)
                    .map(|profile| profile.name.clone())
                    .unwrap_or_default(),
            }),
            end: Some(end),
            post_process_failure: failure.map(failure_detail),
            delivered: None,
            failed_requests: failed.into_iter().cloned().collect(),
            server_needed: None,
            failed_step: None,
            not_transcribed: false,
        }
    }

    /// Whether nothing is recorded.
    pub fn is_empty(&self) -> bool {
        self == &Self::default()
    }
}

/// A failure as [`DictationRecord::post_process_failure`] keeps it.
pub fn failure_detail(failure: &PostProcessFailure) -> String {
    failure.notice_detail().unwrap_or_else(|| "{}".to_string())
}

/// The end a dictation took, as it was then.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RecordedEnd {
    pub id: String,
    /// Its name of its own; empty: none, it is shown by its combination.
    pub name: String,
    /// Its key combination, as the settings store it.
    pub shortcut: String,
    /// The prompt of the library it post-processed with, by its id
    /// (`end_steps::recorded_prompt_id`), so that History transcribes and
    /// post-processes it again with that prompt; empty: none. Always
    /// written, as the frontend's type has it; a record from before reads
    /// as none.
    #[serde(default)]
    pub prompt_id: String,
    /// The transition its recording ended through, where several end alike: a
    /// job of History reads what that one says while the workflow still has it
    /// with the same actions. A record from before has none, and one without it
    /// goes by [`Self::id`] alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_through: Option<crate::workflow::stored::TakenExit>,
}

impl RecordedEnd {
    pub fn of(end: &EndKey) -> Self {
        Self {
            id: end.id.clone(),
            name: end.name.clone(),
            shortcut: end.shortcut.clone(),
            prompt_id: crate::end_steps::recorded_prompt_id(end),
            ended_through: None,
        }
    }
}

/// How a dictation's text got where it went (`dictation_flow::deliver_dictation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum DeliveryWay {
    /// Inserted through DanyWhere's input method (or sent to it, without
    /// its confirmation).
    InputMethod,
    /// Pasted or typed into the application in front with
    /// [`RecordedDelivery::paste_method`].
    Pasted,
    /// Inserted by the "Insert Last Dictation" service, which waited for it.
    Service,
    /// Left on the clipboard, not inserted: without Accessibility, pasting
    /// off, or an application that asked for it there.
    Clipboard,
    /// Not inserted: kept in History, for "Insert Last Dictation" or "Paste
    /// Last Transcript".
    Kept,
    /// "Copy Last Transcript" during the dictation: copied, not inserted.
    Copied,
    /// Left on the clipboard so the selection that went along stays: only
    /// an entry from a build that sent the selection along has it, and
    /// History still says so for it. No dictation goes this way now.
    SelectionKept,
    /// Not inserted: the application in front runs as administrator
    /// (Windows).
    Blocked,
    /// Inserting failed.
    Failed,
}

impl DeliveryWay {
    /// Whether the text went into an application this way.
    pub fn inserted(self) -> bool {
        matches!(self, Self::InputMethod | Self::Pasted | Self::Service)
    }
}

/// How and where a dictation's text went, word for word.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct RecordedDelivery {
    pub way: DeliveryWay,
    /// The paste method, for [`DeliveryWay::Pasted`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paste_method: Option<PasteMethod>,
    /// The application it went into, by name; `None` when it went into
    /// none, or the system didn't say (Linux).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_name: Option<String>,
    /// The text as it went, after the user's hook and a redo for the
    /// application in front; without the end's "Append" text.
    pub text: String,
    /// The end's "Append" text that followed it, in its syntax
    /// (`append_text`); empty: none, as for an entry of a build before
    /// whose spoken instruction reworked a selection. Of an exit whose
    /// steps run in a freer order (`end_run`), what happened after the
    /// text, in order; a key or a text before the text isn't kept here.
    /// Always written, as the frontend's type has it.
    #[serde(default)]
    pub append_text: String,
    /// When (Unix seconds).
    pub at: i64,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::post_process_failure::FailureReason;

    fn end() -> EndKey {
        EndKey {
            id: "end_1795307930035".to_string(),
            name: "Senden".to_string(),
            shortcut: "ctrl+enter".to_string(),
            append_text: "{enter}".to_string(),
            send_context: true,
            post_processes: false,
            prompt_id: String::new(),
            send_collected_context: true,
        }
    }

    #[test]
    fn a_dictation_keeps_its_profile_by_name_and_its_end() {
        let settings = crate::settings::get_default_settings();
        let profile = crate::profiles::Profile {
            id: "profile_1795300000001".to_string(),
            name: "Arbeit".to_string(),
            values: crate::profiles::ProfileValues::from_settings(&settings),
            apps: Vec::new(),
            own: Default::default(),
            own_entries: Default::default(),
            came_from: Vec::new(),
        };
        let profiles = vec![profile.clone()];
        let record = DictationRecord::of_dictation(&profiles, &profile.id, &end(), None, None);
        assert_eq!(
            record.profile,
            Some(StepProfile {
                id: profile.id.clone(),
                name: profile.name.clone(),
            })
        );
        assert_eq!(
            record.end,
            Some(RecordedEnd {
                id: "end_1795307930035".to_string(),
                name: "Senden".to_string(),
                shortcut: "ctrl+enter".to_string(),
                prompt_id: String::new(),
                ended_through: None,
            })
        );
        assert_eq!(record.post_process_failure, None);
        assert_eq!(record.delivered, None);
        // A profile gone meanwhile keeps its id, without a name.
        let gone =
            DictationRecord::of_dictation(&profiles, "profile_1795300000002", &end(), None, None);
        assert_eq!(
            gone.profile,
            Some(StepProfile {
                id: "profile_1795300000002".to_string(),
                name: String::new(),
            })
        );
    }

    #[test]
    fn a_failed_post_processing_keeps_its_reason_as_its_notice_says_it() {
        let settings = crate::settings::get_default_settings();
        let failure = PostProcessFailure::new(&settings, FailureReason::NoCredit);
        let record = DictationRecord::of_dictation(&[], "default", &end(), Some(&failure), None);
        let detail: serde_json::Value =
            serde_json::from_str(record.post_process_failure.as_deref().unwrap()).unwrap();
        assert_eq!(detail["reason"], "no-credit");
        // A reason not known still says that it failed.
        let unknown = DictationRecord::of_dictation(
            &[],
            "default",
            &end(),
            Some(&PostProcessFailure::unknown()),
            None,
        );
        assert_eq!(unknown.post_process_failure.as_deref(), Some("{}"));
    }

    #[test]
    fn a_delivery_reads_back_as_written_and_leaves_out_what_it_lacks() {
        let delivery = RecordedDelivery {
            way: DeliveryWay::Pasted,
            paste_method: Some(PasteMethod::CtrlV),
            app_name: Some("iTerm2".to_string()),
            text: "Hallo Welt".to_string(),
            append_text: String::new(),
            at: 1_795_300_000,
        };
        let json = serde_json::to_string(&delivery).unwrap();
        assert!(json.contains("\"append_text\":\"\""), "{json}");
        assert_eq!(
            serde_json::from_str::<RecordedDelivery>(&json).unwrap(),
            delivery
        );
        let kept = RecordedDelivery {
            way: DeliveryWay::Kept,
            paste_method: None,
            app_name: None,
            ..delivery
        };
        let json = serde_json::to_string(&kept).unwrap();
        assert!(json.contains("\"way\":\"kept\""), "{json}");
        assert!(!json.contains("paste_method") && !json.contains("app_name"));
        assert!(!DeliveryWay::Kept.inserted());
        assert!(DeliveryWay::InputMethod.inserted());
    }

    // Stage 1 of the workflows, session 3: the end's prompt goes into the
    // record, so History can use it again.

    #[test]
    fn a_dictation_keeps_the_prompt_its_end_post_processed_with() {
        let english = EndKey {
            post_processes: true,
            prompt_id: "prompt_1797000000001".to_string(),
            send_collected_context: true,
            ..end()
        };
        assert_eq!(RecordedEnd::of(&english).prompt_id, "prompt_1797000000001");
        let json = serde_json::to_string(&RecordedEnd::of(&english)).unwrap();
        assert!(
            json.contains(r#""prompt_id":"prompt_1797000000001""#),
            "{json}"
        );
        // Without the box the prompt doesn't apply, and isn't kept.
        let without_box = EndKey {
            post_processes: false,
            ..english
        };
        assert_eq!(RecordedEnd::of(&without_box).prompt_id, "");
    }

    #[test]
    fn a_record_from_before_reads_without_a_prompt() {
        let before = r#"{"id":"end_1795307930035","name":"Senden","shortcut":"ctrl+enter"}"#;
        let read: RecordedEnd = serde_json::from_str(before).unwrap();
        assert_eq!(read, RecordedEnd::of(&end()));
        let json = serde_json::to_string(&read).unwrap();
        assert!(json.ends_with(r#","prompt_id":""}"#), "{json}");
    }

    #[test]
    fn the_reason_the_server_did_not_write_it_is_kept_by_its_id() {
        for reason in ServerNeeded::ALL {
            assert_eq!(ServerNeeded::from_id(reason.id()), reason);
            let record = DictationRecord {
                server_needed: Some(reason),
                ..DictationRecord::default()
            };
            let json = serde_json::to_string(&record).unwrap();
            assert_eq!(json, format!(r#"{{"server_needed":"{}"}}"#, reason.id()));
            let read: DictationRecord = serde_json::from_str(&json).unwrap();
            assert_eq!(read, record);
        }
    }

    #[test]
    fn a_reason_this_build_does_not_know_reads_as_unknown_and_none_as_none() {
        assert_eq!(
            ServerNeeded::from_id("quota_used_up"),
            ServerNeeded::Unknown
        );
        let later: DictationRecord =
            serde_json::from_str(r#"{"server_needed":"quota_used_up"}"#).unwrap();
        assert_eq!(later.server_needed, Some(ServerNeeded::Unknown));
        let before: DictationRecord = serde_json::from_str(r#"{"failed_requests":[]}"#).unwrap();
        assert_eq!(before.server_needed, None);
        let null: DictationRecord = serde_json::from_str(r#"{"server_needed":null}"#).unwrap();
        assert_eq!(null.server_needed, None);
        assert_eq!(
            serde_json::to_string(&DictationRecord::default()).unwrap(),
            "{}"
        );
    }
}
