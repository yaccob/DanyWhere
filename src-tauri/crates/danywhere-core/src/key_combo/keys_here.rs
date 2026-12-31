//! Which key of this keyboard a stored name means, for the keys DanyWhere
//! presses itself (`own_keys`): the one the library in use registers by that
//! name, so that what goes out is what the page shows (`key_labels`) and a
//! shortcut on that very key is known to hear it.
//!
//! handy-keys and macOS go by a key's place ([`codes_of`]); the system's
//! shortcuts on Windows and Linux go by what the key says ([`goes_by_sign`]).
//! There a name is the key they take: on Windows the one with the sign's
//! virtual key, under X11 the first whose symbols hold the sign
//! (`pressed_keys`). A name they take no key for (the hyphen on a French
//! keyboard on Windows, the apostrophe under X11) is the key that says it
//! without a modifier, else the one at the name's place: the Latin letters of
//! a Russian keyboard are printed there.
//!
//! Where the keyboard can't be read under X11, a key goes out by its place
//! and any shortcut on a writing key may lie on it ([`KeysHere::same_key`]).

use super::key_codes::{codes_of, Code};
use super::key_labels::{virtual_key, Keyboard, Layout};
use super::pressed_keys::{place_of, x_key_code};
use super::Key;
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;

/// Whether `implementation` finds a writing key by what it says on
/// `platform`, not by its place.
pub(super) fn goes_by_sign(platform: KeyPlatform, implementation: KeyboardImplementation) -> bool {
    platform != KeyPlatform::Macos && implementation != KeyboardImplementation::HandyKeys
}

/// The keyboard as the library in use finds its keys.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeysHere {
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
    /// `None` where it can't be read.
    keyboard: Option<Keyboard>,
}

impl KeysHere {
    pub fn new(
        platform: KeyPlatform,
        implementation: KeyboardImplementation,
        keyboard: Option<Keyboard>,
    ) -> Self {
        Self {
            platform,
            implementation,
            keyboard,
        }
    }

    /// Every key by its place, as handy-keys finds it.
    pub fn by_place(platform: KeyPlatform) -> Self {
        Self::new(platform, KeyboardImplementation::HandyKeys, None)
    }

    pub(super) fn platform(&self) -> KeyPlatform {
        self.platform
    }

    /// Whether a key held as one of the library's shortcuts takes every other
    /// key with it: X11 hands the whole keyboard to the program that
    /// registered it until that key is up, DanyWhere's own keys too.
    pub fn held_key_takes_every_key(&self) -> bool {
        self.platform == KeyPlatform::Linux && self.implementation == KeyboardImplementation::Tauri
    }

    /// The code DanyWhere presses `key` by; `None` where this system has none.
    pub fn pressed(&self, key: Key) -> Option<Code> {
        let by_place = codes_of(key)?.on(self.platform);
        let Some(sign) = self.sign(key) else {
            return by_place;
        };
        let taken = self.taken(key);
        if taken.is_some_and(|code| self.has(code)) {
            return taken;
        }
        self.says(sign).or(taken).or(by_place)
    }

    /// Whether a shortcut on `bound` hears the key DanyWhere presses for
    /// `sent`. In doubt it does: it steps aside for the moment of the key
    /// then, and nothing DanyWhere sends counts as the person's.
    pub fn same_key(&self, bound: Key, sent: Key) -> bool {
        if bound == sent || !goes_by_sign(self.platform, self.implementation) {
            return bound == sent;
        }
        if self.platform == KeyPlatform::Linux && self.keymap().is_none() {
            return self.writes(bound) && self.writes(sent);
        }
        match (self.taken(bound), self.pressed(sent)) {
            (Some(Code::Virtual(taken)), Some(Code::Place(place))) => self
                .virtual_key_at(place)
                .map_or(self.sign(bound).is_some(), |key| key == taken),
            (Some(taken), Some(pressed)) => taken == pressed,
            _ => false,
        }
    }

    /// The code the library registers `key` by; `None` where it takes none.
    pub fn taken(&self, key: Key) -> Option<Code> {
        let Some(sign) = self.sign(key) else {
            return codes_of(key)?.on(self.platform);
        };
        match self.platform {
            KeyPlatform::Windows => virtual_key(sign).map(Code::Virtual),
            _ => x_code(self.keymap()?.registered(sign)?),
        }
    }

    /// Whether this keyboard has a key with `code`, as far as can be told.
    fn has(&self, code: Code) -> bool {
        match (code, self.layout()) {
            (Code::Virtual(key), Some(layout)) => layout.with_virtual_key(key).is_some(),
            _ => true,
        }
    }

    /// The key that says `sign` without a modifier.
    fn says(&self, sign: char) -> Option<Code> {
        let mut keys = self.layout()?.0.iter();
        let (place, says) = keys.find(|(_, says)| says.plain == sign)?;
        match self.platform {
            KeyPlatform::Windows => Some(Code::Virtual(says.virtual_key)),
            _ => x_code(place),
        }
    }

    /// The character `key` is called by, where the library goes by it: a
    /// writing key's.
    fn sign(&self, key: Key) -> Option<char> {
        let name = key.to_string();
        let mut signs = name.chars();
        match (signs.next(), signs.next()) {
            (Some(sign), None) if goes_by_sign(self.platform, self.implementation) => {
                Some(sign.to_ascii_lowercase())
            }
            _ => None,
        }
    }

    /// Whether `key` lies among the writing keys.
    fn writes(&self, key: Key) -> bool {
        let code = codes_of(key).and_then(|codes| codes.linux);
        code.is_some_and(|code| place_of(code + 8).is_some())
    }

    /// The virtual key at a scan code, which is X's key code less 8.
    fn virtual_key_at(&self, scan_code: u16) -> Option<u16> {
        let place = place_of(scan_code + 8)?;
        Some(self.layout()?.0.get(place)?.virtual_key)
    }

    /// The layout in use.
    fn layout(&self) -> Option<&Layout> {
        self.keyboard.as_ref()?.layouts.first()
    }

    fn keymap(&self) -> Option<&super::pressed_keys::Keymap> {
        self.keyboard.as_ref()?.keymap.as_ref()
    }
}

/// What X11 is sent the key at `place` by.
fn x_code(place: &str) -> Option<Code> {
    x_key_code(place).map(|code| Code::Place(u16::from(code)))
}

#[cfg(test)]
pub(crate) mod tests;
