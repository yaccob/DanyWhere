use super::*;
use Direction::{Click, Press, Release};

const V: Key = Key::Unicode('v');
const HOLD: Duration = Duration::from_millis(100);

/// What a paste's keys asked of the system.
#[derive(Debug, PartialEq)]
enum Did {
    Sent(Vec<(Key, Direction)>),
    Paused(Duration),
}

/// Notes each call; the one with the number `fails` is refused.
#[derive(Default)]
struct Noted {
    did: Vec<Did>,
    fails: Option<usize>,
}

impl KeysOut for Noted {
    fn send(&mut self, keys: &[(Key, Direction)]) -> Result<(), String> {
        if self.fails == Some(self.did.len()) {
            return Err("refused".to_string());
        }
        self.did.push(Did::Sent(keys.to_vec()));
        Ok(())
    }

    fn pause(&mut self, time: Duration) {
        self.did.push(Did::Paused(time));
    }
}

/// Windows puts the keys of one call into the input as a block, with nothing
/// typed in between, so no letter of the person's meets the paste's Ctrl.
/// The hold follows with every key up: the callers count on that time, after
/// which the old clipboard comes back.
#[test]
fn on_windows_the_keys_go_out_in_one_call() {
    let mut out = Noted::default();
    press(&mut out, KeyPlatform::Windows, &[Key::Control], V, HOLD).unwrap();
    assert_eq!(
        out.did,
        [
            Did::Sent(vec![
                (Key::Control, Press),
                (V, Click),
                (Key::Control, Release)
            ]),
            Did::Paused(HOLD),
        ]
    );
}

#[test]
fn on_windows_several_modifiers_go_out_in_the_same_call() {
    let mut out = Noted::default();
    let modifiers = [Key::Control, Key::Shift];
    press(&mut out, KeyPlatform::Windows, &modifiers, V, HOLD).unwrap();
    assert_eq!(
        out.did,
        [
            Did::Sent(vec![
                (Key::Control, Press),
                (Key::Shift, Press),
                (V, Click),
                (Key::Shift, Release),
                (Key::Control, Release),
            ]),
            Did::Paused(HOLD),
        ]
    );
}

/// An application that asks for the keyboard's state while it handles the
/// key finds the modifiers still down.
#[test]
fn elsewhere_the_modifiers_stay_down_for_the_hold() {
    for system in [KeyPlatform::Macos, KeyPlatform::Linux] {
        let mut out = Noted::default();
        press(&mut out, system, &[Key::Control, Key::Shift], V, HOLD).unwrap();
        assert_eq!(
            out.did,
            [
                Did::Sent(vec![(Key::Control, Press)]),
                Did::Sent(vec![(Key::Shift, Press)]),
                Did::Sent(vec![(V, Click)]),
                Did::Paused(HOLD),
                Did::Sent(vec![(Key::Shift, Release)]),
                Did::Sent(vec![(Key::Control, Release)]),
            ],
            "{system:?}"
        );
    }
}

/// A call refused says so and ends the paste's keys.
#[test]
fn a_refused_key_is_told() {
    use KeyPlatform::{Linux, Macos, Windows};
    for (system, call, says) in [
        (Macos, 0, "press"),
        (Linux, 1, "click"),
        (Linux, 3, "release"),
        (Windows, 0, "press"),
    ] {
        let mut out = Noted {
            fails: Some(call),
            ..Noted::default()
        };
        let error = press(&mut out, system, &[Key::Control], V, HOLD).unwrap_err();
        assert!(
            error.contains(says) && error.ends_with("refused"),
            "{error}"
        );
        assert_eq!(out.did.len(), call, "{system:?}: nothing follows");
    }
}
