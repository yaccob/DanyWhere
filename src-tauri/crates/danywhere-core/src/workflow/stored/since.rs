//! What the page's "Undo" of a change would write over, as the change left
//! it, noted in what that hands back: an undo puts whole workflows back,
//! with their lists and the choice when a dictation is post-processed, so it
//! goes in only as long as all of that still stands in every layer it writes
//! to ([`holds`]), and while no other layer loses a workflow a person
//! changed by it and the one it brings back holds ([`loses_a_workflow`]).
//! The window may ask for one before it has read that something changed.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use super::beside_lists::{made_anew, once_stored, replaced};
use super::noted_own::noted_for;
use super::template::TemplateUndo;
use super::{bare, canonical, check_names, layer_values, lossless, of_layer, FIELD, FROM_LISTS};
use crate::append_text::KeyPlatform;
use crate::settings::AppSettings;
use crate::workflow::model::Stored;

/// The field it is noted in, beside those of `Edit::Replace` and
/// `TemplateUndo`, which don't read it.
pub(in crate::workflow) const LEFT: &str = "left";

/// The code of an undo turned down because something it writes over changed
/// since; the window drops it (`useWorkflowChanges.ts`, `CHANGED_SINCE`).
pub const CHANGED_SINCE: &str = "changed-since";

/// The SHA-256, in hex, of what `undo` writes over in layer `id` of
/// `settings`, which are settled: the workflow in force, however its exits
/// are numbered, the choice in force and the switch of the names' check; for
/// one that puts the lists back ([`TemplateUndo`]) those too, with what a
/// profile holds as its own. `None` for a layer that isn't there.
fn stands(undo: &Value, settings: &AppSettings, id: &str) -> Option<String> {
    let values = layer_values(settings, id).ok()?;
    let stored = check_names::moved_in(values.workflow?, values.word_list_llm_check);
    let workflow = match Stored::read(&stored) {
        Stored::Known(workflow) => {
            let workflow = bare(&workflow);
            let defaults = &workflow.defaults;
            format!("{:?}", (workflow.hold_ms, defaults, canonical(&workflow)))
        }
        _ => {
            let mut stored = stored;
            stored.as_object_mut()?.remove(FROM_LISTS);
            stored.to_string()
        }
    };
    let mut told = json!([
        workflow,
        values.post_process_mode,
        values.word_list_llm_check
    ]);
    if let Ok(undo) = serde_json::from_value::<TemplateUndo>(undo.clone()) {
        let mut now = TemplateUndo::of(settings, id).ok()?;
        now.own.remove(FIELD);
        now.own_entries.retain(|_, held| !held.is_empty());
        // Of what the profiles switched off, only what the undo does again.
        let mut off = undo.switched_off;
        for (profile, lists) in &mut off {
            let now = now.switched_off.get(profile);
            for (list, ids) in lists {
                let now = now.and_then(|lists| lists.get(list));
                ids.retain(|id| now.is_some_and(|now| now.contains(id)));
            }
        }
        told = json!([told, now.lists, now.own, now.own_entries, off]);
    }
    let digest = Sha256::digest(told.to_string().as_bytes());
    Some(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// `undo` of a change in layer `id` that left `after`, which is settled.
pub(super) fn noted(mut undo: Value, after: &AppSettings, id: &str) -> Value {
    let left = stands(&undo, after, id);
    if let (Value::Object(fields), Some(left)) = (&mut undo, left) {
        fields.insert(LEFT.to_string(), Value::String(left));
    }
    undo
}

/// [`noted`] of a change of layer `id` of `before` that made `made`, which
/// isn't stored yet.
pub fn noted_once_stored(
    undo: Value,
    before: &AppSettings,
    made: &AppSettings,
    id: &str,
    platform: KeyPlatform,
) -> Value {
    noted(undo, &once_stored(before, made, platform), id)
}

/// `next`, `before` with a change in it, as it is once stored.
pub fn settled(before: &AppSettings, next: &AppSettings, platform: KeyPlatform) -> AppSettings {
    once_stored(before, next, platform)
}

/// What brings layer `id` from `after`, which is settled, back to `before`,
/// as a [`TemplateUndo`] with its note; `None` for a layer that isn't there.
pub fn back_to(before: &AppSettings, after: &AppSettings, id: &str) -> Option<Value> {
    let back = TemplateUndo::of(before, id).ok()?.noting(before, after);
    let back = serde_json::to_value(back).ok()?;
    Some(noted(back, after, id))
}

/// Whether `next`, a change of `after`, holds once stored what `before`
/// does in the defaults and in every profile.
pub fn same_values(
    before: &AppSettings,
    next: &AppSettings,
    after: &AppSettings,
    platform: KeyPlatform,
) -> bool {
    let next = once_stored(after, next, platform);
    let layers = |settings: &AppSettings| {
        serde_json::to_value((&settings.default_values, &settings.profiles)).ok()
    };
    let (is, was) = (layers(&next), layers(before));
    is.is_some() && is == was
}

/// Whether what `undo` writes over in layer `id` still stands as the change
/// left it; one that notes nothing is turned down, and one of a layer that
/// is gone.
pub fn holds(undo: &Value, now: &AppSettings, id: &str) -> Result<(), String> {
    let left = undo.get(LEFT).and_then(Value::as_str);
    match stands(undo, now, id) {
        Some(stands) if left == Some(stands.as_str()) => Ok(()),
        _ => Err(CHANGED_SINCE.to_string()),
    }
}

/// Whether with `made`, `now` with `undone` in it, a workflow a person
/// changed is gone:
///
/// - that of another layer, whose lists follow the defaults': it was no part
///   of the change, so nobody was asked about it. One the change itself
///   noted as a profile's own (`NotedOwn`) goes back with it, also in a
///   profile imported since from the one it was noted in.
/// - the very one `undone` brings back to a profile, made anew at once: the
///   lists and the choice when a dictation is post-processed, which the
///   profile follows again, are others in the defaults by now. Turned down,
///   the undo leaves it as the previous state, which comes back with them.
pub fn loses_a_workflow(
    now: &AppSettings,
    made: &AppSettings,
    undone: &[TemplateUndo],
    platform: KeyPlatform,
) -> bool {
    let after = once_stored(now, made, platform);
    let noted = |undo: &TemplateUndo, layer: &str| {
        let profile = now.profiles.iter().find(|profile| profile.id == layer);
        profile
            .and_then(|is| Some((noted_for(&undo.noted, is)?, is)))
            .is_some_and(|(noted, is)| noted.is_left(is))
    };
    let part_of = |layer: &str| {
        let mut undone = undone.iter();
        undone.any(|undo| undo.layer == layer || noted(undo, layer))
    };
    let holds = |undo: &TemplateUndo| {
        let back = undo.workflow.as_ref().filter(|back| !lossless(back));
        let both = back.zip(of_layer(&after, &undo.layer));
        !both.is_some_and(|(back, is)| made_anew(back, is))
    };
    replaced(now, &after).iter().any(|layer| !part_of(layer)) || !undone.iter().all(holds)
}
