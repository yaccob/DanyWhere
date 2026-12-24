//! DanyWhere: the circle without a recording the workflow whose keys apply
//! is in now (`danywhere_core::workflow::WorkflowCircleNow`), for the
//! windows, the overlay and the tray, and the way back to rest from there.
//!
//! The coordinator keeps each workflow's circle and says it
//! (`EffectRunner::stands`); which workflow applies follows the profile. Both
//! make the shortcuts pass (`shortcut::profile_sync`), so each pass tells
//! what applies then ([`tell`]), once per change and in order.

use std::sync::{Mutex, PoisonError};

use danywhere_core::settings::AppSettings;
use danywhere_core::transcription_coordinator::{
    DictationPhase, Standing, TranscriptionCoordinator,
};
use danywhere_core::workflow::{CircleChange, WorkflowCircleNow};
use tauri::{AppHandle, Manager};

use crate::app_events::{Bus, WorkflowCircleChanged};

/// The circle told last and what the coordinator had said by then, kept in
/// the app's state.
#[derive(Default)]
pub(crate) struct Told(Mutex<Option<(WorkflowCircleNow, Standing)>>);

/// The circle the workflow whose keys apply is in now.
pub(crate) fn now(app: &AppHandle) -> WorkflowCircleNow {
    let settings = crate::settings_store::get_settings(app);
    let (now, layer, _) = super::held_key::keys_and_layer(app, &settings);
    of(app, &now, &layer).0
}

/// The circle the workflow of `keys`, those of `layer`, is in, and the
/// coordinator's word it goes by.
fn of(app: &AppHandle, keys: &AppSettings, layer: &str) -> (WorkflowCircleNow, Standing) {
    let workflows = crate::shortcut::profile_sync::kept_workflows(app);
    let (_, kept) = crate::shortcut::profile_sync::keys_meant(
        keys,
        layer,
        danywhere_core::append_text::KeyPlatform::current(),
        &workflows,
    );
    let standing = workflows.standing();
    let circle = standing.circle_of(&kept);
    (
        WorkflowCircleNow::of(layer, &kept.made.workflow, circle),
        standing,
    )
}

/// Tells the windows and the tray where another circle applies than told
/// last, for `keys`, those of `layer`.
pub(crate) fn tell(app: &AppHandle, keys: &AppSettings, layer: &str) {
    let Some(told) = app.try_state::<Told>() else {
        return;
    };
    let (now, standing) = of(app, keys, layer);
    let before = told
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .replace((now.clone(), standing.clone()));
    // Where the coordinator said nothing new, another workflow applies.
    let why = match &before {
        Some((_, said)) if *said == standing => None,
        _ => standing.why,
    };
    let before = before.map(|(before, _)| before);
    if let Some(why) = CircleChange::between(before.as_ref(), &now, why) {
        app.put(WorkflowCircleChanged { now, why });
    }
}

/// Brings the workflow whose keys apply back to rest; `false`, and nothing
/// done, while a recording runs.
pub(crate) fn to_rest(app: &AppHandle) -> bool {
    let Some(coordinator) = app.try_state::<TranscriptionCoordinator>() else {
        return false;
    };
    if matches!(
        coordinator.phase(),
        DictationPhase::Starting | DictationPhase::Recording { .. }
    ) {
        return false;
    }
    coordinator.bring_to_rest();
    true
}
