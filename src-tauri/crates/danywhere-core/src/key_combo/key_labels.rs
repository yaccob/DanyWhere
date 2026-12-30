//! What is printed on the writing keys a stored combination names, by the
//! keyboard's layout, for every place that shows one.
//!
//! A combination is stored with the names of the English keyboard, and which
//! key a name means depends on who registers it: handy-keys and macOS go by
//! the key's place, so the name of the key that says Z on a German keyboard is
//! "y"; the system's shortcuts on Windows and Linux go by what the key says
//! (`pressed_keys`, `keys_here::goes_by_sign`). [`labels`] finds the key of
//! each name as the library in use finds it, and says what the key says
//! without Shift: a letter as the capital Shift makes of it, "ß", "&" or a
//! dead key's "´" as they are. The stored name never changes, and it stays
//! what is shown where no layout can be read.
//!
//! A layout without Latin letters (Russian, Greek, Arabic) says nothing here:
//! its keyboards have the Latin letters printed beside the others, and the
//! systems' menus write shortcuts with them. The next layout set up that has
//! them counts then ([`Keyboard::layouts`]), so a person who switches between
//! German and Russian reads the same keys all the time.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

use super::keys_here::{goes_by_sign, KeysHere};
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

    /// The place of the key with a virtual key of Windows'.
    pub(super) fn with_virtual_key(&self, key: u16) -> Option<&'static str> {
        let mut keys = self.0.iter();
        let (place, _) = keys.find(|(_, sign)| sign.virtual_key == key)?;
        Some(*place)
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

/// [`virtual_key`] of a name of one character.
fn virtual_key_of(name: &str) -> Option<u16> {
    virtual_key(one_sign(name)?)
}

/// The character `name` is, where it is a single one.
fn one_sign(name: &str) -> Option<char> {
    let mut chars = name.chars();
    let (Some(sign), None) = (chars.next(), chars.next()) else {
        return None;
    };
    Some(sign)
}

/// The virtual key by which Windows takes `name`: a letter's or digit's own,
/// and for a sign the one global-hotkey 0.8 registers, as in
/// `src/lib/utils/pressedKey.ts`.
pub(super) fn virtual_key(name: char) -> Option<u16> {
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

/// The place of the key that `name`, the name of `place`, means where
/// `implementation` registers it on `platform`; `None` where this keyboard has
/// no key for it.
fn key_of(
    name: &str,
    place: &'static str,
    platform: KeyPlatform,
    implementation: KeyboardImplementation,
    layout: &Layout,
    keymap: Option<&Keymap>,
) -> Option<&'static str> {
    let by_sign = goes_by_sign(platform, implementation);
    match platform {
        KeyPlatform::Windows if by_sign => layout.with_virtual_key(virtual_key_of(name)?),
        KeyPlatform::Linux if by_sign => keymap?.registered(one_sign(name)?),
        KeyPlatform::Windows => {
            let by_name = virtual_key_of(name).filter(|key| is_letter_or_digit(*key));
            match by_name {
                Some(key) => layout.with_virtual_key(key),
                None => {
                    let sign = layout.0.get(place);
                    let named_by_it = sign.is_some_and(|s| is_letter_or_digit(s.virtual_key));
                    (!named_by_it).then_some(place)
                }
            }
        }
        _ => Some(place),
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

/// A key of this keyboard by one of its stored names.
struct Named {
    name: String,
    place: &'static str,
    /// What the key says, or its [`own_text`].
    shown: String,
}

/// What a name is shown as where it says nothing about its key that one could
/// read there. "intlbackslash" is the window's word for handy-keys' "§".
fn own_text(name: &str) -> String {
    match name {
        "intlbackslash" => "§".to_string(),
        name => name.to_uppercase(),
    }
}

/// Leaves a text that two keys would show to one of them: to the one called
/// by it, which has no other, else to the first. The other is shown by its
/// name again, which may in turn be what a third one says.
fn one_key_each(keys: &mut [Named]) {
    loop {
        let (by_name, by_sign): (Vec<&Named>, Vec<&Named>) = keys
            .iter()
            .partition(|key| key.shown == own_text(&key.name));
        let mut shows = BTreeMap::new();
        for key in by_name.into_iter().chain(by_sign) {
            shows.entry(key.shown.clone()).or_insert(key.place);
        }
        let mut gave_way = false;
        for key in keys.iter_mut() {
            if shows[&key.shown] != key.place {
                key.shown = own_text(&key.name);
                gave_way = true;
            }
        }
        if !gave_way {
            return;
        }
    }
}

/// The label of each key name whose key says something else than the name, on
/// this keyboard; two keys never have the same one. Empty where the names are what the keys say, as on an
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
    let keymap = keyboard.keymap.as_ref();
    let mut keys: Vec<Named> = names()
        .filter_map(|(place, name)| {
            let place = key_of(&name, place, platform, implementation, layout, keymap)?;
            let says = layout.0.get(place).and_then(printed);
            let shown = says.map_or_else(|| own_text(&name), String::from);
            Some(Named { name, place, shown })
        })
        .collect();
    one_key_each(&mut keys);
    keys.into_iter()
        .filter(|key| key.shown != key.name.to_uppercase())
        .map(|key| (key.name, key.shown))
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

    /// Which key a name means on the keyboard read last.
    pub fn keys(&self, platform: KeyPlatform, implementation: KeyboardImplementation) -> KeysHere {
        let now = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        KeysHere::new(platform, implementation, now.clone())
    }
}

#[cfg(test)]
pub(super) mod tests;
