//! DanyWhere: what the app does when another application calls one of
//! DanyWhere's services (`insert_service`, strand A4 of the backend
//! rework): it ends or starts a recording through the transcription
//! coordinator, waits for the dictation, redoes the last one for the
//! calling application's profile, and shows the overlay's notices. The
//! service itself, its registration and its shortcuts, stays with the
//! platform adapter; it asks the app through
//! [`danywhere_platform::platform_host::PlatformHost::answer_service`].

use crate::app_ports::AppSide;
use danywhere_platform::insert_service;
use danywhere_platform::insert_service::{
    plan_call, plan_end_call, service_reply, shows_not_ready_notice, CallPlan, EndCallPlan,
    ServiceKind, ServiceReply, WaitStep, WAIT_FOR_DICTATION,
};
use danywhere_transcription::transcription::TranscriptionManager;
use std::sync::Arc;

/// How long the "Not ready yet" notice stays.
const NOT_READY_NOTICE: std::time::Duration = std::time::Duration::from_millis(1500);

/// How long redoing the last dictation for the calling application took.
enum Redone {
    Done(Option<Box<danywhere_core::profile_redo::ForInsert>>),
    /// Longer than [`WAIT_FOR_DICTATION`]: the redo goes on and stores its
    /// result; the call inserts nothing.
    GaveUp,
}

