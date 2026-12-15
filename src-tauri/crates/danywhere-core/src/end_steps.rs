//! DanyWhere: what follows when a dictation ends with an end or hold
//! shortcut, as a sequence of steps, and the prompt an end post-processes
//! with (user, 2026-12-11, questions 271 a and 272 a: stage 1 of the
//! workflows, "der Schluss einer End- oder Haltetaste als freie Folge von
//! Aktionen, darunter ‚Nachbearbeiten mit …' einem bestimmten Prompt").
//!
//! Stage 1 stores no list: an end keeps its fields (`append_text`, the box
//! `post_processes` and `prompt_id`), so a store is read as before and
//! nothing migrates, and its steps are read from them in the one order the
//! delivery runs: post-process, insert, the appended text, the key presses
//! ([`steps_of`]). A freer order (a key before the insertion, text between
//! key presses) needs a delivery that runs the steps one by one; it comes
//! with sending on what was typed during the recording.
//!
//! The end's prompt takes the place of a spoken instruction (272 a): its
//! text goes into the instruction's block, beside the profile's prompts,
//! and a spoken instruction follows it there ([`request_instruction`]).
//! The request carries it as it carries a spoken instruction, to a
//! provider, a DanyWhere server or a Sharplight server alike.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::append_text::AppendKey;
use crate::dictation_record::RecordedEnd;
use crate::end_keys::EndKey;
use crate::settings::{LLMPrompt, PostProcessMode};

/// One step of what follows an end, in the order it runs.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EndStep {
    /// The dictation is post-processed with the profile's prompts and,
    /// with `prompt_id`, that prompt of the library in a spoken
    /// instruction's place (it may since have been deleted).
    PostProcess { prompt_id: Option<String> },
    /// The dictation is inserted into the application in front.
    Insert,
    /// Text appended to the inserted dictation, as it is typed.
    Text { text: String },
    /// A key press after the insertion.
    Key { key: AppendKey },
}

/// What follows `end` in a profile whose post-processing mode is `mode`.
pub fn steps_of(end: &EndKey, mode: PostProcessMode) -> Vec<EndStep> {
    let mut steps = Vec::new();
    if mode.post_processes(end.post_processes) {
        steps.push(EndStep::PostProcess {
            prompt_id: (end.post_processes && !end.prompt_id.trim().is_empty())
                .then(|| end.prompt_id.clone()),
        });
    }
    steps.push(EndStep::Insert);
    let append = crate::append_text::for_value(&end.append_text);
    if !append.text.is_empty() {
        steps.push(EndStep::Text { text: append.text });
    }
    steps.extend(append.keys.into_iter().map(|key| EndStep::Key { key }));
    steps
}

/// The prompt of `library` with the id `prompt_id`, while the library holds
/// it with a text; `None` for an empty id.
fn library_prompt<'a>(prompt_id: &str, library: &'a [LLMPrompt]) -> Option<&'a LLMPrompt> {
    let id = prompt_id.trim();
    if id.is_empty() {
        return None;
    }
    let found = library
        .iter()
        .find(|prompt| prompt.id == id && !prompt.prompt.trim().is_empty());
    if found.is_none() {
        log::warn!(
            "The end's prompt '{id}' is not in the library or has no text; post-processing without it"
        );
    }
    found
}

/// The prompt of `library` that `end` post-processes with: only with its
/// box "Post-process", and only while the library holds it with a text.
pub fn key_prompt<'a>(end: &EndKey, library: &'a [LLMPrompt]) -> Option<&'a LLMPrompt> {
    if !end.post_processes {
        return None;
    }
    library_prompt(&end.prompt_id, library)
}

/// The id of the prompt a dictation that ended with `end` post-processes
/// with, as its History entry keeps it (`RecordedEnd::prompt_id`): the
/// end's, only with its box; empty: none.
pub fn recorded_prompt_id(end: &EndKey) -> String {
    if end.post_processes {
        end.prompt_id.trim().to_string()
    } else {
        String::new()
    }
}

/// The instruction that goes in a spoken instruction's place: `prompt`,
/// then what was spoken. A dictation without text gets the prompt only
/// beside a spoken instruction; alone it would rework nothing (the
/// coordinator's assumption A97, to be decided anew with the context
/// store).
fn instruction_with(
    prompt: Option<&LLMPrompt>,
    transcription: &str,
    spoken: Option<&str>,
) -> Option<String> {
    let spoken = crate::prompt_frame::spoken_instruction_text(spoken);
    if transcription.trim().is_empty() && spoken.is_none() {
        return None;
    }
    match (prompt.map(|prompt| prompt.prompt.trim()), spoken) {
        (Some(prompt), Some(spoken)) => Some(format!("{prompt}\n\n{spoken}")),
        (Some(prompt), None) => Some(prompt.to_string()),
        (None, spoken) => spoken.map(str::to_string),
    }
}

