//! Where the keys' state is read, and what of a release waits for it.

use super::*;
use danywhere_core::key_combo::Key;

/// Nobody presses F20 here. Linux has an answer only with an X server; the
/// tests against one press keys, too (`shortcut::tauri_impl::tests::on_x11` in
/// the app crate).
#[test]
fn every_system_reads_the_keys() {
    let keys = key_state().expect("a reader");
    let up = keys.down(Key::F20);
    if cfg!(target_os = "linux") {
        assert_ne!(up, Some(true));
    } else {
        assert_eq!(up, Some(false));
    }
    assert_eq!(keys.down(Key::MouseMiddle), None, "a button is no key");
}

/// On Windows and Linux a release is reported with the main key already;
/// nothing read wrongly (a key a hook swallowed reads as up on Windows) can
/// hold one back there.
#[test]
fn only_on_macos_a_release_waits_for_the_main_key() {
    let waits = reported() == Reported::WithItsFirstKey;
    assert_eq!(waits, cfg!(target_os = "macos"));
}
