//! When a layer post-processes, chosen otherwise between a change of its
//! workflow and that change's "Undo".
//!
//! The choice replaces a workflow nobody changed without a question, so the
//! page has no "Undo" of its own for it, and the "Undo" of the change before
//! puts a whole workflow back whose ends go on by the choice of then: a
//! dictation would go to a language model though the page says "never", or
//! never though it says "always". So the choice of now stays, and the lists
//! as they were before the change make the workflow by it.

use super::template::{put_state, TemplateUndo};
use super::{edit_layer, layer_values, put_layer, Done, Making, Refused, FIELD};
use crate::append_text::KeyPlatform;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::{AppSettings, PostProcessMode};
use crate::workflow::edit::Edit;

pub(super) const MODE: &str = "post_process_mode";

/// When layer `id` post-processes.
pub(super) fn mode_of(settings: &AppSettings, id: &str) -> Option<PostProcessMode> {
    Some(layer_values(settings, id).ok()?.post_process_mode)
}

/// Whether layer `id` holds the choice itself.
fn holds_mode(settings: &AppSettings, id: &str) -> bool {
    let mut profiles = settings.profiles.iter();
    id == DEFAULT_PROFILE_ID || profiles.any(|one| one.id == id && one.own.contains(MODE))
}

/// Gives layer `id` the choice `mode`, in a profile as its `own`, and the
/// workflow its lists make by it.
fn choose(
    settings: &mut AppSettings,
    id: &str,
    mode: PostProcessMode,
    own: bool,
    platform: KeyPlatform,
) -> Result<(), Refused> {
    if id == DEFAULT_PROFILE_ID {
        if let Some(defaults) = settings.default_values.as_mut() {
            defaults.post_process_mode = mode;
        }
    } else if let Some(profile) = settings.profiles.iter_mut().find(|p| p.id == id) {
        profile.values.post_process_mode = mode;
        match own {
            true => profile.own.insert(MODE.to_string()),
            false => profile.own.remove(MODE),
        };
    }
    crate::profile_layers::propagate(settings);
    let making = Making::of(settings, platform);
    let values = layer_values(settings, id)?;
    let made = making.made(&values, &making.checksum(&values));
    put_layer(settings, id, made, id != DEFAULT_PROFILE_ID);
    Ok(())
}

/// Takes the change of the page back that `undo` undoes, made while layer
/// `id` post-processed as `then` says.
pub(super) fn undo_beside(
    settings: &mut AppSettings,
    id: &str,
    undo: &Edit,
    then: PostProcessMode,
    platform: KeyPlatform,
) -> Result<Done, Refused> {
    let now = layer_values(settings, id)?.post_process_mode;
    let own = holds_mode(settings, id);
    let mut next = settings.clone();
    choose(&mut next, id, then, true, platform)?;
    let done = edit_layer(&mut next, id, undo, platform)?;
    choose(&mut next, id, now, own, platform)?;
    *settings = next;
    Ok(done)
}

/// `settings` with `undo` taken back where the person chose since when its
/// layer post-processes; `None` where nobody did. A profile's choice counts
/// where it is its own: the defaults' may just have been taken back too.
pub(super) fn undone_beside(
    settings: &AppSettings,
    undo: &TemplateUndo,
    platform: KeyPlatform,
) -> Option<Result<AppSettings, Refused>> {
    let id = undo.layer.as_str();
    let now = mode_of(settings, id).filter(|_| holds_mode(settings, id))?;
    undo.mode_left.filter(|left| *left != now)?;
    let mut undo = undo.clone();
    undo.workflow = None;
    undo.own.remove(FIELD);
    let mut next = settings.clone();
    let done = put_state(&mut next, &undo, false, platform)
        .and_then(|()| choose(&mut next, id, now, true, platform));
    Some(done.map(|()| next))
}
