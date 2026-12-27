//! DanyWhere: what the writing keys of the keyboard say in the layout in use,
//! read from the system, and heard of again as the person switches to another
//! layout, for the labels of the keys (`danywhere_core::key_combo::key_labels`).
//!
//! - macOS: `UCKeyTranslate` over the layout in use and the Latin one used
//!   last (`mac_layout`). The system announces a switch.
//! - Windows: `MapVirtualKeyEx` over the layout of the window with the
//!   keyboard and the others set up. The system tells a switch to that window
//!   alone, so a thread looks once a second whether the layout is another.
//! - Linux: the symbols the X server lists (`keymap`), XWayland's on
//!   Wayland, and which of its layouts is in use. The server announces both.
//!   Without an X server nothing is known, and the keys keep their names.
//!
//! What can be told apart from the system's calls is plain code, compiled and
//! tested on every system.

use std::sync::Arc;

use danywhere_core::key_combo::key_labels::Keyboard;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(any(test, target_os = "windows"))]
mod windows;
#[cfg(any(test, target_os = "linux"))]
mod x11;

/// The writing keys of a PC keyboard, by the names of their places
/// (`KeyboardEvent.code`).
#[cfg(any(test, target_os = "windows", target_os = "linux"))]
const PC_PLACES: [&str; 48] = [
    "Digit1",
    "Digit2",
    "Digit3",
    "Digit4",
    "Digit5",
    "Digit6",
    "Digit7",
    "Digit8",
    "Digit9",
    "Digit0",
    "Minus",
    "Equal",
    "KeyQ",
    "KeyW",
    "KeyE",
    "KeyR",
    "KeyT",
    "KeyY",
    "KeyU",
    "KeyI",
    "KeyO",
    "KeyP",
    "BracketLeft",
    "BracketRight",
    "KeyA",
    "KeyS",
    "KeyD",
    "KeyF",
    "KeyG",
    "KeyH",
    "KeyJ",
    "KeyK",
    "KeyL",
    "Semicolon",
    "Quote",
    "Backquote",
    "Backslash",
    "KeyZ",
    "KeyX",
    "KeyC",
    "KeyV",
    "KeyB",
    "KeyN",
    "KeyM",
    "Comma",
    "Period",
    "Slash",
    "IntlBackslash",
];

/// Hears the keyboard as it is now; `None` where it can't be read.
pub type Hears = Arc<dyn Fn(Option<Keyboard>) + Send + Sync>;

/// Tells `hears` the keyboard now, and again whenever it may have changed, as
/// long as the app runs. Called once, on the main thread, where macOS reads
/// its layouts and tells `hears`; Windows and Linux do both on a thread of
/// their own, since the X server may not answer.
pub fn follow(hears: Hears) {
    #[cfg(target_os = "macos")]
    macos::follow(hears);
    #[cfg(target_os = "windows")]
    spawn(move || windows::follow(&*hears));
    #[cfg(target_os = "linux")]
    spawn(move || x11::follow(&*hears));
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    drop(hears);
}

#[cfg(any(target_os = "windows", target_os = "linux"))]
fn spawn(run: impl FnOnce() + Send + 'static) {
    let started = std::thread::Builder::new()
        .name("keyboard-layout".to_string())
        .spawn(run);
    if let Err(e) = started {
        log::warn!("Can't follow the keyboard's layout: {e}");
    }
}

/// Tells `hears` the keyboard once more, on the main thread: macOS doesn't
/// announce that somebody types on another keyboard, whose keys beside "1"
/// and the left Shift may have changed places (ISO and ANSI). Elsewhere the
/// thread of [`follow`] sees it.
pub fn look_again(hears: &dyn Fn(Option<Keyboard>)) {
    #[cfg(target_os = "macos")]
    hears(macos::read());
    #[cfg(not(target_os = "macos"))]
    let _ = hears;
}

/// What is read here in a test that needs macOS's own layouts on the main
/// thread (`tests/keyboard_signs.rs`).
#[cfg(target_os = "macos")]
pub mod on_macos {
    pub use super::macos::{layout_named, read};
}
