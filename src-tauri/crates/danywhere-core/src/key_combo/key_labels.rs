//! What is printed on the writing keys a stored combination names, by the
//! keyboard's layout, for every place that shows one.
//!
//! A combination is stored with the names of the English keyboard, and which
//! key a name means depends on who registers it: handy-keys and macOS go by
//! the key's place, so the name of the key that says Z on a German keyboard is
//! "y"; the system's shortcuts on Windows and Linux go by what the key says
//! (`pressed_keys`). [`labels`] finds the key of each name as the library in
//! use finds it, and says what the key says without Shift: a letter as the
//! capital Shift makes of it, "ß", "&" or a dead key's "´" as they are. The
//! stored name never changes, and it stays what is shown where no layout can
//! be read.
//!
//! A layout without Latin letters (Russian, Greek, Arabic) says nothing here:
//! its keyboards have the Latin letters printed beside the others, and the
//! systems' menus write shortcuts with them. The next layout set up that has
//! them counts then ([`Keyboard::layouts`]), so a person who switches between
//! German and Russian reads the same keys all the time.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use super::pressed_keys::{places, Keymap};
use crate::append_text::KeyPlatform;
use crate::events::{CoreEvent, EventSink};
use crate::settings::KeyboardImplementation;

/// What a key says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeySign {
    /// Without a modifier; a dead key's accent as a character of its own.
    pub plain: char,
    /// With Shift, where it says something then.
    pub shifted: Option<char>,
    /// Windows' virtual key of it; 0 on the other systems.
    pub virtual_key: u16,
}

/// A layout: what each writing key says, by the name of its place
/// (`KeyboardEvent.code`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layout(pub BTreeMap<&'static str, KeySign>);

/// The keyboard as the system describes it now.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Keyboard {
    /// The layout in use, then the others to go by where that one has no
    /// Latin letters, the likeliest first.
    pub layouts: Vec<Layout>,
    /// The X server's list, which the system's shortcuts look a key up in on
    /// Linux.
    pub keymap: Option<Keymap>,
}

/// More than half of the alphabet: a layout with Latin letters has all of it
/// or nearly, one without has none.
const LATIN_LETTERS: usize = 14;

impl Layout {
    fn has_latin_letters(&self) -> bool {
        let letters = ('a'..='z').filter(|letter| {
            self.0
                .values()
                .any(|sign| sign.plain.eq_ignore_ascii_case(letter))
        });
        letters.count() >= LATIN_LETTERS
    }

    fn with_virtual_key(&self, key: u16) -> Option<&KeySign> {
        self.0.values().find(|sign| sign.virtual_key == key)
    }
}

/// The names a key's place is stored by: the English keyboard's, handy-keys'
/// for the two `pressed_keys` has no name for, and the window's own name of
/// the key beside the left Shift.
fn names() -> impl Iterator<Item = (&'static str, String)> {
    let others = [
        ("Quote", "'"),
        ("IntlBackslash", "§"),
        ("IntlBackslash", "intlbackslash"),
    ];
    places()
        .filter_map(|(place, own)| Some((place, own?.to_string())))
        .chain(others.map(|(place, name)| (place, name.to_string())))
}

/// The virtual key by which Windows takes `name`: a letter's or digit's own,
/// and for a sign the one global-hotkey 0.8 registers, as in
/// `src/lib/utils/pressedKey.ts`.
fn virtual_key(name: &str) -> Option<u16> {
    let mut chars = name.chars();
    let (Some(name), None) = (chars.next(), chars.next()) else {
        return None;
    };
    Some(match name {
        'a'..='z' | '0'..='9' => name.to_ascii_uppercase() as u16,
        ';' => 0xBA,
        '=' => 0xBB,
        ',' => 0xBC,
        '-' => 0xBD,
        '.' => 0xBE,
        '/' => 0xBF,
        '`' => 0xC0,
        '[' => 0xDB,
        '\\' => 0xDC,
        ']' => 0xDD,
        '\'' => 0xDE,
        _ => return None,
    })
}

/// Whether Windows gives a letter's or digit's virtual key, by which
/// handy-keys names the key wherever it lies.
fn is_letter_or_digit(virtual_key: u16) -> bool {
    matches!(virtual_key, 0x30..=0x39 | 0x41..=0x5A)
}

/// The key that `name`, the name of `place`, means where `implementation`
/// registers it on `platform`.
fn key_of<'a>(
    name: &str,
    place: &str,
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
    layout: &'a Layout,
    keymap: Option<&Keymap>,
) -> Option<&'a KeySign> {
    let handy_keys = implementation == KeyboardImplementation::HandyKeys;
    match platform {
        KeyPlatform::Windows if handy_keys => {
            let by_name = virtual_key(name).filter(|key| is_letter_or_digit(*key));
            match by_name {
                Some(key) => layout.with_virtual_key(key),
                None => layout
                    .0
                    .get(place)
                    .filter(|sign| !is_letter_or_digit(sign.virtual_key)),
            }
        }
        KeyPlatform::Windows => layout.with_virtual_key(virtual_key(name)?),
        KeyPlatform::Linux if !handy_keys => {
            let mut chars = name.chars();
            let (Some(sign), None) = (chars.next(), chars.next()) else {
                return None;
            };
            layout.0.get(keymap?.registered(sign)?)
        }
        _ => layout.0.get(place),
    }
}

/// What to print for a key that says `sign`; `None` where it says nothing one
/// can read.
fn printed(sign: &KeySign) -> Option<char> {
    // An accent to be put onto a letter has none here.
    let combines = matches!(sign.plain, '\u{300}'..='\u{36f}');
    if sign.plain.is_control() || sign.plain.is_whitespace() || combines {
        return None;
    }
    Some(match sign.shifted {
        Some(capital) if sign.plain.is_lowercase() && capital.is_uppercase() => capital,
        _ => sign.plain,
    })
}

/// The label of each key name whose key says something else than the name, on
/// this keyboard. Empty where the names are what the keys say, as on an
/// English keyboard, and where no layout could be read.
pub fn labels(
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
    keyboard: Option<&Keyboard>,
) -> BTreeMap<String, String> {
    let Some((keyboard, layout)) = keyboard.and_then(|keyboard| {
        let layout = keyboard.layouts.iter().find(|l| l.has_latin_letters())?;
        Some((keyboard, layout))
    }) else {
        return BTreeMap::new();
    };
    names()
        .filter_map(|(place, name)| {
            let sign = key_of(
                &name,
                place,
                platform,
                implementation,
                layout,
                keyboard.keymap.as_ref(),
            )?;
            let label = printed(sign)?.to_string();
            (label != name.to_uppercase()).then_some((name, label))
        })
        .collect()
}

/// The keyboard read last, kept for the windows that ask, and told to them as
/// it changes.
#[derive(Default)]
pub struct KeyboardNow(Mutex<Option<Keyboard>>);

impl KeyboardNow {
    /// The system describes its keyboard as `keyboard`; `None` where it
    /// can't be read. Tells the windows where that is news.
    pub fn is(&self, keyboard: Option<Keyboard>, events: &dyn EventSink) {
        {
            let mut now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            if *now == keyboard {
                return;
            }
            *now = keyboard;
        }
        events.send(CoreEvent::KeyLabelsChanged);
    }

    /// [`labels`] on the keyboard read last.
    pub fn labels(
        &self,
        platform: KeyPlatform,
        implementation: KeyboardImplementation,
    ) -> BTreeMap<String, String> {
        let now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        labels(platform, implementation, now.as_ref())
    }
}

#[cfg(test)]
mod tests;
