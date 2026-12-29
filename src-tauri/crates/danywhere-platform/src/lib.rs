//! DanyWhere's platform adapters: inserting a text (the clipboard, key
//! presses, the receipt-sequenced paste, the input method and the "Insert
//! Last Dictation" service on macOS), reading the selection and the window
//! title of the application in front, Accessibility and Secure Input, and
//! what the operating system says about its languages, its memory and the
//! hosts its proxy settings exempt; and the user's transcription hook, run
//! as a process (`transcription_hook`); and the account's full name, which
//! the first setup suggests (`account_name`).
//!
//! The backend has three layers: the core (`danywhere-core`), the adapters
//! (this crate among them) and the app. This crate depends on the core and on
//! the operating system's libraries, never on Tauri or the app. What it needs
//! of the app comes through the port [`platform_host::PlatformHost`] (and
//! `secure_input::SecureInputHost`), which the app implements.
//!
//! Test helpers of this crate (fakes, `testing` modules) are compiled with
//! `cfg(any(test, feature = "test-support"))`; the app's tests turn the
//! feature on through their dev-dependency.

pub mod accessibility;
pub mod account_name;
pub mod app_menu;
pub mod clipboard;
pub mod clipboard_copy;
pub mod clipboard_probe;
pub mod clipboard_restore;
pub mod clipboard_snapshot;
pub mod focused_field;
pub mod front_before_menu;
pub mod hotkey_time;
pub mod input;
pub mod input_method;
pub mod insert_service;
pub mod insertion_place;
pub mod key_state;
pub mod keyboard_signs;
pub mod keyboards;
pub mod keymap;
pub mod keys_down;
#[cfg(target_os = "macos")]
mod mac_layout;
pub mod menu_quit;
pub mod microphone_permission;
pub mod own_focus;
pub mod own_keys_out;
pub mod package_on_disk;
pub mod paste_tx;
pub mod pasteboard_turn;
pub mod platform_host;
#[cfg(target_os = "linux")]
pub mod primary_selection;
pub mod processor;
pub mod secure_input;
pub mod selected_text;
pub mod system_languages;
pub mod system_memory;
pub mod system_proxy;
pub mod system_uptime;
#[cfg(target_os = "macos")]
pub mod terminate;
#[cfg(all(test, target_os = "macos"))]
mod test_pasteboard;
#[cfg(target_os = "macos")]
pub mod title_query;
#[cfg(target_os = "linux")]
mod tool_lookup;
pub mod transcription_hook;
pub mod tray_host;
pub mod typing_tool_failure;
pub mod utils;
pub mod webkit_renderer;
pub mod window_capture;
pub mod window_space;
#[cfg(target_os = "linux")]
mod wl_copy;
