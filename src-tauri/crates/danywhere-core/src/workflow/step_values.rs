//! The values a step runs with: the workflow's defaults, and the step's own
//! value only where it differs (plan of the workflows, 1b and 1d).
//!
//! **The defaults are a view, never a copy.** A workflow's defaults are the
//! 43 values of its layer ([`PARAMETERS`]), the defaults' or a profile's
//! `ProfileValues`, each inherited from the defaults' layer value by value
//! as before (`profile_layers`), and two that lived only at an end key:
//! whether earlier dictations go along ([`Defaults::earlier_dictations`],
//! out of the box no) and whether the collected context goes along (the
//! context's [`super::PieceRule::along`] in [`Defaults::pieces`], out of the
//! box yes). Every workflow [`super::from_lists`] makes has the factory's
//! ([`Defaults::factory`]); an end key that differs from them becomes the
//! step's or the exit's own value there (`end_steps::steps_of`). In one a
//! person changed they are what the page set, and a dictation reads them of
//! the workflow it runs with (`stored::defaults_in`, `stored::defaults_for`).
//!
//! **A step's own values** are [`Step::values`]: a value of one of the 43
//! by its name, only where it differs. Beside them a post-processing step
//! may hold its prompt ([`Step::prompt_id`], which has no default) and
//! whether earlier dictations go along ([`Step::earlier_dictations`]); an
//! exit may hold whether the collected context goes along
//! ([`super::Exit::pieces`]). A step's own value replaces the layer's whole,
//! a list too: it isn't merged entry by entry.
//!
//! **One way to read them:** [`ExitValues::of`] gives what the steps of
//! one exit run with: the layer's values with each step's own laid over
//! those of its action ([`Parameter::actions`]), the prompt, and the two.
//! The dictation's start (`dictation_start::ProfileStart`), its end
//! (`dictation_snapshot::build`, and through it every reading of the
//! dictation's settings and values in `dictation_flow` and the paste) and
//! the expected end at the start (`dictation_start::plan_start`) read
//! through it.
//!
//! **What a value changes on each system.** The values do on every system
//! what the profile's value does there today; a step changes only which
//! value runs. Those whose effect differs by system:
//! `paste_method` (Ctrl+Shift+V and Shift+Insert are Linux's and Windows'
//! ways, "Direct" types on every system), `typing_tool` (Linux only; the
//! other systems leave it unused), `clamshell_microphone` and
//! `airpods_mode` (macOS only; elsewhere unused), and on macOS a dictation
//! without Accessibility goes through DanyWhere's input source whatever
//! the paste method says (`delivery::insertion`). Every other value means
//! the same on macOS, Windows and Linux.

use std::collections::BTreeMap;

use serde_json::Value;

use super::model::{Action, Defaults, Pieces, PiecesOverride, Step};
use crate::profiles::ProfileValues;

/// One of the 43 values a step may hold a value of its own for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Parameter {
    /// Its name, the field's of `ProfileValues`.
    pub name: &'static str,
    /// The actions that run with it: only a step of one of them may hold
    /// it.
    pub actions: &'static [Action],
}

const RECORDING: &[Action] = &[
    Action::StartRecording,
    Action::StartSecret,
    Action::RevealRecording,
];
/// The sounds play at the start and at the end of a recording.
const RECORDING_AND_STOP: &[Action] = &[
    Action::StartRecording,
    Action::StartSecret,
    Action::RevealRecording,
    Action::StopRecording,
];
const RECOGNITION: &[Action] = &[Action::Recognize];
const POST_PROCESSING: &[Action] = &[Action::PostProcess, Action::PostProcessWithInstruction];
const INSERTING: &[Action] = &[Action::Insert];
/// The done sound plays after the text went in or onto the clipboard.
const INSERTING_OR_CLIPBOARD: &[Action] = &[Action::Insert, Action::Clipboard];

macro_rules! parameters {
    ($($name:literal => $actions:expr),* $(,)?) => {
        /// The 43 values of a layer that are a workflow's defaults (plan of
        /// the workflows, 1d), each with the actions that run with it.
        pub const PARAMETERS: &[Parameter] = &[
            $(Parameter { name: $name, actions: $actions },)*
        ];
    };
}