/// Looks at inserting `entry` into the calling application on a thread of
/// its own (`profile_redo`), while `pump` keeps the main thread going.
fn redo_for_caller(
    app: &tauri::AppHandle,
    entry: danywhere_core::history_entry::HistoryEntry,
    mut pump: impl FnMut(),
) -> Redone {
    let (sender, receiver) = std::sync::mpsc::channel();
    let worker_app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("insert-redo".into())
        .spawn(move || {
            let transcription = tauri::Manager::state::<Arc<TranscriptionManager>>(&worker_app);
            // Its audio is the entry's dictation's, not one that runs now.
            let _runs = transcription
                .runs_of_redone(crate::app_delivery::session_of_entry(&worker_app, entry.id));
            let _ = sender.send(danywhere_core::profile_redo::for_insert_outside_dictation(
                &AppSide::of(&worker_app),
                &entry,
            ));
        });
    if let Err(err) = spawned {
        log::error!("Couldn't start the thread that looks at the insert: {err}");
        return Redone::Done(None);
    }
    let started = std::time::Instant::now();
    loop {
        match receiver.try_recv() {
            Ok(insert) => return Redone::Done(insert.map(Box::new)),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => return Redone::Done(None),
            Err(std::sync::mpsc::TryRecvError::Empty)
                if started.elapsed() >= WAIT_FOR_DICTATION =>
            {
                return Redone::GaveUp
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => pump(),
        }
    }
}

/// Answers a call of the service: the text to insert, or `None`. DanyWhere:
/// the last dictation is redone for the calling application's profile when
/// that differs from the dictation's, and gets its "Append" text
/// (`profile_redo`).
fn answer_call(app: &tauri::AppHandle, mut pump: impl FnMut()) -> Option<String> {
    let settings = crate::settings_store::get_settings(app);
    let in_progress = danywhere_core::surface::Surface::dictation_in_progress(&AppSide::of(app));
    // DanyWhere: the entry whose text, with its text pieces, is handed
    // over; `None` where they don't stand in it: a redo's post-processing
    // failed and what was spoken goes alone, or the entry's own text is
    // without them (`EntryText::pieces_in`).
    let mut pieces_of = None;
    let (latest, values, end) = match (!in_progress)
        .then(|| crate::last_dictation::latest_dictation_pumping(app, &mut pump))
        .flatten()
    {
        Some(last) => {
            let (entry, text, pieces_in) = (last.entry, last.text, last.pieces_in);
            let entry_id = entry.id;
            let ended_with =
                tauri::Manager::state::<danywhere_core::dictation_state::DictationState>(app)
                    .last_dictation()
                    .made_with(entry.id)
                    .map(|made| made.end);
            match redo_for_caller(app, entry, pump) {
                Redone::Done(Some(insert)) => {
                    // A redo puts them in unless its post-processing failed;
                    // the entry's own text where they stand in it.
                    if insert.post_process_failure.is_none() && (insert.text.is_some() || pieces_in)
                    {
                        pieces_of = Some(entry_id);
                    }
                    (
                        Some(insert.text.unwrap_or(text)),
                        Some(insert.values),
                        Some(insert.end),
                    )
                }
                Redone::Done(None) => {
                    pieces_of = pieces_in.then_some(entry_id);
                    (Some(text), None, ended_with)
                }
                Redone::GaveUp => {
                    log::info!(
                        "Insert Last Dictation: redoing the last dictation for this application took too long; inserting nothing."
                    );
                    return None;
                }
            }
        }
        None => (None, None, None),
    };
    // DanyWhere: with the "Append" text of the end shortcut it ended with
    // (`end_keys`).
    let settings = danywhere_core::app_profiles::with_values(&settings, values.as_ref());
    let append = danywhere_core::delivery::append_of_last(&settings, end.as_ref());
    match service_reply(
        in_progress,
        latest.as_deref(),
        &danywhere_core::append_text::for_value(&append).text,
    ) {
        ServiceReply::Insert(text) => {
            log::info!("Insert Last Dictation: handing over the last dictation.");
            danywhere_core::surface::Surface::hide_ready_notice(&AppSide::of(app));
            if let Some(entry_id) = pieces_of {
                crate::last_dictation::text_went_in(app, entry_id);
            }
            Some(text)
        }
        ServiceReply::NotReady => {
            log::info!("Insert Last Dictation: a dictation is still in progress.");
            if shows_not_ready_notice(danywhere_core::surface::Surface::overlay_session_showing(
                &AppSide::of(app),
            )) {
                danywhere_core::surface::Surface::show_not_ready_notice(
                    &AppSide::of(app),
                    NOT_READY_NOTICE,
                );
            }
            None
        }
        ServiceReply::Nothing => {
            log::info!("Insert Last Dictation: no dictation to insert.");
            None
        }
    }
}

/// Answers a call made during a dictation, as `plan` says: ends the
/// recording if needed (with `finish_as`, as the key the service stands for
/// would, `start_keys::service_end`), then waits for its text and returns
/// it. `pump` lets the main thread's other work run for a moment between
/// two checks; the service is answered on the main thread, which the
/// dictation may need.
fn answer_waiting_call(
    app: &tauri::AppHandle,
    plan: CallPlan,
    finish_as: Option<danywhere_core::end_keys::EndChoice>,
    mut pump: impl FnMut(),
) -> Option<String> {
    use tauri::Manager;

    let Some(slot) = app.try_state::<insert_service::WaitSlot>() else {
        log::warn!("Insert Last Dictation: the app keeps no slot for a waiting call.");
        return None;
    };
    if !insert_service::begin_waiting_call(&slot) {
        log::info!("Insert Last Dictation: another call already waits for this dictation.");
        return None;
    }
    if plan == CallPlan::StopAndWait {
        log::info!(
            "Insert Last Dictation: ending the recording ({finish_as:?}) and waiting for its text."
        );
        if let Some(coordinator) =
            app.try_state::<danywhere_core::transcription_coordinator::TranscriptionCoordinator>()
        {
            coordinator.finish_recording_as(finish_as);
        }
    } else {
        log::info!("Insert Last Dictation: waiting for the dictation's text.");
    }
    let started = std::time::Instant::now();
    loop {
        let step = insert_service::next_waiting_call_step(
            &slot,
            danywhere_core::surface::Surface::dictation_in_progress(&AppSide::of(app)),
            started.elapsed() >= WAIT_FOR_DICTATION,
        );
        match step {
            WaitStep::KeepWaiting => pump(),
            WaitStep::Insert(text) => {
                log::info!(
                    "Insert Last Dictation: handing over the dictation after {:?}.",
                    started.elapsed()
                );
                danywhere_core::surface::Surface::hide_ready_notice(&AppSide::of(app));
                // DanyWhere: the dictation's text arrives with its end
                // shortcut's "Append" text (`actions::stop_transcription`).
                return match service_reply(false, Some(&text), "") {
                    ServiceReply::Insert(text) => Some(text),
                    ServiceReply::NotReady | ServiceReply::Nothing => None,
                };
            }
            WaitStep::EndedWithoutText => {
                log::info!("Insert Last Dictation: the dictation ended without text.");
                return None;
            }
            WaitStep::GaveUp => {
                log::info!(
                    "Insert Last Dictation: gave up after {:?}; the dictation waits as usual.",
                    started.elapsed()
                );
                return None;
            }
        }
    }
}

/// Answers a call of one of DanyWhere's services. During a dictation without
/// Accessibility it ends the recording (with post-processing for the
/// post-process shortcut's service) and answers once the text is ready.
/// Otherwise "Insert Last Dictation" answers with the last dictation, while
/// the two "end dictation" services never insert an earlier dictation: they
/// answer with nothing and, as the user chose, start a recording or do
/// nothing (user, 2026-11-12).
pub(crate) fn answer_service(
    app: &tauri::AppHandle,
    kind: ServiceKind,
    pump: &mut dyn FnMut(),
) -> Option<String> {
    let settings = crate::settings_store::get_settings(app);
    let waits_for_service = danywhere_core::delivery::dictation_target(
        &settings,
        danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
    ) == danywhere_core::delivery::DictationTarget::InsertService;
    let phase = danywhere_core::surface::Surface::dictation_phase(&AppSide::of(app));
    let Some(post_process) = kind.post_processes() else {
        return match plan_call(waits_for_service, phase) {
            CallPlan::AnswerNow => answer_call(app, pump),
            plan => answer_waiting_call(app, plan, None, pump),
        };
    };
    let frontmost = danywhere_core::app_profiles::frontmost_if_choosing(
        &settings,
        &danywhere_platform::window_capture::SystemFrontmost,
    );
    let (_, values) = danywhere_core::app_profiles::profile_now(&settings, frontmost.as_deref());
    let end = danywhere_core::start_keys::service_end(&values, post_process);
    match plan_end_call(
        waits_for_service,
        phase,
        settings.dictation_service_when_idle,
    ) {
        EndCallPlan::StopAndWait => answer_waiting_call(app, CallPlan::StopAndWait, end, pump),
        EndCallPlan::Wait => answer_waiting_call(app, CallPlan::Wait, end, pump),
        EndCallPlan::StartRecording => {
            let Some(binding_id) =
                danywhere_core::start_keys::service_start_binding(&values, post_process)
            else {
                log::info!("{kind:?}: called while nothing records, but no key to start with.");
                return None;
            };
            log::info!("{kind:?}: called while nothing records; starting a recording.");
            start_recording_when_ready(app, binding_id);
            None
        }
        EndCallPlan::Nothing => {
            log::info!("{kind:?}: called while nothing records; doing nothing.");
            None
        }
    }
}

/// How long a service-started recording waits for DanyWhere to finish
/// starting (macOS may have launched DanyWhere just to answer the service).
const START_WHEN_READY: std::time::Duration = std::time::Duration::from_secs(15);

/// Starts a locked recording for `binding_id` off the main thread, so the
/// calling app gets its (empty) answer at once. Waits for the transcription
/// coordinator if DanyWhere is still starting, and gives up with a log line
/// after [`START_WHEN_READY`].
fn start_recording_when_ready(app: &tauri::AppHandle, binding_id: String) {
    use tauri::Manager;

    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("service-start".into())
        .spawn(move || {
            let started = std::time::Instant::now();
            loop {
                if let Some(coordinator) = app.try_state::<danywhere_core::transcription_coordinator::TranscriptionCoordinator>() {
                    coordinator.start_locked_recording(&binding_id);
                    log::info!(
                        "Started a recording for '{binding_id}' through its service after {:?}.",
                        started.elapsed()
                    );
                    return;
                }
                if started.elapsed() >= START_WHEN_READY {
                    log::warn!(
                        "Not starting a recording for '{binding_id}': DanyWhere wasn't ready after {START_WHEN_READY:?}."
                    );
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
    if let Err(err) = spawned {
        log::error!("Couldn't start the thread for a service-started recording: {err}");
    }
}
