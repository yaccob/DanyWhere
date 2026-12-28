//! The keys behind a combination as a workflow needs them: its main key,
//! the one whose release ends the combination (user, 519 a: lifting a
//! modifier alone ends nothing), and its modifiers. The checks and the run
//! compare keys only through these functions, so a workflow the checks let
//! through never hangs in the run.

use crate::key_combo::{Hotkey, Modifiers};

/// A combination as its main key and its modifiers by kind (either side).
/// A combination of modifiers only has no main key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Keys {
    modifiers: u8,
    main: Option<String>,
}

const KINDS: [Modifiers; 5] = [
    Modifiers::CTRL,
    Modifiers::SHIFT,
    Modifiers::OPT,
    Modifiers::CMD,
    Modifiers::FN,
];

/// `modifiers` by kind, either side.
pub(super) fn kinds(modifiers: Modifiers) -> u8 {
    KINDS
        .iter()
        .enumerate()
        .filter(|(_, kind)| modifiers.intersects(**kind))
        .fold(0, |kinds, (bit, _)| kinds | 1 << bit)
}

/// The modifiers of `kinds`, either side of each.
pub(super) fn of_kinds(kinds: u8) -> Modifiers {
    let bits = KINDS.iter().enumerate();
    bits.filter(|(bit, _)| kinds & 1 << bit != 0)
        .fold(Modifiers::empty(), |all, (_, kind)| all | *kind)
}

impl Keys {
    /// The keys of `combo`, if it reads as a combination.
    pub(crate) fn of(combo: &str) -> Option<Self> {
        let hotkey = combo.trim().parse::<Hotkey>().ok()?;
        Some(Self {
            modifiers: kinds(hotkey.modifiers),
            main: hotkey.key.map(|key| key.to_string().to_lowercase()),
        })
    }

    /// Whether it has a main key.
    pub(super) fn has_main(&self) -> bool {
        self.main.is_some()
    }

    /// Its modifiers by kind ([`kinds`]).
    pub(super) fn modifiers(&self) -> u8 {
        self.modifiers
    }

    /// Whether `pressed` is `self` with modifiers added that are among
    /// `down`, those of the keys down from before; so is a modifier pressed
    /// as a key of its own.
    pub(super) fn is_with(&self, pressed: &Keys, down: u8) -> bool {
        let added = pressed.modifiers & !self.modifiers;
        self.main == pressed.main && self.modifiers & !pressed.modifiers == 0 && added & !down == 0
    }

    /// Whether `self` and `other` are one key for a release and the hold
    /// time: the same main key, or, of modifiers only, the same kinds.
    pub(crate) fn same_key(&self, other: &Keys) -> bool {
        match (&self.main, &other.main) {
            (Some(a), Some(b)) => a == b,
            (None, None) => self.modifiers == other.modifiers,
            _ => false,
        }
    }

    /// Whether `self`, modifiers only, has a modifier of `held`'s, so that
    /// it may go up as a part of it ([`Up::Modifiers`]).
    pub(super) fn shares_modifiers(&self, held: &Keys) -> bool {
        !self.has_main() && self.modifiers & held.modifiers != 0
    }
}

/// Whether `combo` reads as a combination.
pub(super) fn readable(combo: &str) -> bool {
    Keys::of(combo).is_some()
}

/// Whether `a` and `b` are one key for a release and the hold time: the
/// same main key, whatever modifiers each has (519 a), or, of modifiers
/// only, the same kinds.
pub(crate) fn same_key(a: &str, b: &str) -> bool {
    match (Keys::of(a), Keys::of(b)) {
        (Some(a), Some(b)) => a.same_key(&b),
        _ => false,
    }
}

/// Whether `combo` can go down while `held` are down: its main key isn't
/// one of theirs. Their modifiers don't bind it, since a modifier may go up
/// and down while the main key stays (519 a). A combination of modifiers
/// only can go down unless exactly it is down.
pub(super) fn can_press<'a>(held: impl IntoIterator<Item = &'a str>, combo: &str) -> bool {
    let Some(press) = Keys::of(combo) else {
        return false;
    };
    held.into_iter()
        .filter_map(Keys::of)
        .all(|down| !down.same_key(&press))
}

/// What the release of `combo` is while `held` are down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Up {
    /// The key `held[index]` goes up.
    Held(usize),
    /// Modifiers only that are down as part of a held combination: its
    /// release ends nothing there, and the combination stays down.
    Modifiers,
    /// Nothing that is down.
    Nothing,
}

