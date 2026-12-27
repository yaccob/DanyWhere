//! DanyWhere: the app's side of "Insert" while a recording runs that no key
//! ends with its text where it is (`danywhere_core::offered_recording`): the
//! overlay's button and the line of the tray's menu, offered in the same
//! moments. Each click names the offer it was made for.

use danywhere_core::app_profiles::{shown_of, CurrentDictation};
use danywhere_core::offered_recording::{Overlay, OverlayDoes};
use danywhere_core::surface::Surface;
use danywhere_core::transcription_coordinator::TranscriptionCoordinator;
use danywhere_platform::front_before_menu::FrontBeforeMenu;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_specta::Event;

use super::AppSide;

/// How often the window in front is noted for the tray's menu while the
/// offer stands (`FrontBeforeMenu`).
const NOTE_EVERY: Duration = Duration::from_millis(500);

/// The coordinator's word: the recording of `binding_id` is offered as
/// `turn`, or nothing is any more; `before` the start or the end it belongs
/// to is carried out.
pub fn told(app: &AppHandle, turn: Option<u32>, binding_id: &str, before: bool) {
    let does = follow_on_overlay(app, turn, before);
    log::info!(
        "Insert for the recording: {}",
        match turn {
            Some(_) => "offered, no key ends it with its text here",
            None => "no longer offered",
        }
    );
    match turn {
        Some(_) if !before => goes_to_nobody(app, binding_id),
        // The recording goes on where a key ends it: what goes along then
        // shows again.
        None if !binding_id.is_empty() => as_planned(app, binding_id),
        _ => {}
    }
    crate::overlay::needed::follow(app, does);
    if let Err(e) = (crate::app_events::RecordingInsertOffered { turn }).emit(app) {
        log::warn!("Failed to send RecordingInsertOffered: {e}");
    }
    if let Some(turn) = turn {
        note_the_window_in_front(app, turn);
    }
    let app = app.clone();
    danywhere_core::runtime::spawn_blocking(move || crate::tray::update_tray_menu(&app));
}

/// What the overlay does for the offer `turn`; its profile is set where the
/// recording shows only now.
fn follow_on_overlay(app: &AppHandle, turn: Option<u32>, before: bool) -> OverlayDoes {
    let state = super::dictation_state(app);
    let overlay = Overlay {
        on: crate::overlay::needed::on_by_itself(app),
        has_the_recording: crate::overlay::session_owns_overlay(app),
        takes_the_keyboard: super::context_keys::overlay_takes_the_keyboard(),
    };
    let (needed, does) = state
        .offered_recording()
        .told(turn, before, overlay, || tray_shows(app));
    state.overlay_look().need(needed);
    if does == OverlayDoes::Show {
        begin_on_overlay(app);
    }
    does
}

fn tray_shows(app: &AppHandle) -> bool {
    let settings = crate::settings_store::get_settings(app);
    super::window_close::tray_icon_on(app, &settings)
        && danywhere_platform::tray_host::shows_tray_icons()
}

/// The start of the recording of `binding_id` showed what goes along with its
/// expected end; while no key ends it, its text goes to nobody. Where the
/// overlay takes the keyboard and is off, whether a tray icon has the line is
/// asked only now that the recording runs (`RecordingOffer::told`).
pub fn started(app: &AppHandle, binding_id: &str) {
    let state = super::dictation_state(app);
    state.offered_recording().shows_by_itself();
    let Some(turn) = state.offered_recording().stands() else {
        return;
    };
    if super::context_keys::overlay_takes_the_keyboard()
        && !crate::overlay::needed::on_by_itself(app)
    {
        let does = follow_on_overlay(app, Some(turn), false);
        crate::overlay::needed::follow(app, does);
    }
    goes_to_nobody(app, binding_id);
}

/// A recording whose start showed nothing, or not with this overlay, shows
/// now: with its profile and where its audio goes.
fn begin_on_overlay(app: &AppHandle) {
    let stored = crate::settings_store::get_settings(app);
    let current = app.state::<CurrentDictation>();
    let settings = current.settings(&stored);
    let run = danywhere_core::server_sign::SignRun::dictation(&settings, Some(false));
    let shown = shown_of(&stored, current.own().as_ref());
    crate::overlay::set_dictation_profile(app, &settings, shown, Some(run));
}

/// What the end on the recording's own key does (`dictation_start::plan_tapped`).
pub fn as_planned(app: &AppHandle, binding_id: &str) {
    show_plan(app, binding_id, |plan| plan);
}

/// "Insert" asks no language model: no ➤, no speech bubble, no context.
fn goes_to_nobody(app: &AppHandle, binding_id: &str) {
    show_plan(app, binding_id, |plan| plan.to_nobody());
}

fn show_plan(
    app: &AppHandle,
    binding_id: &str,
    as_it_ends: impl FnOnce(
        danywhere_core::dictation_start::TappedPlan,
    ) -> danywhere_core::dictation_start::TappedPlan,
) {
    let stored = crate::settings_store::get_settings(app);
    let settings = app.state::<CurrentDictation>().settings(&stored);
    let values = danywhere_core::profiles::ProfileValues::from_settings(&settings);
    let plan = as_it_ends(danywhere_core::dictation_start::plan_tapped(
        &settings, &values, binding_id,
    ));
    let state = super::dictation_state(app);
    let session = state.sessions().current();
    crate::dictation_place::text_decided(app, session, plan.post_process);
    let side = AppSide::of(app);
    side.set_dictation_context(plan.sends_context);
    state
        .collected_pill()
        .decide(&side, session, plan.goes(), None);
}

/// Notes the window in front while the offer `turn` stands, for the tray's
/// menu, which takes the focus from it on Windows alone.
fn note_the_window_in_front(app: &AppHandle, turn: u32) {
    if !danywhere_platform::front_before_menu::MENU_TAKES_THE_FOCUS {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        while super::dictation_state(&app).offered_recording().stands() == Some(turn) {
            if let Some(front) = app.try_state::<FrontBeforeMenu>() {
                front.note();
            }
            std::thread::sleep(NOTE_EVERY);
        }
    });
}

/// The overlay's button of the offer `turn`: the recording ends and its text
/// goes in as it was spoken.
pub fn asked_on_overlay(app: &AppHandle, turn: u32) {
    if let Some(coordinator) = app.try_state::<TranscriptionCoordinator>() {
        coordinator.insert_recording(turn);
    }
}

/// The line of the tray's menu: the same, once the window the menu took the
/// focus from has it again.
pub fn asked_in_menu(app: &AppHandle, turn: u32) {
    if let Some(front) = app.try_state::<FrontBeforeMenu>() {
        front.give_back();
    }
    asked_on_overlay(app, turn);
}
