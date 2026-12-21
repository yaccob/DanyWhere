//! DanyWhere: the modifiers of the paste's keys and of a text typed through
//! dotool or ydotool, where handy-keys on Linux hears them alone
//! (`danywhere_core::own_keys`, `Reach::modifiers_heard`): the shortcuts on
//! them alone step aside, and they count as DanyWhere's while the way that
//! sends them runs.

/// Sends the paste's keys, whose modifiers are `modifiers`, through the
/// first of `ways` that takes them (`send`). Where the shortcuts hear a
/// way's modifiers alone as the person's (`heard`,
/// `Reach::modifiers_heard`: dotool and ydotool through a uinput device
/// under handy-keys), they count as DanyWhere's in `own` while that way
/// sends them ([`noted_as_own`]), so its Ctrl starts and ends no shortcut,
/// and the shortcuts on them alone step aside for the paste
/// (`own_keys::with_modifiers_aside`, `aside`), so handy-keys keeps no
/// Ctrl from the application. Tauri's shortcuts need a key besides their
/// modifiers, and the paste's key is none of theirs.
pub(super) fn send_paste_chord(
    own: Option<&danywhere_core::own_keys::OwnKeys>,
    heard: impl Fn(danywhere_core::own_keys::KeyWay) -> bool,
    aside: &mut dyn danywhere_core::own_keys::StepAside,
    ways: &[danywhere_core::own_keys::KeyWay],
    modifiers: danywhere_core::key_combo::Modifiers,
    mut send: impl FnMut(danywhere_core::own_keys::KeyWay) -> Result<(), super::linux_tools::WayFailure>,
) -> Result<danywhere_core::own_keys::KeyWay, String> {
    let mut each = |way| noted_as_own(own, heard(way), modifiers, || send(way));
    if modifiers.is_empty() || !ways.iter().any(|way| heard(*way)) {
        return super::linux_tools::send_through(ways, &mut each);
    }
    // Which way takes the keys is known only once those before it failed:
    // a list with a way that is heard has the shortcuts on its modifiers
    // alone step aside, which costs nothing where a way that isn't takes
    // them after all.
    danywhere_core::own_keys::with_modifiers_aside(
        own,
        aside,
        modifiers,
        std::thread::sleep,
        || super::linux_tools::send_through(ways, &mut each),
    )
}

/// Runs `send`, which sends DanyWhere's `modifiers` by one way: where the
/// shortcuts hear that way's modifiers alone (`heard`), they count as
/// DanyWhere's in `own` while it runs and [`RETURN_WITHIN`] after
/// (`OwnKeys::modifiers_going`); a way they don't hear (wtype, xdotool,
/// Enigo) notes nothing, so the person's press in that moment stays
/// theirs.
///
/// [`RETURN_WITHIN`]: danywhere_core::own_keys::RETURN_WITHIN
fn noted_as_own<T>(
    own: Option<&danywhere_core::own_keys::OwnKeys>,
    heard: bool,
    modifiers: danywhere_core::key_combo::Modifiers,
    send: impl FnOnce() -> T,
) -> T {
    let out = own
        .filter(|_| heard)
        .map(|own| own.modifiers_going(modifiers));
    let sent = send();
    if let Some(out) = out {
        out.went_out(std::time::Instant::now());
    }
    sent
}

/// The modifiers a typing tool that sends through a uinput device presses
/// for a text: Shift for a capital letter, and with dotool, which types by
/// the keyboard's layout, AltGr (the right Alt) for a character of its
/// third level.
fn typing_modifiers(way: danywhere_core::own_keys::KeyWay) -> danywhere_core::key_combo::Modifiers {
    use danywhere_core::key_combo::Modifiers;
    match way {
        danywhere_core::own_keys::KeyWay::Dotool => Modifiers::SHIFT_LEFT | Modifiers::OPT_RIGHT,
        _ => Modifiers::SHIFT_LEFT,
    }
}

