//! The capture of a recording's window lands in the slot its caller hands
//! over: the app keeps one, and two slots never see each other's captures.

use std::sync::Arc;
use std::time::Duration;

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
    let mut settings = danywhere_core::settings::get_default_settings();
    settings.post_process_mode = danywhere_core::settings::PostProcessMode::Always;
    assert!(dictation_context::capture_wanted(&settings));
    let (mine, other) = (Arc::new(CaptureSlot::new()), CaptureSlot::new());
    mine.begin(4);
    mine.finish(4, captured("Older"));
    other.begin(4);
    other.finish(4, captured("Other app's"));
    begin_capture(&mine, &settings, 5);
    // The new recording replaced the older one in its own slot only.
    assert_eq!(mine.take(4, Duration::ZERO), FrontCapture::Nothing);
    assert_eq!(other.take(4, Duration::ZERO), captured("Other app's"));
}
