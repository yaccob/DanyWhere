//! DanyWhere: what follows when a dictation ends with an end or hold
//! shortcut, as the steps of the workflow (`workflow::Step`), and the
//! prompt an end post-processes with (user, 2026-12-11, questions 271 a and
//! 272 a: stage 1 of the workflows, "der Schluss einer End- oder Haltetaste
//! als freie Folge von Aktionen, darunter ‚Nachbearbeiten mit …' einem
//! bestimmten Prompt").
//!
//! Stage 1 stores no list: an end keeps its fields (`append_text`, the box
//! `post_processes` and `prompt_id`), so a store is read as before and
//! nothing migrates. This is the one place that reads an end's steps from
//! them, in today's order: stop, recognize, post-process, History, insert,
//! the appended text, the key presses, everything typed meanwhile
//! ([`steps_of`], [`delivery_steps`]).
//! `workflow::from_lists` builds a workflow's exits with it, and the
//! dictation's flow delivers by it, step after step
//! (`end_run::plan`), so a freer order a workflow holds runs as it
//! stands.
//!
//! The end's prompt takes the place of a spoken instruction (272 a): its
//! text goes into the instruction's block, beside the profile's prompts,
//! and a spoken instruction follows it there ([`request_instruction`]).
//! The request carries it as it carries a spoken instruction, to a
//! provider, a DanyWhere server or a Sharplight server alike.

use crate::append_text::KeyPlatform;
use crate::dictation_record::RecordedEnd;
use crate::end_keys::EndKey;
use crate::settings::{LLMPrompt, PostProcessMode};
use crate::workflow::{Action, PiecesOverride, RuleOverride, Step};

/// What follows `end` in a profile whose post-processing mode is `mode`:
/// in an instruction (`instruction`), or after a command that asks for
/// post-processing (`asked`); with the key names of `platform`. The pieces'
/// rule is the end's own where it keeps the context back.
pub fn steps_of(
    end: &EndKey,
    mode: PostProcessMode,
    instruction: bool,
    asked: bool,
    platform: KeyPlatform,
) -> (Vec<Step>, Option<PiecesOverride>) {
    let post_process = if instruction {
        Some(Action::PostProcessWithInstruction)
    } else {
        mode.post_processes(asked || end.post_processes)
            .then_some(Action::PostProcess)
    };
    let mut steps = vec![Step::of(Action::StopRecording), Step::of(Action::Recognize)];
    let mut pieces = None;
    if let Some(action) = post_process {
        // The end's prompt only with its box "Post-process".
        let prompt = end.prompt_id.trim();
        steps.push(Step {
            prompt_id: (end.post_processes && !prompt.is_empty()).then(|| prompt.to_string()),
            earlier_dictations: end.send_context.then_some(true),
            ..Step::of(action)
        });
        if !end.send_collected_context {
            pieces = Some(PiecesOverride {
                context: Some(RuleOverride {
                    along: Some(false),
                    ..RuleOverride::default()
                }),
                ..PiecesOverride::default()
            });
        }
    }
    steps.push(Step::of(Action::History));
    steps.extend(delivery_steps(end, platform));
    (steps, pieces)
}

/// `steps`, an end's as [`steps_of`] makes them, with the check of the
/// word lists' names right after the recognition where `check` and they
/// don't post-process (`word_list_check::names_checked`): the lists'
/// workflow shows the layer's switch `word_list_llm_check` so.
pub fn with_name_check(mut steps: Vec<Step>, check: bool) -> Vec<Step> {
    let post_processes = steps.iter().any(|step| {
        matches!(
            step.action,
            Action::PostProcess | Action::PostProcessWithInstruction
        )
    });
    let cuts = steps
        .iter()
        .any(|step| step.action == Action::StartInstruction);
    if check && !post_processes && !cuts {
        if let Some(at) = steps
            .iter()
            .position(|step| step.action == Action::Recognize)
        {
            steps.insert(at + 1, Step::of(Action::CheckNames));
        }
    }
    steps
}