/// Types a text through `way` with `typing`. Where the shortcuts hear the
/// way's modifiers alone (`heard`: dotool and ydotool under handy-keys),
/// the Shift of a capital letter (and dotool's AltGr) is DanyWhere's while
/// it types, so it starts no shortcut on Shift alone and ends no hold the
/// person began, and the shortcuts on those modifiers alone step aside
/// meanwhile, so handy-keys keeps no Shift from the application.
pub(super) fn type_through(
    own: Option<&danywhere_core::own_keys::OwnKeys>,
    heard: bool,
    aside: &mut dyn danywhere_core::own_keys::StepAside,
    way: danywhere_core::own_keys::KeyWay,
    typing: &mut dyn FnMut() -> Result<(), String>,
) -> Result<(), String> {
    if !heard {
        return typing();
    }
    let modifiers = typing_modifiers(way);
    danywhere_core::own_keys::with_modifiers_aside(
        own,
        aside,
        modifiers,
        std::thread::sleep,
        || noted_as_own(own, true, modifiers, typing),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A step aside that notes what it is asked.
    #[derive(Default)]
    struct NotedAside(Vec<String>);

    impl danywhere_core::own_keys::StepAside for NotedAside {
        fn take_off(
            &mut self,
            key: danywhere_core::append_text::AppendKey,
        ) -> Result<bool, String> {
            self.0.push(format!("take off {key:?}"));
            Ok(true)
        }
        fn take_off_modifiers(
            &mut self,
            _own: Option<&danywhere_core::own_keys::OwnKeys>,
            modifiers: danywhere_core::key_combo::Modifiers,
        ) -> Result<bool, String> {
            self.0.push(format!("take off {modifiers:?}"));
            Ok(true)
        }
        fn put_back(&mut self) {
            self.0.push("put back".into());
        }
    }

    /// A ledger that reads the person's keyboards as holding nothing: a
    /// press of a modifier of ours is then ours (where the keyboards can't
    /// be read, it is the person's).
    fn ledger_reading_nothing_held() -> danywhere_core::own_keys::OwnKeys {
        use danywhere_core::own_keys::{HeldKeys, Keyboards, OwnKeys};
        struct Nothing;
        impl Keyboards for Nothing {
            fn held(&self) -> Option<HeldKeys> {
                Some(HeldKeys::default())
            }
        }
        let own = OwnKeys::new();
        own.read_keyboards_with(std::sync::Arc::new(Nothing));
        own
    }

    /// The paste's Ctrl+V under handy-keys: its Ctrl starts and ends no
    /// shortcut while dotool or ydotool sends it, and counts as nobody's
    /// while wtype or xdotool does, whose keys handy-keys never hears,
    /// even where dotool is a way further down the list.
    #[test]
    fn the_paste_keys_modifiers_are_ours_only_while_a_way_the_shortcuts_hear_sends_them() {
        use danywhere_core::key_combo::Modifiers;
        use danywhere_core::own_keys::{Edge, KeyWay, OwnKeys};
        use std::time::Instant;
        let ctrl = Modifiers::CTRL_LEFT;
        let heard = |way: KeyWay| way.through_input_device();
        let ours_now = |own: &OwnKeys| own.is_own("ctrl", Edge::Down, Instant::now());

        let own = ledger_reading_nothing_held();
        let mut seen = Vec::new();
        let sent = send_paste_chord(
            Some(&own),
            heard,
            &mut NotedAside::default(),
            &[KeyWay::Dotool, KeyWay::Enigo],
            ctrl,
            |way| {
                seen.push((way, ours_now(&own)));
                Ok(())
            },
        );
        assert_eq!(sent, Ok(KeyWay::Dotool));
        assert_eq!(seen, [(KeyWay::Dotool, true)]);
        let later = Instant::now() + danywhere_core::own_keys::RETURN_WITHIN * 2;
        assert!(!own.is_own("ctrl", Edge::Down, later));

        // wtype takes it: nothing of ours is out.
        let own = ledger_reading_nothing_held();
        let mut seen = Vec::new();
        let sent = send_paste_chord(
            Some(&own),
            heard,
            &mut NotedAside::default(),
            &[KeyWay::Wtype, KeyWay::Dotool, KeyWay::Enigo],
            ctrl,
            |way| {
                seen.push((way, ours_now(&own)));
                Ok(())
            },
        );
        assert_eq!(sent, Ok(KeyWay::Wtype));
        assert_eq!(seen, [(KeyWay::Wtype, false)]);
        assert!(!ours_now(&own), "a person's press after it is theirs");

        // wtype fails, dotool takes over: ours only while dotool sends.
        let own = ledger_reading_nothing_held();
        let mut seen = Vec::new();
        send_paste_chord(
            Some(&own),
            heard,
            &mut NotedAside::default(),
            &[KeyWay::Wtype, KeyWay::Dotool],
            ctrl,
            |way| {
                seen.push((way, ours_now(&own)));
                match way {
                    KeyWay::Wtype => Err("no virtual keyboard".to_string().into()),
                    _ => Ok(()),
                }
            },
        )
        .unwrap();
        assert_eq!(seen, [(KeyWay::Wtype, false), (KeyWay::Dotool, true)]);

        // Where the shortcuts never hear the paste's modifiers alone
        // (Tauri's shortcuts, whose X11 grab hears every way but needs a
        // key), nothing is noted: the person's release of a hold in that
        // moment is theirs.
        let own = ledger_reading_nothing_held();
        send_paste_chord(
            Some(&own),
            |_| false,
            &mut NotedAside::default(),
            &[KeyWay::Dotool],
            ctrl,
            |_| {
                assert!(!ours_now(&own));
                assert!(!own.is_own("ctrl+space", Edge::Up, Instant::now()));
                Ok(())
            },
        )
        .unwrap();
    }

    /// A start shortcut on Ctrl alone: handy-keys would keep dotool's Ctrl
    /// from the application, which would get a "v". It steps aside while
    /// the paste's keys are out, as one on the very same key does, and
    /// comes back after them, whichever way took them; where no way of
    /// the list is heard, nothing steps aside.
    #[test]
    fn shortcuts_on_the_paste_modifiers_alone_step_aside_for_its_keys() {
        use danywhere_core::key_combo::Modifiers;
        use danywhere_core::own_keys::KeyWay;
        let ctrl = Modifiers::CTRL_LEFT;
        let heard = |way: KeyWay| way.through_input_device();
        let mut aside = NotedAside::default();
        let mut during = Vec::new();
        send_paste_chord(None, heard, &mut aside, &[KeyWay::Ydotool], ctrl, |_| {
            during.push(());
            Ok(())
        })
        .unwrap();
        assert_eq!(aside.0, ["take off Modifiers(CTRL_LEFT)", "put back"]);

        let mut aside = NotedAside::default();
        send_paste_chord(
            None,
            heard,
            &mut aside,
            &[KeyWay::Wtype, KeyWay::Xdotool, KeyWay::Enigo],
            ctrl,
            |_| Ok(()),
        )
        .unwrap();
        assert!(aside.0.is_empty(), "{:?}", aside.0);
    }

    /// Typing through dotool or ydotool: the Shift of a capital letter is
    /// DanyWhere's while it types, and a shortcut on Shift alone steps
    /// aside meanwhile, so it neither starts a recording nor keeps the
    /// Shift from the application. Not where the shortcuts don't hear it.
    #[test]
    fn typing_through_a_uinput_way_says_its_shift_is_ours() {
        use danywhere_core::own_keys::{Edge, KeyWay};
        use std::time::Instant;
        for (way, heard) in [
            (KeyWay::Dotool, true),
            (KeyWay::Ydotool, true),
            (KeyWay::Dotool, false),
        ] {
            let own = ledger_reading_nothing_held();
            let mut aside = NotedAside::default();
            let mut shift_ours = None;
            type_through(Some(&own), heard, &mut aside, way, &mut || {
                shift_ours = Some(own.is_own("shift", Edge::Down, Instant::now()));
                Ok(())
            })
            .unwrap();
            assert_eq!(shift_ours, Some(heard), "{way:?}, heard {heard}");
            let expected: Vec<String> = if heard {
                vec![
                    format!("take off {:?}", typing_modifiers(way)),
                    "put back".into(),
                ]
            } else {
                Vec::new()
            };
            assert_eq!(aside.0, expected, "{way:?}");
        }
        assert!(typing_modifiers(KeyWay::Ydotool)
            .contains(danywhere_core::key_combo::Modifiers::SHIFT_LEFT));
    }
}
