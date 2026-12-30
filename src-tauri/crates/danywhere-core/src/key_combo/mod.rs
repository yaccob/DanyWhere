//! Key combinations as DanyWhere stores them ("ctrl+option_left+space"):
//! parsing, the modifier sides and writing them back, and whether each
//! keyboard implementation can register one ([`rules`], with the accelerator
//! syntax of Tauri's plugin in [`accelerator`]).
//!
//! A copy of the plain value types of handy-keys 0.3.5 (`Key`, `Modifiers`,
//! `Hotkey`), the library that registers the shortcuts in the app. The core
//! can't depend on handy-keys itself, because it brings the event taps of
//! every operating system with it; the core needs only the names and their
//! rules. Changed for the core: no serde, `to_handy_string_for` takes the
//! system instead of reading the build's, and the error type has only the
//! parsing errors. The app checks that both parse every key and modifier
//! name alike (`shortcut::handy_keys`, tests), so an update of handy-keys
//! that changes the names fails there.
//!
//! The code copied from handy-keys (`hotkey`, `key`, `modifiers`) is under
//! its licence:
//!
//! MIT License
//!
//! Copyright (c) 2026 handy-computer
//!
//! Permission is hereby granted, free of charge, to any person obtaining a copy
//! of this software and associated documentation files (the "Software"), to deal
//! in the Software without restriction, including without limitation the rights
//! to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
//! copies of the Software, and to permit persons to whom the Software is
//! furnished to do so, subject to the following conditions:
//!
//! The above copyright notice and this permission notice shall be included in all
//! copies or substantial portions of the Software.
//!
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
//! IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
//! FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
//! AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
//! LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
//! OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
//! SOFTWARE.

use std::fmt;

pub mod accelerator;
mod hotkey;
mod key;
pub mod key_codes;
pub mod key_labels;
pub mod keys_here;
pub mod mac_names;
mod modifiers;
pub mod pressed_keys;
pub mod registration;
pub mod rules;

pub use hotkey::Hotkey;
pub use key::Key;
pub use modifiers::Modifiers;

/// Why a combination doesn't parse; the texts are handy-keys' own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    EmptyHotkey,
    InvalidHotkeyFormat(String),
    UnknownKey(String),
    UnknownModifier(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyHotkey => {
                write!(
                    f,
                    "Hotkey cannot be empty (must have at least a key or modifiers)"
                )
            }
            Self::InvalidHotkeyFormat(detail) => write!(f, "Invalid hotkey format: {detail}"),
            Self::UnknownKey(name) => write!(f, "Unknown key: {name}"),
            Self::UnknownModifier(name) => write!(f, "Unknown modifier: {name}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;
