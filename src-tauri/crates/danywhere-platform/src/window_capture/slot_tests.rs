//! The capture of a recording's window lands in the slot its caller hands
//! over: the app keeps one, and two slots never see each other's captures.

use std::sync::Arc;
use std::time::Duration;

use danywhere_core::own_app::testing::FixedOwnApp;

use super::*;

fn captured(title: &str) -> FrontCapture {
    FrontCapture::App(CapturedApp {
        app_id: "com.example.editor".to_string(),
        app_name: "Editor".to_string(),
        title: Some(title.to_string()),
    })
}

#[test]
fn a_capture_is_taken_from_the_slot_it_was_finished_in() {
    let (mine, other) = (CaptureSlot::new(), CaptureSlot::new());
    mine.begin(9);
    mine.finish(9, captured("Release notes"));
    other.begin(9);
    assert_eq!(take_capture(&mine, 9), captured("Release notes"));
    assert_eq!(other.take(9, Duration::ZERO), FrontCapture::Nothing);
}

#[test]
fn a_capture_begun_in_one_slot_leaves_another_alone() {
    let settings = danywhere_core::settings::get_default_settings();
    let (mine, other) = (Arc::new(CaptureSlot::new()), CaptureSlot::new());
    mine.begin(4);
    mine.finish(4, captured("Older"));
    other.begin(4);
    other.finish(4, captured("Other app's"));
    begin_capture(&mine, &settings, 5, FixedOwnApp::default());
    // The new recording replaced the older one in its own slot only.
    assert_eq!(mine.take(4, Duration::ZERO), FrontCapture::Nothing);
    assert_eq!(other.take(4, Duration::ZERO), captured("Other app's"));
}

/// A window that never answers, such as one whose thread hangs, holds its
/// dictation's end, and with it the notice of a failed one, 0.8 s at most:
/// it is given up on, however long a busy computer takes to say so.
#[test]
fn a_window_that_never_answers_is_waited_for_0_8_s_at_most() {
    assert_eq!(CAPTURE_LIMIT, Duration::from_millis(800));
    let slot = CaptureSlot::new();
    slot.begin(3);
    let asked = Instant::now();
    assert_eq!(take_capture(&slot, 3), FrontCapture::Nothing);
    let waited = asked.elapsed();
    assert!(waited >= CAPTURE_LIMIT, "{waited:?}");
}

/// Every dictation has its window captured, also where no profile ever
/// post-processes (user, 2026-12-23): here with a window of DanyWhere's own
/// in front, which Linux needs no desktop for.
#[cfg(target_os = "linux")]
#[test]
fn a_dictation_that_is_never_post_processed_has_its_window_captured() {
    let mut settings = danywhere_core::settings::get_default_settings();
    settings.post_process_mode = danywhere_core::settings::PostProcessMode::Never;
    assert!(!danywhere_core::app_profiles::post_processing_reachable(
        &settings
    ));
    let slot = Arc::new(CaptureSlot::new());
    begin_capture(
        &slot,
        &settings,
        7,
        FixedOwnApp::in_front("Settings – DanyWhere"),
    );
    // Not `take_capture`, whose 0.8 s a busy computer may need for the thread.
    assert_eq!(
        slot.take(7, Duration::from_secs(60)),
        FrontCapture::App(CapturedApp {
            app_id: danywhere_core::own_app::testing::ID.to_string(),
            app_name: "DanyWhere".to_string(),
            title: Some("Settings – DanyWhere".to_string()),
        })
    );
}