/// What the release of `combo` is while `held` are down: one of them, or
/// modifiers that are down as part of one.
pub(super) fn release_of<'a>(held: impl IntoIterator<Item = &'a str>, combo: &str) -> Up {
    match Keys::of(combo) {
        Some(release) => release_of_keys(held.into_iter().map(Keys::of), &release),
        None => Up::Nothing,
    }
}

/// [`release_of`] with the keys read already; a held one that doesn't read
/// is `None`.
pub(super) fn release_of_keys(
    held: impl IntoIterator<Item = Option<impl std::borrow::Borrow<Keys>>>,
    release: &Keys,
) -> Up {
    let mut modifiers = 0;
    for (index, down) in held.into_iter().enumerate() {
        let Some(down) = down else {
            continue;
        };
        let down = down.borrow();
        if down.same_key(release) {
            return Up::Held(index);
        }
        modifiers |= down.modifiers;
    }
    if !release.has_main() && release.modifiers & !modifiers == 0 {
        Up::Modifiers
    } else {
        Up::Nothing
    }
}

/// Whether `pressed` is `named` with modifiers of a held key added: the
/// same main key, and its modifiers `named`'s with one of `added` more
/// (an instruction key pressed while a hold key's modifiers are down,
/// `instruction_keys::bindings_while_holding_on`).
pub(super) fn with_held_modifiers(named: &str, pressed: &str, added: &[u8]) -> bool {
    let (Some(named), Some(pressed)) = (Keys::of(named), Keys::of(pressed)) else {
        return false;
    };
    named.has_main()
        && named.same_key(&pressed)
        && pressed.modifiers != named.modifiers
        && added
            .iter()
            .any(|extra| named.modifiers | extra == pressed.modifiers)
}

/// `combo` in one spelling, for comparing and ordering.
pub(super) fn normalized(combo: &str) -> String {
    match combo.trim().parse::<Hotkey>() {
        Ok(hotkey) => hotkey.to_handy_string_for(true),
        Err(_) => combo.trim().to_lowercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cases the window's `mainKeyOf` is held to as well.
    #[test]
    fn one_key_is_one_key_as_the_table_says() {
        let table: serde_json::Value =
            serde_json::from_str(include_str!("../key_sides_cases.json")).unwrap();
        let cases = table["one_key"].as_array().unwrap();
        assert!(cases.len() > 5);
        for case in cases {
            let (a, b) = (case["a"].as_str().unwrap(), case["b"].as_str().unwrap());
            assert_eq!(same_key(a, b), case["one"], "{a} and {b}");
        }
    }

    #[test]
    fn a_key_goes_down_unless_its_main_key_is_down_already() {
        let held = ["ctrl+space"];
        assert!(can_press(held, "ctrl+return"));
        assert!(can_press(held, "return"), "⌃ may have gone up");
        assert!(!can_press(held, "shift+space"));
        assert!(!can_press(held, "space"));
        assert!(can_press(held, "option_right"));
        assert!(can_press(["ctrl"], "ctrl+tab"));
        assert!(!can_press(["ctrl"], "ctrl_left"));
        assert!(!can_press([], "ctrl+banana"));
    }

    #[test]
    fn a_release_comes_for_a_key_that_is_down_or_a_held_modifier() {
        let held = ["ctrl+space", "tab"];
        assert_eq!(release_of(held, "ctrl_right+space"), Up::Held(0));
        assert_eq!(release_of(held, "space"), Up::Held(0), "by its main key");
        assert_eq!(release_of(held, "ctrl+tab"), Up::Held(1));
        assert_eq!(release_of(held, "ctrl"), Up::Modifiers);
        assert_eq!(release_of(held, "shift"), Up::Nothing);
        assert_eq!(release_of(held, "return"), Up::Nothing);
    }

    #[test]
    fn a_key_with_a_held_key_s_modifiers_added_is_that_key() {
        let ctrl = Keys::of("ctrl+space").unwrap().modifiers;
        let ctrl_shift = Keys::of("ctrl+shift+space").unwrap().modifiers;
        assert!(with_held_modifiers("tab", "ctrl+tab", &[ctrl]));
        assert!(with_held_modifiers(
            "tab",
            "ctrl+shift+tab",
            &[ctrl, ctrl_shift]
        ));
        assert!(!with_held_modifiers("tab", "ctrl+shift+tab", &[ctrl]));
        assert!(
            !with_held_modifiers("tab", "tab", &[ctrl]),
            "the key itself"
        );
        assert!(!with_held_modifiers("tab", "ctrl+return", &[ctrl]));
        assert!(with_held_modifiers("shift+tab", "ctrl+shift+tab", &[ctrl]));
    }
}
