use super::CancelShortcut;
use crate::shortcut::backend::fake::{binding, CallLog, RecordingBackend};
use crate::shortcut::lifecycle::reconcile_cancel;
use danywhere_core::settings::KeyboardImplementation;

fn escape() -> danywhere_core::settings::ShortcutBinding {
    binding("cancel", "escape")
}

#[test]
fn a_pass_registers_the_wanted_cancel_shortcut_and_unregisters_the_unwanted() {
    let cancel = CancelShortcut::new();
    let log = CallLog::default();
    let backend = RecordingBackend::new(KeyboardImplementation::Tauri, &log);

    reconcile_cancel(&backend, &escape(), true, &mut cancel.pass());
    assert_eq!(cancel.registered_now(), Some(true));

    reconcile_cancel(&backend, &escape(), false, &mut cancel.pass());
    assert_eq!(cancel.registered_now(), Some(false));
    assert_eq!(
        log.lines(),
        [
            "tauri: register cancel escape",
            "tauri: unregister cancel escape"
        ]
    );
}

#[test]
fn nothing_registered_is_told_at_once() {
    assert_eq!(CancelShortcut::new().registered_now(), Some(false));
}

#[test]
fn while_a_pass_holds_the_lock_nothing_is_told_and_nobody_waits() {
    let cancel = CancelShortcut::new();
    let held = cancel.pass();
    assert_eq!(cancel.registered_now(), None);
    drop(held);
    assert_eq!(cancel.registered_now(), Some(false));
}

#[test]
fn passes_come_one_after_the_other() {
    use std::sync::Arc;
    use std::time::Duration;

    let cancel = Arc::new(CancelShortcut::new());
    let mut first = cancel.pass();
    let (sent, received) = std::sync::mpsc::channel();
    let second = std::thread::spawn({
        let cancel = Arc::clone(&cancel);
        move || {
            let registered = *cancel.pass();
            sent.send(registered).unwrap();
        }
    });
    assert!(
        received.recv_timeout(Duration::from_millis(200)).is_err(),
        "the second pass waits for the first"
    );
    *first = true;
    drop(first);
    assert_eq!(received.recv_timeout(Duration::from_secs(5)), Ok(true));
    second.join().unwrap();
}

#[test]
fn a_poisoned_lock_still_answers() {
    use std::sync::Arc;

    let cancel = Arc::new(CancelShortcut::new());
    let _ = std::thread::spawn({
        let cancel = Arc::clone(&cancel);
        move || {
            let mut registered = cancel.pass();
            *registered = true;
            panic!("a pass that panics");
        }
    })
    .join();
    assert_eq!(cancel.registered_now(), Some(true));
    assert!(*cancel.pass());
}
