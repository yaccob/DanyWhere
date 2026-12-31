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

/// An application that asks for the keyboard's state while it handles the
/// key finds the modifiers still down.
#[test]
fn the_modifiers_stay_down_for_the_hold() {
    let mut out = Noted::default();
    press(&mut out, &[Key::Control, Key::Shift], V, HOLD).unwrap();
    assert_eq!(
        out.did,
        [
            Did::Sent(vec![(Key::Control, Press)]),
            Did::Sent(vec![(Key::Shift, Press)]),
            Did::Sent(vec![(V, Click)]),
            Did::Paused(HOLD),
            Did::Sent(vec![(Key::Shift, Release)]),
            Did::Sent(vec![(Key::Control, Release)]),
        ]
    );
}

#[test]
fn a_refused_key_is_told() {
    for (call, says) in [(0, "press"), (1, "click"), (3, "release")] {
        let mut out = Noted {
            fails: Some(call),
            ..Noted::default()
        };
        let error = press(&mut out, &[Key::Control], V, HOLD).unwrap_err();
        assert!(
            error.contains(says) && error.ends_with("refused"),
            "{error}"
        );
    }
}
