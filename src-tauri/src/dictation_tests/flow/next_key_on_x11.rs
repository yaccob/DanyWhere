//! DanyWhere: the next dictation begins while the last one's text is on its
//! way in, with Linux' factory keys at a real X server: the person's keys, the
//! shortcut library, the coordinator, the flow and the paste are real; the
//! microphone, the recognition and the application are played.

use std::sync::Arc;

use super::*;
use crate::dictation_tests::fakes::Gate;
use crate::shortcut::tauri_impl::tests::on_x11::pasting::{AtX11, Desk, KEYS};
use crate::shortcut::tauri_impl::tests::on_x11::Shortcut;
use danywhere_core::own_keys::KeyWay;
use danywhere_core::settings::KeyboardImplementation;
use danywhere_core::transcription_coordinator::DictationPhase;

/// A dictation that hears `said`; its text goes in as `at` pastes.
fn hears(said: &str, at: &Arc<AtX11>) -> Script {
    let at = at.clone();
    Script {
        transcription: Ok(said.to_string()),
        pastes: Some(Arc::new(move |text| at.paste(text))),
        ..Script::default()
    }
}

/// The first dictation's text is ready while the person holds the start key
/// for the second already: the second records all the same, the first text
/// waits until the key is up, and both go in, in their order.
#[test]
#[ignore = "needs an X server"]
fn the_next_dictation_records_while_the_last_text_waits_for_its_key() {
    let at = AtX11::pasting_with(PasteMethod::ShiftInsert, KeyWay::Enigo);
    let first_is_ready = Gate::default();
    let ports = FakePorts::new(Script {
        hold_paste: Some(first_is_ready.clone()),
        ..hears("one", &at)
    });
    let mut settings = get_default_settings();
    settings.keyboard_implementation = KeyboardImplementation::Tauri;
    let coordinator = Arc::new(coordinator_with(&ports, settings));
    ports.tell(&coordinator);
    let shortcut = Shortcut::telling(KEYS, {
        let coordinator = coordinator.clone();
        Arc::new(move |down, at| {
            coordinator.send_input(START, KEYS, down, Duration::from_millis(300), at);
        })
    });
    let mut desk = Desk::with(&at, &shortcut);
    let recording = |phase| matches!(phase, DictationPhase::Recording { .. });

    // The first, held while it is spoken.
    desk.holds_the_keys();
    assert!(desk.passes_until(|_| recording(coordinator.phase())));
    desk.passes(Duration::from_millis(500));
    desk.lets_go_of_the_modifiers();
    desk.lets_go_of_space();
    desk.passes(Duration::from_millis(300));
    ports.expect_finished(Duration::from_secs(10), "the first");
    ports.set_script(hears("two", &at));

    // The second begins; now the first text is ready.
    desk.holds_the_keys();
    assert!(desk.passes_until(|_| recording(coordinator.phase())));
    first_is_ready.open();
    desk.passes(Duration::from_millis(1500));
    assert!(recording(coordinator.phase()), "{:?}", coordinator.phase());
    assert_eq!(desk.inserted, [""; 0], "the key is still held");

    desk.lets_go_of_the_modifiers();
    desk.lets_go_of_space();
    desk.passes_until(|desk| desk.inserted.len() == 2);
    assert_eq!(desk.inserted, ["one", "two"]);
    ports.join_paste();
}
