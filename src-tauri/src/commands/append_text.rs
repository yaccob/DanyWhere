//! Commands of the field "Text after the dictation" (`append_text`), on the
//! system this build runs on.

use danywhere_core::append_text;
use danywhere_core::append_text::{AppendChoice, AppendComposed, AppendKey, KeyPlatform};

/// The key presses the selection offers on this system, in its order.
#[tauri::command]
#[specta::specta]
pub fn append_key_options() -> Vec<AppendKey> {
    KeyPlatform::current().offered_keys().to_vec()
}

/// The stored value as the text field and the selection show it.
#[tauri::command]
#[specta::specta]
pub fn split_append_text(value: String) -> AppendChoice {
    append_text::split(&value, KeyPlatform::current())
}

/// The value to store for the text field's `text` and the selection's
/// `keys`, and its parts for the preview.
#[tauri::command]
#[specta::specta]
pub fn compose_append_text(text: String, keys: Vec<AppendKey>) -> AppendComposed {
    append_text::composed(&text, &keys, KeyPlatform::current())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_offers_this_systems_key_presses() {
        assert_eq!(
            append_key_options(),
            KeyPlatform::current().offered_keys().to_vec()
        );
    }
}
