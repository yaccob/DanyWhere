//! DanyWhere: the circle without a recording the workflow whose keys apply
//! is in now (`danywhere_core::workflow::WorkflowCircleNow`), for the
//! windows, the overlay and the tray, and the way back to rest from there.
//!
//! The coordinator keeps each workflow's circle and says it
//! (`EffectRunner::stands`); which workflow applies follows the profile. Both
//! make the shortcuts pass (`shortcut::profile_sync`), so each pass tells
//! what applies then ([`tell`]), once per change and in order.
//!
//! What the overlay and the tray make of it is
//! `danywhere_core::circle_sign`'s: here it gets the overlay, asked and
//! shown on the main thread, and the system's notification.

use std::sync::{Mutex, PoisonError};

use danywhere_core::circle_sign::{
    self, CircleNumber, CircleNumbers, CircleSign, CircleSurface, CircleTeller, CirclesToNumber,
    Stand,
};
use danywhere_core::settings::AppSettings;
use danywhere_core::transcription_coordinator::{
    DictationPhase, Standing, TranscriptionCoordinator,
};
use danywhere_core::tray_i18n::get_tray_translations;
use danywhere_core::workflow::WorkflowCircleNow;
use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;

use crate::app_events::{Bus, WorkflowCircleChanged};

/// The circle told last and what the coordinator had said by then, kept in
/// the app's state.
#[derive(Default)]
pub(crate) struct Told(Mutex<Option<(Stand, Standing)>>);

/// The circle the workflow whose keys apply is in now.
pub(crate) fn now(app: &AppHandle) -> WorkflowCircleNow {
    let settings = crate::settings_store::get_settings(app);
    let (now, layer, _) = super::held_key::keys_and_layer(app, &settings);
    of(app, &now, &layer).0
}

/// The circle the workflow of `keys`, those of `layer`, is in, whether it
/// passes (`Kept::passes`), and the coordinator's word it goes by.
fn of(app: &AppHandle, keys: &AppSettings, layer: &str) -> (WorkflowCircleNow, bool, Standing) {
    let workflows = crate::shortcut::profile_sync::kept_workflows(app);
    let (_, kept) = crate::shortcut::profile_sync::keys_meant(
        keys,
        layer,
        danywhere_core::append_text::KeyPlatform::current(),
        &workflows,
    );
    let standing = workflows.standing();
    let circle = standing.circle_of(&kept);
    let now = WorkflowCircleNow::of(layer, &kept, circle);
    let passes = kept.passes(circle, &standing.held);
    (now, passes, standing)
}

/// Tells the windows and the tray where another circle applies than told
/// last, for `keys`, those of `layer`.
pub(crate) fn tell(app: &AppHandle, keys: &AppSettings, layer: &str) {
    let Some(told) = app.try_state::<Told>() else {
        return;
    };
    let (now, passes, standing) = of(app, keys, layer);
    let (before, stand, why) = {
        let mut told = told.0.lock().unwrap_or_else(PoisonError::into_inner);
        // Where the coordinator said nothing new, another workflow applies.
        let said = match &*told {
            Some((_, said)) if *said == standing => None,
            _ => standing.why,
        };
        let before = told.take().map(|(before, _)| before);
        let (stand, why) = Stand::after(before.as_ref(), now.clone(), passes, said);
        *told = Some((stand.clone(), standing));
        (before, stand, why)
    };
    if before.as_ref().map(|before| &before.now) != Some(&now) {
        if let Some(coordinator) = app.try_state::<TranscriptionCoordinator>() {
            coordinator.workflow_changed();
        }
    }
    if let Some(why) = why {
        app.put(WorkflowCircleChanged { now, why });
    }
    let (settled, passed) = match &before {
        Some(before) => (before.settled != stand.settled, before.passes),
        None => (false, false),
    };
    if why.is_some() || settled {
        crate::tray::sync_tray(app);
    }
    if why.is_some() || passed != passes {
        on_main(app, move |app, teller| {
            let surface = Surface {
                app,
                now: &stand.now,
                working: crate::app_surface::phase_now(app).in_progress(),
            };
            teller.changed(&surface, &stand, &sign_of(app, &stand.now), why);
        });
    }
}

/// The circle told last; rest before the first.
pub(crate) fn told(app: &AppHandle) -> Option<WorkflowCircleNow> {
    stand_told(app).map(|stand| stand.now)
}

fn stand_told(app: &AppHandle) -> Option<Stand> {
    let told = app.try_state::<Told>()?;
    let told = told.0.lock().unwrap_or_else(PoisonError::into_inner);
    told.as_ref().map(|(stand, _)| stand.clone())
}

fn sign_of(app: &AppHandle, now: &WorkflowCircleNow) -> CircleSign {
    match app.try_state::<CircleNumbers>() {
        Some(numbers) => CircleSign::of(now, &numbers),
        None => CircleSign::of(now, &CircleNumbers::default()),
    }
}

/// The state the tray names, by the overlay's rule: one that a key which is
/// down ends is none (`Stand::settled`).
pub(crate) fn sign_told(app: &AppHandle) -> CircleSign {
    stand_told(app).map_or(CircleSign::Rest, |stand| sign_of(app, &stand.settled))
}

/// The overlay was hidden (`overlay::hide_recording_overlay`), or a dictation
/// is over, which may have shown nothing there: the state that applies comes
/// back, and what the overlay couldn't say meanwhile is said now.
pub(crate) fn overlay_free(app: &AppHandle) {
    ask_again(app, |teller, surface, stand, sign| {
        teller.overlay_free(surface, stand, sign)
    });
}

