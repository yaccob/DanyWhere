//! The keyboard library of every bench that plays whole keys
//! ([`super::workflow_states::Desk`], [`super::side_by_side`]): which keys are
//! down, and whose each of them is. The rules are handy-keys': it looks a
//! combination up as it goes down, among what the app has registered by then
//! (`tap_key`), and whatever goes down gives a key held back to the app in
//! front (`TapThrough::on_key`). What a bench tells its flow of it is its own.

use super::today::HOLD_MS;
use super::workflow_states::App;
use crate::key_sides::identical_press;
use crate::settings::ShortcutBinding;

/// How the library takes a key that is down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum KeyPress {
    /// It reports the press and the release.
    Plain,
    /// Held back until its hold time.
    Back,
    /// A press that would be held back, and is DanyWhere's: past its hold
    /// time, or at once during a recording that shows.
    Held,
    /// The app's in front: registered by nobody, or held back and given back.
    Theirs,
}

/// A key down.
#[derive(Clone)]
pub(super) struct Down {
    pub combo: String,
    pub since: u64,
    pub press: KeyPress,
    /// What its press came under; none where nothing of DanyWhere's heard it.
    pub binding: Option<ShortcutBinding>,
    /// For how long the library holds such a press back, where it does.
    held_back_for: Option<u64>,
    /// The profile it was pressed in, where its workflow has no circles
    /// between recordings: its release means nothing in another one. Only a
    /// `Desk` asks.
    pub only_in: Option<String>,
}

/// What a press comes to, in the order it is told in.
pub(super) struct Pressed {
    /// One held back that goes to the app in front first.
    pub given_back: Option<Down>,
    pub down: Down,
}

#[derive(Clone, Default)]
pub(super) struct KeysDown(Vec<Down>);

impl std::ops::Deref for KeysDown {
    type Target = Vec<Down>;
    fn deref(&self) -> &Vec<Down> {
        &self.0
    }
}

impl std::ops::DerefMut for KeysDown {
    fn deref_mut(&mut self) -> &mut Vec<Down> {
        &mut self.0
    }
}

impl KeysDown {
    /// `combo` goes down at `now`, with what `app` has registered at that
    /// moment: told of a key given back, it may register others, which comes
    /// too late for this press. `shows`: a recording that shows pauses the
    /// holding back.
    pub fn goes_down(&mut self, app: &App, combo: &str, now: u64, shows: bool) -> Pressed {
        let comes_as = app.comes_as(combo);
        let mut registered = app.registered.values();
        let is_it = |one: &&ShortcutBinding| identical_press(&one.current_binding, &comes_as);
        let binding = registered.find(is_it).cloned();
        let held_back_for = binding.as_ref().and_then(|one| app.holds_back(one));
        let given_back = self.gives_back();
        // A press of one that is down: nobody heard its release.
        self.0.retain(|down| down.combo != combo);
        let down = Down {
            combo: combo.to_string(),
            since: now,
            press: match (&binding, held_back_for) {
                (None, _) => KeyPress::Theirs,
                (_, Some(_)) if shows => KeyPress::Held,
                (_, Some(_)) => KeyPress::Back,
                (_, None) => KeyPress::Plain,
            },
            binding,
            held_back_for,
            only_in: None,
        };
        self.0.push(down.clone());
        Pressed { given_back, down }
    }

    /// Whatever goes down gives the key held back to the app in front.
    pub fn gives_back(&mut self) -> Option<Down> {
        let mut all = self.0.iter_mut();
        let back = all.find(|down| down.press == KeyPress::Back)?;
        back.press = KeyPress::Theirs;
        Some(back.clone())
    }

    /// When the hold time of the key held back is over.
    pub fn held_at(&self) -> Option<u64> {
        let back = self.0.iter().find(|down| down.press == KeyPress::Back)?;
        Some(back.since + back.held_back_for.unwrap_or(HOLD_MS))
    }

    /// That hold time is over.
    pub fn is_held(&mut self) -> Down {
        let mut all = self.0.iter_mut();
        let back = all.find(|down| down.press == KeyPress::Back);
        let back = back.expect("one is held back");
        back.press = KeyPress::Held;
        back.clone()
    }
}

/// What isn't registered as it goes down is the app's in front, also where the
/// press gives back a key held back and is registered right after it.
#[test]
fn a_key_is_looked_up_before_one_held_back_is_given_back() {
    use crate::append_text::KeyPlatform::Macos;
    use crate::settings::KeyboardImplementation::HandyKeys;
    let settings = super::workflow_states::factory(Macos, HandyKeys);
    let mut app = App::new(&settings, Macos, HandyKeys);
    let binding = |id: String, keys: &str| ShortcutBinding {
        id,
        current_binding: keys.to_string(),
        ..app.registered.values().next().unwrap().clone()
    };
    let hold = binding(crate::start_keys::hold_binding_id("one"), "space");
    let start = binding(crate::start_keys::start_binding_id("two"), "ctrl+g");
    app.registered = [(hold.id.clone(), hold)].into();
    let mut keys = KeysDown::default();
    assert_eq!(
        keys.goes_down(&app, "space", 0, false).down.press,
        KeyPress::Back
    );
    let mut later = keys.clone();
    let pressed = keys.goes_down(&app, "ctrl+g", 90, false);
    assert_eq!(pressed.given_back.unwrap().combo, "space");
    assert_eq!(pressed.down.press, KeyPress::Theirs);
    app.registered.insert(start.id.clone(), start);
    let pressed = later.goes_down(&app, "ctrl+g", 90, false);
    assert_eq!(pressed.given_back.unwrap().combo, "space");
    assert_eq!(pressed.down.press, KeyPress::Plain);
    assert_eq!(later.held_at(), None);
}