/// Whether `steps` check the names of the word lists.
pub fn checks_names(steps: &[Step]) -> bool {
    steps.iter().any(|step| step.action == Action::CheckNames)
}

/// One exit's steps and its own rule for the pieces, as a dictation's end
/// or start reads its values from them (`workflow::ExitValues::of`).
#[derive(Debug, Clone, PartialEq)]
pub struct ExitSteps {
    pub steps: Vec<Step>,
    pub pieces: Option<PiecesOverride>,
}

impl ExitSteps {
    /// What these steps run with in a layer of values `layer`, under
    /// `defaults`, those of the workflow the dictation runs with
    /// (`workflow::stored::defaults_for`, `workflow::stored::defaults_in`):
    /// they count where the steps and the pieces' rule say nothing.
    pub fn values_in(
        &self,
        layer: &crate::profiles::ProfileValues,
        defaults: &crate::workflow::Defaults,
    ) -> crate::workflow::ExitValues {
        crate::workflow::ExitValues::of(&self.steps, self.pieces.as_ref(), defaults, layer)
    }

    /// The steps of the exit `end` takes, read for their values, with its
    /// post-processing step as it is after an instruction ([`steps_of`]
    /// with `instruction`, which every mode gives one): its prompt and
    /// whether earlier dictations and the collected context go along are
    /// the end's whether the dictation post-processes because of the end,
    /// because an instruction followed, or not at all, as before; a
    /// dictation that doesn't post-process reads none of them.
    pub fn of_end(end: &EndKey, mode: PostProcessMode) -> Self {
        let (steps, pieces) = steps_of(end, mode, true, false, KeyPlatform::current());
        Self { steps, pieces }
    }

    /// These steps, an exit's as a person changed them, read over
    /// `listed`, those its end makes ([`Self::of_end`]): where they have no
    /// post-processing step, `listed`'s goes along, so the end's prompt and
    /// what goes along still read as after an instruction, and `listed`'s
    /// rule for the pieces where they have none. Where they post-process,
    /// their own word counts alone: a rule a person set back to "Default"
    /// is the workflow's default, as the page shows it.
    pub fn over(mut self, listed: Self) -> Self {
        let has = |steps: &[Step]| {
            steps
                .iter()
                .any(|step| step.action == crate::workflow::Action::PostProcess)
        };
        if !has(&self.steps) {
            if let Some(step) = listed
                .steps
                .iter()
                .find(|step| step.action == crate::workflow::Action::PostProcess)
            {
                self.steps.push(step.clone());
            }
        }
        let post_processes = self
            .steps
            .iter()
            .any(|step| crate::workflow::step_values::post_processes(&step.action));
        if self.pieces.is_none() && !post_processes {
            self.pieces = listed.pieces;
        }
        self
    }

    /// The steps of a start that begins a recording: the start alone, with
    /// no value of its own, as `workflow::from_lists` makes every start.
    pub fn of_start() -> Self {
        Self {
            steps: vec![Step::of(Action::StartRecording)],
            pieces: None,
        }
    }
}

/// Has `steps`, an end's, append everything typed meanwhile
/// ([`Action::AppendTyped`]), where `on`, or not. Where they don't yet, it
/// comes last, after what the end itself types and presses.
pub fn append_typed(steps: &mut Vec<Step>, on: bool) {
    let appends = |step: &Step| step.action == Action::AppendTyped;
    if !on {
        steps.retain(|step| !appends(step));
    } else if !steps.iter().any(appends) {
        steps.push(Step::of(Action::AppendTyped));
    }
}