parameters! {
    // A1 to A3: the recording.
    "selected_microphone" => RECORDING,
    "selected_channel" => RECORDING,
    "clamshell_microphone" => RECORDING,
    "audio_feedback" => RECORDING_AND_STOP,
    "audio_feedback_volume" => RECORDING_AND_STOP,
    "sound_theme" => RECORDING_AND_STOP,
    "selected_output_device" => RECORDING_AND_STOP,
    "mute_while_recording" => RECORDING,
    "raise_microphone_level" => RECORDING,
    "airpods_mode" => RECORDING,
    "overlay_style" => RECORDING,
    "overlay_position" => RECORDING,
    "live_preview_beside_model" => RECORDING,
    "vad_enabled" => RECORDING,
    // A7: recognizing.
    "selected_model" => RECOGNITION,
    "selected_language" => RECOGNITION,
    "spoken_languages" => RECOGNITION,
    "language_detection" => RECOGNITION,
    "language_detection_window_secs" => RECOGNITION,
    "translate_to_english" => RECOGNITION,
    "chinese_script" => RECOGNITION,
    "profile_words" => RECOGNITION,
    "word_lists" => RECOGNITION,
    "active_word_list_id" => RECOGNITION,
    "custom_words" => RECOGNITION,
    "filler_word_removal_enabled" => RECOGNITION,
    "custom_filler_words" => RECOGNITION,
    "long_form_chunking" => RECOGNITION,
    // A9 and A10: post-processing.
    "post_process_provider_id" => POST_PROCESSING,
    "post_process_models" => POST_PROCESSING,
    "post_process_efforts" => POST_PROCESSING,
    "post_process_prompt_order" => POST_PROCESSING,
    "post_process_timeout_secs" => POST_PROCESSING,
    "context_age_limit_minutes" => POST_PROCESSING,
    "context_max_entries" => POST_PROCESSING,
    "context_char_budget" => POST_PROCESSING,
    "context_scope" => POST_PROCESSING,
    // A12 and A13: the text's way in.
    "paste_method" => INSERTING,
    "typing_tool" => INSERTING,
    "external_script_path" => INSERTING,
    "clipboard_handling" => INSERTING,
    "clipboard_notice_ms" => INSERTING,
    "done_sound" => INSERTING_OR_CLIPBOARD,
}

/// The parameter named `name`, if it is one of the 43.
pub fn parameter(name: &str) -> Option<&'static Parameter> {
    PARAMETERS.iter().find(|parameter| parameter.name == name)
}

/// Whether a step of `action` post-processes: it may hold a prompt and
/// whether earlier dictations go along.
pub fn post_processes(action: &Action) -> bool {
    POST_PROCESSING.contains(action)
}

/// What one of a step's own values is wrong in, for the checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    /// No parameter of this name.
    Unknown,
    /// A parameter of another action.
    NotOfAction,
    /// A value that doesn't read as the parameter's kind.
    Kind,
}

/// `name` with `value` on a step of `action`: `None` where it may run.
pub fn wrong(action: &Action, name: &str, value: &Value) -> Option<Wrong> {
    let Some(parameter) = parameter(name) else {
        return Some(Wrong::Unknown);
    };
    if !parameter.actions.contains(action) {
        return Some(Wrong::NotOfAction);
    }
    laid_over(&ProfileValues::default(), [(name, value)])
        .is_err()
        .then_some(Wrong::Kind)
}

/// `layer` with `own` laid over it, value by value; `Err` names the first
/// value that doesn't read.
fn laid_over<'a>(
    layer: &ProfileValues,
    own: impl IntoIterator<Item = (&'a str, &'a Value)>,
) -> Result<ProfileValues, String> {
    let mut fields = match serde_json::to_value(layer) {
        Ok(Value::Object(fields)) => fields,
        _ => return Err("profile values that don't serialize".to_string()),
    };
    for (name, value) in own {
        fields.insert(name.to_string(), value.clone());
        // Each value by itself, so the one that doesn't read is named.
        serde_json::from_value::<ProfileValues>(Value::Object(fields.clone()))
            .map_err(|error| format!("{name}: {error}"))?;
    }
    serde_json::from_value(Value::Object(fields)).map_err(|error| error.to_string())
}