/// The instruction a post-processing of `transcription`, ended with `end`,
/// sends in a spoken instruction's place: the end's prompt, then what was
/// spoken ([`instruction_with`]).
pub fn request_instruction(
    end: &EndKey,
    library: &[LLMPrompt],
    transcription: &str,
    spoken: Option<&str>,
) -> Option<String> {
    instruction_with(key_prompt(end, library), transcription, spoken)
}

/// [`request_instruction`] for a dictation of History, whose entry keeps
/// the end it took as `recorded` (`DictationRecord::end`): for transcribing
/// it again, or post-processing it again as it was dictated. An entry made
/// before it kept the end's prompt, or without an end, has none.
pub fn recorded_request_instruction(
    recorded: Option<&RecordedEnd>,
    library: &[LLMPrompt],
    transcription: &str,
    spoken: Option<&str>,
) -> Option<String> {
    let prompt = recorded.and_then(|end| library_prompt(&end.prompt_id, library));
    instruction_with(prompt, transcription, spoken)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENGLISH: &str = "prompt_1797000000001";

    fn library() -> Vec<LLMPrompt> {
        vec![
            LLMPrompt {
                id: "diktat_de".to_string(),
                name: "Diktat (DE/EN)".to_string(),
                prompt: "Fix the dictation.".to_string(),
            },
            LLMPrompt {
                id: ENGLISH.to_string(),
                name: "Auf Englisch".to_string(),
                prompt: "  Translate into English.\n".to_string(),
            },
            LLMPrompt {
                id: "empty".to_string(),
                name: "Leer".to_string(),
                prompt: "  ".to_string(),
            },
        ]
    }

    fn end(append_text: &str, post_processes: bool, prompt_id: &str) -> EndKey {
        EndKey {
            id: "end_1797000000002".to_string(),
            shortcut: "ctrl+e".to_string(),
            append_text: append_text.to_string(),
            post_processes,
            prompt_id: prompt_id.to_string(),
            send_collected_context: true,
            ..EndKey::default()
        }
    }

    const ON_REQUEST: PostProcessMode = PostProcessMode::WithInstructionKey;

    #[test]
    fn an_end_that_sends_enter_inserts_then_presses_it() {
        assert_eq!(
            steps_of(&end("{Enter}", false, ""), ON_REQUEST),
            vec![
                EndStep::Insert,
                EndStep::Key {
                    key: AppendKey::Enter
                }
            ]
        );
    }

    #[test]
    fn an_appended_paragraph_is_text_after_the_insertion() {
        assert_eq!(
            steps_of(&end(r"\n\n", false, ""), ON_REQUEST),
            vec![
                EndStep::Insert,
                EndStep::Text {
                    text: "\n\n".to_string()
                }
            ]
        );
    }

    #[test]
    fn tab_then_enter_are_two_key_presses_in_their_order() {
        assert_eq!(
            steps_of(&end(r"\s{Tab}{Enter}", false, ""), ON_REQUEST),
            vec![
                EndStep::Insert,
                EndStep::Text {
                    text: " ".to_string()
                },
                EndStep::Key {
                    key: AppendKey::Tab
                },
                EndStep::Key {
                    key: AppendKey::Enter
                },
            ]
        );
    }

    #[test]
    fn the_box_post_processes_first_with_the_ends_prompt() {
        assert_eq!(
            steps_of(&end("", true, ENGLISH), ON_REQUEST),
            vec![
                EndStep::PostProcess {
                    prompt_id: Some(ENGLISH.to_string())
                },
                EndStep::Insert,
            ]
        );
        assert_eq!(
            steps_of(&end("", true, ""), ON_REQUEST),
            vec![EndStep::PostProcess { prompt_id: None }, EndStep::Insert]
        );
    }

    #[test]
    fn the_profiles_mode_decides_whether_it_post_processes() {
        assert_eq!(
            steps_of(&end("", true, ENGLISH), PostProcessMode::Never),
            vec![EndStep::Insert]
        );
        // "Always" post-processes every end; a prompt goes only with the box.
        assert_eq!(
            steps_of(&end("", false, ENGLISH), PostProcessMode::Always),
            vec![EndStep::PostProcess { prompt_id: None }, EndStep::Insert]
        );
    }

    #[test]
    fn the_ends_prompt_is_the_instruction() {
        assert_eq!(
            request_instruction(&end("", true, ENGLISH), &library(), "hallo", None).as_deref(),
            Some("Translate into English.")
        );
        assert_eq!(
            key_prompt(&end("", true, ENGLISH), &library()).map(|prompt| prompt.id.as_str()),
            Some(ENGLISH)
        );
    }

    #[test]
    fn a_spoken_instruction_follows_the_ends_prompt() {
        assert_eq!(
            request_instruction(
                &end("", true, ENGLISH),
                &library(),
                "hallo",
                Some(" mach es kürzer ")
            )
            .as_deref(),
            Some("Translate into English.\n\nmach es kürzer")
        );
    }

    #[test]
    fn without_the_box_only_what_was_spoken_counts() {
        let without_box = end("", false, ENGLISH);
        assert_eq!(
            request_instruction(&without_box, &library(), "hallo", None),
            None
        );
        assert_eq!(
            request_instruction(&without_box, &library(), "hallo", Some("kürzer")).as_deref(),
            Some("kürzer")
        );
        assert!(key_prompt(&without_box, &library()).is_none());
    }

    #[test]
    fn a_deleted_or_empty_prompt_is_skipped() {
        for id in ["prompt_gone", "empty", ""] {
            let with_box = end("", true, id);
            assert_eq!(
                request_instruction(&with_box, &library(), "hallo", None),
                None,
                "{id}"
            );
            assert!(key_prompt(&with_box, &library()).is_none(), "{id}");
        }
    }

    #[test]
    fn a_dictation_without_text_gets_the_prompt_only_beside_a_spoken_instruction() {
        let with_prompt = end("", true, ENGLISH);
        assert_eq!(
            request_instruction(&with_prompt, &library(), " \n", None),
            None
        );
        assert_eq!(
            request_instruction(&with_prompt, &library(), "", Some("schreib eine Absage"))
                .as_deref(),
            Some("Translate into English.\n\nschreib eine Absage")
        );
    }

    // Stage 1, session 3: a dictation of History is transcribed or
    // post-processed again with the prompt of the end it took.

    #[test]
    fn an_entry_keeps_the_ends_prompt_only_with_its_box() {
        assert_eq!(recorded_prompt_id(&end("", true, ENGLISH)), ENGLISH);
        assert_eq!(recorded_prompt_id(&end("", false, ENGLISH)), "");
        assert_eq!(recorded_prompt_id(&end("", true, "  ")), "");
    }

    fn recorded(prompt_id: &str) -> RecordedEnd {
        RecordedEnd {
            id: "end_1797000000002".to_string(),
            name: "Auf Englisch".to_string(),
            shortcut: "ctrl+e".to_string(),
            prompt_id: prompt_id.to_string(),
        }
    }

    #[test]
    fn an_entry_is_post_processed_again_with_the_prompt_its_end_had() {
        let english = recorded(ENGLISH);
        assert_eq!(
            recorded_request_instruction(Some(&english), &library(), "hallo", None).as_deref(),
            Some("Translate into English.")
        );
        assert_eq!(
            recorded_request_instruction(Some(&english), &library(), "hallo", Some("kürzer"))
                .as_deref(),
            Some("Translate into English.\n\nkürzer")
        );
    }

    #[test]
    fn an_entry_without_the_ends_prompt_goes_with_what_was_spoken() {
        for end in [None, Some(recorded("")), Some(recorded("prompt_gone"))] {
            assert_eq!(
                recorded_request_instruction(end.as_ref(), &library(), "hallo", None),
                None,
                "{end:?}"
            );
            assert_eq!(
                recorded_request_instruction(end.as_ref(), &library(), "hallo", Some("kürzer"))
                    .as_deref(),
                Some("kürzer"),
                "{end:?}"
            );
        }
        // Without text, the prompt only beside a spoken instruction (A97).
        assert_eq!(
            recorded_request_instruction(Some(&recorded(ENGLISH)), &library(), "", None),
            None
        );
    }

    #[test]
    fn an_end_of_an_older_store_has_no_prompt() {
        let stored: EndKey = serde_json::from_str(
            r#"{"id":"direct_enter","name":"Enter","shortcut":"return","append_text":"{Enter}","send_context":true,"post_processes":true}"#,
        )
        .expect("an end of 0.9.7");
        assert_eq!(stored.prompt_id, "");
        assert_eq!(
            steps_of(&stored, ON_REQUEST),
            vec![
                EndStep::PostProcess { prompt_id: None },
                EndStep::Insert,
                EndStep::Key {
                    key: AppendKey::Enter
                },
            ]
        );
    }
}