/// The steps that take `end`'s text where it goes, once it is recognized
/// and post-processed: insert, the appended text, the key presses, with the
/// key names of `platform`, and what was typed meanwhile.
pub fn delivery_steps(end: &EndKey, platform: KeyPlatform) -> Vec<Step> {
    let mut steps = vec![Step::of(Action::Insert)];
    let append = crate::append_text::for_value(&end.append_text);
    if !append.text.is_empty() {
        steps.push(Step::type_text(&append.text));
    }
    for key in append.keys {
        steps.push(Step::with_key(Action::SendKey, &key.name(platform)));
    }
    append_typed(&mut steps, true);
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

/// The instruction a post-processing of `transcription` sends in a spoken
/// instruction's place where its step names the prompt `prompt_id`
/// (`workflow::ExitValues::prompt_id`): that prompt while the library holds
/// it with a text, then what was spoken ([`instruction_with`]).
pub fn step_request_instruction(
    prompt_id: Option<&str>,
    library: &[LLMPrompt],
    transcription: &str,
    spoken: Option<&str>,
) -> Option<String> {
    let prompt = prompt_id.and_then(|id| library_prompt(id, library));
    instruction_with(prompt, transcription, spoken)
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

    /// The steps after a plain end with `end`, on macOS, as words:
    /// `post_process[:prompt]`, `insert`, `text:…`, `key:…`.
    fn words(end: &EndKey, mode: PostProcessMode) -> Vec<String> {
        steps_of(end, mode, false, false, KeyPlatform::Macos)
            .0
            .iter()
            .filter_map(|step| match &step.action {
                Action::StopRecording
                | Action::Recognize
                | Action::History
                | Action::AppendTyped => None,
                Action::PostProcess => Some(match &step.prompt_id {
                    Some(id) => format!("post_process:{id}"),
                    None => "post_process".to_string(),
                }),
                Action::Insert => Some("insert".to_string()),
                Action::TypeText => Some(format!("text:{}", step.text.clone().unwrap_or_default())),
                Action::SendKey => Some(format!("key:{}", step.key.clone().unwrap_or_default())),
                other => Some(format!("{other:?}")),
            })
            .collect()
    }

    #[test]
    fn an_end_that_sends_enter_inserts_then_presses_it() {
        assert_eq!(
            words(&end("{Enter}", false, ""), ON_REQUEST),
            ["insert", "key:Enter"]
        );
    }

    #[test]
    fn an_appended_paragraph_is_text_after_the_insertion() {
        assert_eq!(
            words(&end(r"\n\n", false, ""), ON_REQUEST),
            ["insert", "text:\n\n"]
        );
    }

    #[test]
    fn tab_then_enter_are_two_key_presses_in_their_order() {
        assert_eq!(
            words(&end(r"\s{Tab}{Enter}", false, ""), ON_REQUEST),
            ["insert", "text: ", "key:Tab", "key:Enter"]
        );
    }

    #[test]
    fn the_box_post_processes_first_with_the_ends_prompt() {
        assert_eq!(
            words(&end("", true, ENGLISH), ON_REQUEST),
            [format!("post_process:{ENGLISH}"), "insert".to_string()]
        );
        assert_eq!(
            words(&end("", true, ""), ON_REQUEST),
            ["post_process", "insert"]
        );
    }

    #[test]
    fn the_profiles_mode_decides_whether_it_post_processes() {
        assert_eq!(
            words(&end("", true, ENGLISH), PostProcessMode::Never),
            ["insert"]
        );
        // "Always" post-processes every end; a prompt goes only with the box.
        assert_eq!(
            words(&end("", false, ENGLISH), PostProcessMode::Always),
            ["post_process", "insert"]
        );
    }

    #[test]
    fn every_step_stops_recognizes_and_keeps_the_entry_before_it_delivers() {
        let (steps, pieces) = steps_of(
            &end("{Enter}", true, ""),
            ON_REQUEST,
            false,
            false,
            KeyPlatform::Windows,
        );
        let actions: Vec<Action> = steps.iter().map(|step| step.action.clone()).collect();
        assert_eq!(
            actions,
            [
                Action::StopRecording,
                Action::Recognize,
                Action::PostProcess,
                Action::History,
                Action::Insert,
                Action::SendKey,
                Action::AppendTyped
            ]
        );
        assert_eq!(pieces, None);
        assert_eq!(
            delivery_steps(&end("{Enter}", true, ""), KeyPlatform::Windows),
            steps[4..]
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
            ended_through: None,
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
            words(&stored, ON_REQUEST),
            ["post_process", "insert", "key:Enter"]
        );
    }
}
