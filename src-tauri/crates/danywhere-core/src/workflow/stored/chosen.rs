//! When a dictation is post-processed, noted in what the page's "Undo" of a
//! change hands back: it puts a whole workflow of before into the layer, so
//! it goes in only as long as the layer has the choice it had once the
//! change was made ([`holds`]), its own or the defaults'. The window may ask
//! for one before it has read that another was chosen.

use serde_json::Value;

use super::layer_values;
use crate::settings::{AppSettings, PostProcessMode};

/// The field the choice is noted in, beside those of `Edit::Replace` and
/// `TemplateUndo`, which don't read it.
const CHOSEN: &str = "chosen";

/// The code of an undo turned down because another choice is in force; the
/// window drops it (`useWorkflowChanges.ts`, `CHOSEN_SINCE`).
pub const CHOSEN_SINCE: &str = "chosen-since";

fn choice_of(settings: &AppSettings, id: &str) -> Option<PostProcessMode> {
    let values = layer_values(settings, id).ok()?;
    Some(values.post_process_mode)
}

/// `undo` of a change in layer `id` that left `after`, with the choice in
/// force there.
pub fn noted(mut undo: Value, after: &AppSettings, id: &str) -> Value {
    let choice = choice_of(after, id).and_then(|choice| serde_json::to_value(choice).ok());
    if let (Value::Object(fields), Some(choice)) = (&mut undo, choice) {
        fields.insert(CHOSEN.to_string(), choice);
    }
    undo
}

/// Whether the choice noted in `undo` is still in force in layer `id`; one
/// that notes none is turned down.
pub fn holds(undo: &Value, now: &AppSettings, id: &str) -> Result<(), String> {
    let noted = undo
        .get(CHOSEN)
        .and_then(|choice| serde_json::from_value::<PostProcessMode>(choice.clone()).ok());
    match choice_of(now, id) {
        // A layer that is gone is refused as such by the undo itself.
        None => Ok(()),
        now if now == noted => Ok(()),
        _ => Err(CHOSEN_SINCE.to_string()),
    }
}
