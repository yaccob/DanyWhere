//! The step that appends what was typed meanwhile (`Action::AppendTyped`) at
//! every end of every workflow at once, or at none: what the setting "Forward
//! Typed Keys" said before the settings' schema 6, moved into the workflows
//! once (`settings::migrations`), those kept to be brought back included.

use super::{body, layer_values, of_layer, store_edited, Kept, Making};
use crate::append_text::KeyPlatform;
use crate::end_steps::append_typed;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::settings::AppSettings;
use crate::workflow::edit::with_origins;
use crate::workflow::ends::ends_a_recording;
use crate::workflow::model::{Stored, Workflow};

/// Has every end of every workflow in `settings` append what was typed
/// meanwhile (`on`), or none. A workflow its lists make has the step at every
/// end, so without it it is the layer's own from now on ([`store_edited`]). A
/// profile that follows the defaults holds none and goes on following; one
/// that doesn't read stays as it is.
pub fn at_every_end(settings: &mut AppSettings, on: bool, platform: KeyPlatform) {
    let profiles = settings.profiles.iter();
    let own = profiles.filter(|profile| profile.values.workflow.is_some());
    let mut ids = vec![DEFAULT_PROFILE_ID.to_string()];
    ids.extend(own.map(|profile| profile.id.clone()));
    for id in ids {
        let Some(Stored::Known(stored)) = of_layer(settings, &id).map(Stored::read) else {
            continue;
        };
        let Ok(values) = layer_values(settings, &id) else {
            continue;
        };
        let lists = Making::of(settings, platform).made_after(&values, values.workflow.as_ref());
        let before = with_origins(&body(&stored), &lists);
        let workflow = at_the_ends(before.clone(), on);
        if workflow != before {
            // Refused only for a layer that isn't there.
            let _ = store_edited(settings, &id, &workflow, false, platform);
        }
    }
}

/// [`at_every_end`] of what `kept` holds to be brought back, or a state from
/// before would come back without the step and let what is typed go at once.
/// Where `on` is off nothing changes: no state from before has the step. One
/// this build can't read stays as it is, and so does the copy for the page's
/// undo ([`super::previous::BroughtBack`]), which doesn't outlive the update.
pub fn at_every_end_kept(kept: &mut Kept, on: bool) {
    for layer in kept.layers.values_mut() {
        let replaced = layer.earlier.iter_mut().chain(&mut layer.older);
        let left = layer.before.iter_mut();
        let left = left.filter_map(|left| left.state.get_mut("workflow"));
        for stored in replaced.map(|earlier| &mut earlier.workflow).chain(left) {
            if let Stored::Known(workflow) = Stored::read(stored) {
                *stored = at_the_ends(workflow, on).to_json();
            }
        }
    }
}

fn at_the_ends(mut workflow: Workflow, on: bool) -> Workflow {
    let ends = workflow.exits.iter_mut().filter(|e| ends_a_recording(e));
    ends.for_each(|end| append_typed(&mut end.steps, on));
    workflow
}