/// The overlay was switched on or off, or has another place, by the settings
/// or by the profile in use.
pub(crate) fn overlay_set(app: &AppHandle) {
    ask_again(app, |teller, surface, stand, sign| {
        teller.overlay_set(surface, stand, sign)
    });
}

/// Has the teller do `what` with the state told last.
fn ask_again(
    app: &AppHandle,
    what: impl FnOnce(&CircleTeller, &Surface<'_>, &Stand, &CircleSign) + Send + 'static,
) {
    on_main(app, |app, teller| {
        let Some(stand) = stand_told(app) else {
            return;
        };
        // The dictation whose overlay just went may still count as at work;
        // a recording has begun since only where it says so.
        let surface = Surface {
            app,
            now: &stand.now,
            working: recording(app),
        };
        what(teller, &surface, &stand, &sign_of(app, &stand.now));
    });
}

fn recording(app: &AppHandle) -> bool {
    matches!(
        crate::app_surface::phase_now(app),
        DictationPhase::Starting | DictationPhase::Recording { .. }
    )
}

/// Runs `what` on the main thread, where every show of the overlay runs, and
/// never waits for it.
fn on_main(app: &AppHandle, what: impl FnOnce(&AppHandle, &CircleTeller) + Send + 'static) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(teller) = handle.try_state::<CircleTeller>() {
            what(&handle, &teller);
        }
    });
}

/// The overlay and the notification for the circle `now`, on the main
/// thread.
struct Surface<'a> {
    app: &'a AppHandle,
    now: &'a WorkflowCircleNow,
    /// A recording or a dictation is at work.
    working: bool,
}

impl CircleSurface for Surface<'_> {
    fn overlay_shows(&self) -> bool {
        // Not where it only shows for "Insert" though it is switched off.
        crate::overlay::needed::on_by_itself(self.app)
    }

    fn overlay_taken(&self) -> bool {
        self.working || crate::overlay::overlay_taken(self.app)
    }

    fn overlay_gives_way(&self) -> bool {
        super::dictation_state(self.app).notice_return().is_free()
    }

    fn overlay_takes_the_keyboard(&self) -> bool {
        super::context_keys::overlay_takes_the_keyboard()
    }

    fn say_on_overlay(&self, sign: &CircleSign) {
        crate::overlay::circle::show(self.app, sign);
    }

    fn rename_on_overlay(&self, sign: &CircleSign) {
        crate::overlay::circle::rename(self.app, sign);
    }

    fn take_off_overlay(&self) {
        crate::overlay::circle::take_off(self.app);
    }

    fn notify_without_tray(&self, sign: &CircleSign) {
        let (app, now, sign) = (self.app.clone(), self.now.clone(), sign.clone());
        let spawned = std::thread::Builder::new()
            .name("workflow-state".into())
            .spawn(move || notify(&app, &now, &sign));
        if let Err(error) = spawned {
            log::error!("No thread to say which state the workflow is in: {error}");
        }
    }
}

/// Says `sign`, that of `now`, as the system's notification, unless a tray
/// icon says it or another circle applies by now.
fn notify(app: &AppHandle, now: &WorkflowCircleNow, sign: &CircleSign) {
    let settings = crate::settings_store::get_settings(app);
    if super::window_close::tray_icon_on(app, &settings)
        && danywhere_platform::tray_host::shows_tray_icons()
    {
        return;
    }
    if told(app).as_ref() != Some(now) {
        return;
    }
    let strings = get_tray_translations(Some(settings.app_language));
    let shown = app
        .notification()
        .builder()
        .title("DanyWhere")
        .body(sign.sentence(&strings))
        .show();
    if let Err(error) = shown {
        log::warn!("The overlay is off, no tray icon shows and the system took no notification: nobody heard which state the workflow is in ({error})");
    }
}

/// The circles whose number the window that draws is asked for, by layer.
pub(crate) fn to_number(app: &AppHandle) -> Vec<CirclesToNumber> {
    let settings = crate::settings_store::get_settings(app);
    let workflows = crate::shortcut::profile_sync::kept_workflows(app);
    let of = |layer: &str, keys: &AppSettings| {
        let kept = workflows.of(
            keys,
            danywhere_core::append_text::KeyPlatform::current(),
            keys.keyboard_implementation,
        );
        circle_sign::to_number(layer, &kept)
    };
    let default = danywhere_core::app_profiles::with_values(&settings, None);
    std::iter::once(of(danywhere_core::profiles::DEFAULT_PROFILE_ID, &default))
        .chain(settings.profiles.iter().map(|profile| {
            let keys = danywhere_core::app_profiles::with_values(&settings, Some(&profile.values));
            of(&profile.id, &keys)
        }))
        .flatten()
        .collect()
}

/// The picture of the workflow of `layer` was drawn with `numbers`.
pub(crate) fn numbers_drawn(app: &AppHandle, layer: &str, numbers: Vec<CircleNumber>) {
    let new = app
        .try_state::<CircleNumbers>()
        .is_some_and(|known| known.tell(layer, numbers));
    if new {
        crate::tray::sync_tray(app);
        // The overlay may say the state by the number it had, or by none.
        on_main(app, |app, teller| {
            let Some(now) = told(app) else {
                return;
            };
            let surface = Surface {
                app,
                now: &now,
                working: recording(app),
            };
            teller.numbered(&surface, &sign_of(app, &now));
        });
    }
}

/// Brings the workflow whose keys apply back to rest; `false`, and nothing
/// done, while a recording runs.
pub(crate) fn to_rest(app: &AppHandle) -> bool {
    let Some(coordinator) = app.try_state::<TranscriptionCoordinator>() else {
        return false;
    };
    if recording(app) {
        return false;
    }
    coordinator.bring_to_rest();
    true
}
