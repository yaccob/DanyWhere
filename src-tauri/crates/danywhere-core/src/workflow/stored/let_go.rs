//! A change that takes the last thing of its own from a profile, which then
//! follows the defaults' workflow: what the defaults' does otherwise than
//! the profile's would without the thing taken away ([`follows_now`]), such
//! as another hold time, so that the window says it and asks first.

use serde::Serialize;
use specta::Type;

use super::{holds_own, lossless, of_layer, same_workflow, Making};
use crate::append_text::KeyPlatform;
use crate::profiles::Profile;
use crate::settings::AppSettings;
use crate::workflow::page::previous::{but_what_stays, changes, WorkflowChanges};

/// A profile a change leaves without a workflow of its own, and what comes
/// from the defaults' with it.
#[derive(Debug, Clone, PartialEq, Serialize, Type)]
pub struct FollowsNow {
    /// The profile's id.
    pub profile: String,
    /// What the defaults' workflow does otherwise than the profile's own;
    /// never empty.
    pub changes: WorkflowChanges,
    /// The profile's own hold time, which `changes` may name another for.
    pub hold_ms: u32,
}

/// The profiles that have a workflow of their own in `before` and follow the
/// defaults' in `after`, `before` with a change made and settled, where that
/// changes more than the change itself.
pub(super) fn follows_now(
    before: &AppSettings,
    after: &AppSettings,
    platform: KeyPlatform,
) -> Vec<FollowsNow> {
    let making = Making::of(after, platform);
    let let_go = before.profiles.iter().filter_map(|was| {
        let is = lets_go(before, after, was)?;
        let stored = was.values.workflow.as_ref()?;
        let followed = of_layer(after, &is.id)?;
        // One its lists made goes on as they make it now, without what the
        // change took; one a person changed is lost as it is.
        let own = if lossless(stored) {
            making.made(&is.values, &making.checksum(&is.values))
        } else {
            stored.clone()
        };
        if same_workflow(&own, followed) {
            return None;
        }
        let with = |workflow: &serde_json::Value| {
            let mut values = is.values.clone();
            values.workflow = Some(workflow.clone());
            values
        };
        let [had, own_now, theirs] = [with(stored), with(&own), with(followed)];
        let changes = changes(&own_now, &theirs);
        let changes = but_what_stays(changes, [&had, &own_now, &theirs])?;
        let hold_ms = own.get("hold_ms").and_then(serde_json::Value::as_u64);
        Some(FollowsNow {
            profile: is.id.clone(),
            changes,
            hold_ms: hold_ms
                .and_then(|ms| u32::try_from(ms).ok())
                .unwrap_or(u32::MAX),
        })
    });
    let_go.collect()
}

/// `was`, a profile of `before`, in `after`, where it had a workflow of its
/// own and follows the defaults' now.
fn lets_go<'a>(before: &AppSettings, after: &'a AppSettings, was: &Profile) -> Option<&'a Profile> {
    let is = after.profiles.iter().find(|is| is.id == was.id)?;
    (holds_own(before, &was.id) && !holds_own(after, &is.id)).then_some(is)
}