/// What the steps of one exit run with.
#[derive(Debug, Clone, PartialEq)]
pub struct ExitValues {
    /// The layer's values with each step's own laid over those of its
    /// action.
    pub values: ProfileValues,
    /// Whether a step's own value differs from the layer's: else `values`
    /// is the layer's as it was handed in.
    pub own: bool,
    /// The prompt its post-processing step names; `None`: none.
    pub prompt_id: Option<String>,
    /// Whether earlier dictations go along with its post-processing.
    pub earlier_dictations: bool,
    /// Whether the collected context goes along with its post-processing:
    /// `pieces.context.along`.
    pub collected_context: bool,
    /// What becomes of the collected pieces: the factory's rule, the
    /// workflow's defaults and the exit's own deviation laid over it
    /// ([`Along::pieces`]).
    pub pieces: Pieces,
}

impl ExitValues {
    /// What `steps`, an exit's, run with in a workflow whose defaults are
    /// `defaults` and whose layer's values are `layer`; `pieces` is the
    /// exit's own rule for the pieces. A value a step may not hold, or
    /// that doesn't read, is left out and the log says which (the checks
    /// make such a workflow an error, so a workflow that runs has none);
    /// where two steps hold the same value, the later one's counts.
    pub fn of(
        steps: &[Step],
        pieces: Option<&PiecesOverride>,
        defaults: &Defaults,
        layer: &ProfileValues,
    ) -> Self {
        let mut own: BTreeMap<&str, &Value> = BTreeMap::new();
        for step in steps {
            for (name, value) in &step.values {
                match wrong(&step.action, name, value) {
                    None => {
                        own.insert(name.as_str(), value);
                    }
                    Some(wrong) => log::warn!(
                        "A step's own value '{name}' is left out ({wrong:?}); the layer's runs"
                    ),
                }
            }
        }
        let values = if own.is_empty() {
            layer.clone()
        } else {
            laid_over(layer, own.iter().map(|(name, value)| (*name, *value))).unwrap_or_else(
                |reason| {
                    log::warn!("A step's own values are left out: {reason}");
                    layer.clone()
                },
            )
        };
        let along = Along::of(steps, pieces, defaults);
        Self {
            own: values != *layer,
            values,
            prompt_id: along.prompt_id,
            earlier_dictations: along.earlier_dictations,
            collected_context: along.collected_context,
            pieces: along.pieces,
        }
    }
}

/// What an exit's post-processing takes along, read from its steps alone,
/// without the layer's values: the part of [`ExitValues::of`] that
/// `workflow::ends::end_of` reads too, so both read it by one rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Along {
    /// The prompt its post-processing step names; `None`: none.
    pub prompt_id: Option<String>,
    /// Whether earlier dictations go along with its post-processing.
    pub earlier_dictations: bool,
    /// Whether the collected context goes along with its post-processing.
    pub collected_context: bool,
    /// What becomes of the collected pieces, the text pieces and the
    /// context apart: [`Pieces::factory`], then the workflow's defaults,
    /// then the exit's own deviation.
    pub pieces: Pieces,
}

impl Along {
    /// What `steps`, an exit's, take along in a workflow whose defaults
    /// are `defaults`; `pieces` is the exit's own rule for the pieces.
    /// Whether the exit post-processes at all is the caller's to ask: the
    /// two switches say what would go along if it did.
    pub fn of(steps: &[Step], pieces: Option<&PiecesOverride>, defaults: &Defaults) -> Self {
        let post_process = steps.iter().find(|step| post_processes(&step.action));
        let rule = Pieces::factory().with(Some(&defaults.pieces)).with(pieces);
        Self {
            prompt_id: post_process
                .and_then(|step| step.prompt_id.as_deref())
                .map(str::trim)
                .filter(|id| !id.is_empty())
                .map(str::to_string),
            earlier_dictations: post_process
                .and_then(|step| step.earlier_dictations)
                .unwrap_or(defaults.earlier_dictations),
            collected_context: rule.context.along,
            pieces: rule,
        }
    }
}
