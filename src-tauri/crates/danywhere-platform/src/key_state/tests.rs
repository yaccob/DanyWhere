//! Where the keys' state is read.

use super::*;

#[test]
fn only_macos_reads_the_keys_state() {
    // Windows' and Linux's shortcuts report a release with the main key
    // already; nothing is read there, so nothing read wrongly (a key a hook
    // swallowed reads as up on Windows) can hold a release back.
    assert_eq!(key_state().is_some(), cfg!(target_os = "macos"));
}
