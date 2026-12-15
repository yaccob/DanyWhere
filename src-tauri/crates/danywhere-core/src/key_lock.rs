//! DanyWhere: keys that don't reach DanyWhere because another app holds them
//! (user, 2026-12-15, questions 388 to 391; sidecar note
//! `2026-12-15_1350_auftrag-gesperrte-tasten-deutlich-sagen`): what to say,
//! when to say it, and which press ends the recording all the same.
//!
//! macOS Secure Input silences handy-keys. Its fallback registers the
//! shortcuts through the system's (`secure_input`), which leaves out what
//! Carbon can't have: a hold shortcut without Ctrl, Alt or Cmd, one with fn,
//! one another app took. An end shortcut left out would leave only a cancel,
//! so a press of a start shortcut then ends the recording, inserting only
//! ([`way_out`], `end_keys::EndChoice::InsertOnly`).
//!
//! The overlay says so only where it concerns the user ([`Told::next`]):
//! while an end shortcut of the running recording doesn't get through, and
//! once per lock when hold shortcuts don't. Which app holds the keys is a
//! guess of macOS's, so every text says "probably".
//!
//! On Windows a window that runs as administrator takes every key from
//! DanyWhere, which doesn't: the overlay says that too, with the same button
//! ([`KeyLockHint::Elevated`]). No shortcut ends the recording there.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::end_keys::{end_id_of, EndKey};
use crate::profiles::ProfileValues;
use crate::settings::ShortcutBinding;
use crate::start_keys::{hold_id_of, start_binding_id, start_id_of};

/// The holder's name when the process macOS names has ended meanwhile.
pub const GONE_HOLDER: &str = "(process no longer running)";

/// How long the overlay says that hold shortcuts don't get through.
pub const HOLDS_SHOWN_FOR: Duration = Duration::from_secs(6);

/// What most likely lets go of the keys.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum KeyLockRemedy {
    /// Click an ordinary text field in the app, away from its password field.
    TextField,
    /// Terminal's menu item "Secure Keyboard Entry".
    TerminalMenu,
    /// iTerm2's menu item of the same name, English in every language.
    ItermMenu,
    /// Unlock the password manager or close its window.
    PasswordManager,
    /// Lock the screen and unlock it with the password: the login window, or
    /// no app macOS can name.
    LockScreen,
}

/// The keys that don't reach DanyWhere now, and what helps.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
pub struct KeyLock {
    /// The app that probably holds them; none when it ended or macOS names
    /// none.
    pub holder: Option<String>,
    pub remedy: KeyLockRemedy,
    /// The combinations of the end shortcuts that don't get through.
    pub ends: Vec<String>,
    /// Those of the hold shortcuts.
    pub holds: Vec<String>,
    /// Those of every other shortcut, which the settings window names.
    pub others: Vec<String>,
    /// The start shortcut that ends the recording meanwhile, inserting only.
    pub end_with: Option<String>,
}

/// What the overlay says now.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum KeyLockHint {
    /// End shortcuts don't get through: shown as long as that is so.
    Ends(KeyLock),
    /// Only hold shortcuts don't: shown for a moment, once per lock.
    Holds(KeyLock),
    /// The window in front runs as administrator and takes every key
    /// (Windows): shown as long as that is so.
    Elevated,
}

/// The password managers and password dialogs that hold the keys while
/// their window waits for a password, as macOS names their processes.
const PASSWORD_MANAGERS: &[&str] = &[
    "1password",
    "bitwarden",
    "dashlane",
    "enpass",
    "keepassxc",
    "keeper",
    "keychain access",
    "lastpass",
    "nordpass",
    "passwords",
    "pinentry",
    "proton pass",
    "securityagent",
    "strongbox",
];

/// What most likely makes `holder` let go of the keys.
pub fn remedy_for(holder: Option<&str>) -> KeyLockRemedy {
    let Some(holder) = holder else {
        return KeyLockRemedy::LockScreen;
    };
    match holder {
        "loginwindow" | GONE_HOLDER => KeyLockRemedy::LockScreen,
        "Terminal" => KeyLockRemedy::TerminalMenu,
        "iTerm2" => KeyLockRemedy::ItermMenu,
        _ => {
            let name = holder.to_lowercase();
            if PASSWORD_MANAGERS
                .iter()
                .any(|manager| name.starts_with(manager))
            {
                KeyLockRemedy::PasswordManager
            } else {
                KeyLockRemedy::TextField
            }
        }
    }
}

impl KeyLock {
    /// The lock as the shortcuts of `values` and the application's
    /// `bindings` feel it: `stopped` are the binding ids that don't get
    /// through.
    pub fn of(
        values: &ProfileValues,
        bindings: &HashMap<String, ShortcutBinding>,
        stopped: &[String],
        holder: Option<&str>,
    ) -> Self {
        let remedy = remedy_for(holder);
        let mut lock = Self {
            // "Click a text field in the login window" helps no one.
            holder: holder
                .filter(|_| remedy != KeyLockRemedy::LockScreen)
                .map(str::to_string),
            remedy,
            ends: Vec::new(),
            holds: Vec::new(),
            others: Vec::new(),
            end_with: values
                .start_keys
                .iter()
                .filter(|key| !key.shortcut.trim().is_empty())
                .find(|key| !stopped.contains(&start_binding_id(&key.id)))
                .map(|key| key.shortcut.clone()),
        };
        let combination = |keys: &[EndKey], id: &str| {
            keys.iter()
                .find(|key| key.id == id)
                .map(|key| key.shortcut.clone())
        };
        for id in stopped {
            if let Some(end) = end_id_of(id) {
                lock.ends.extend(combination(&values.end_keys, end));
            } else if let Some(hold) = hold_id_of(id) {
                lock.holds.extend(combination(&values.hold_keys, hold));
            } else if let Some(start) = start_id_of(id) {
                let start = values.start_keys.iter().find(|key| key.id == start);
                lock.others.extend(start.map(|key| key.shortcut.clone()));
            } else if let Some(binding) = bindings.get(id) {
                lock.others.push(binding.current_binding.clone());
            }
        }
        lock
    }

    /// The lock, where it stops an end or a hold shortcut.
    pub fn felt(self) -> Option<Self> {
        (!self.ends.is_empty() || !self.holds.is_empty()).then_some(self)
    }
}

/// Whether a press of `binding_id` during a recording ends it although no end
/// shortcut has its combination: it is a start shortcut's, and an end
/// shortcut doesn't get through (question 389).
pub fn way_out(uncovered: &[String], binding_id: &str) -> bool {
    start_id_of(binding_id).is_some() && uncovered.iter().any(|id| end_id_of(id).is_some())
}

/// Whether the hold shortcuts of the lock that holds the keys now were told.
#[derive(Debug, Default, Clone, Copy)]
enum HoldsTold {
    #[default]
    NotYet,
    /// They are, up to this moment.
    Until(Instant),
    Done,
}

/// What the Secure Input monitor said last.
#[derive(Debug, Default)]
struct Keys {
    held: bool,
    lock: Option<KeyLock>,
    recording: bool,
}

/// What the overlay says, and what it said before.
#[derive(Debug, Default)]
pub struct Teller {
    keys: Keys,
    elevated: bool,
    holds: HoldsTold,
    shown: Option<KeyLockHint>,
}

impl Teller {
    /// The lock as it is felt now, `held` or not, with a recording running
    /// or not. Like the other two, it returns what the overlay says from now
    /// on when that changed.
    pub fn keys(
        &mut self,
        held: bool,
        lock: Option<KeyLock>,
        recording: bool,
        now: Instant,
    ) -> Option<Option<KeyLockHint>> {
        self.keys = Keys {
            held,
            lock,
            recording,
        };
        self.again(now)
    }

    /// During a recording, the window in front took every key or not.
    pub fn elevated(&mut self, elevated: bool, now: Instant) -> Option<Option<KeyLockHint>> {
        self.elevated = elevated;
        self.again(now)
    }

    /// Time went by ([`HOLDS_SHOWN_FOR`]).
    pub fn again(&mut self, now: Instant) -> Option<Option<KeyLockHint>> {
        let hint = self.hint(now);
        if hint == self.shown {
            return None;
        }
        self.shown = hint.clone();
        Some(hint)
    }

    fn hint(&mut self, now: Instant) -> Option<KeyLockHint> {
        if self.elevated {
            return Some(KeyLockHint::Elevated);
        }
        if !self.keys.held {
            self.holds = HoldsTold::NotYet;
            return None;
        }
        if !self.keys.recording {
            if matches!(self.holds, HoldsTold::Until(_)) {
                self.holds = HoldsTold::Done;
            }
            return None;
        }
        let lock = self.keys.lock.clone()?;
        if !lock.ends.is_empty() {
            return Some(KeyLockHint::Ends(lock));
        }
        let until = match self.holds {
            HoldsTold::NotYet => now + HOLDS_SHOWN_FOR,
            HoldsTold::Until(until) => until,
            HoldsTold::Done => return None,
        };
        if now >= until {
            self.holds = HoldsTold::Done;
            return None;
        }
        self.holds = HoldsTold::Until(until);
        Some(KeyLockHint::Holds(lock))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::start_keys::StartKey;

    fn key(id: &str, shortcut: &str) -> EndKey {
        EndKey {
            id: id.to_string(),
            shortcut: shortcut.to_string(),
            ..Default::default()
        }
    }

    /// Start on Ctrl+Space, held too; Space holds and ends, Return ends.
    fn values() -> ProfileValues {
        let mut values = ProfileValues::from_settings(&crate::settings::get_default_settings());
        values.start_keys = vec![StartKey {
            id: "start".to_string(),
            shortcut: "ctrl+space".to_string(),
        }];
        values.hold_keys = vec![key("both", "ctrl+space"), key("space", "space")];
        values.end_keys = vec![key("space", "space"), key("return", "return")];
        values
    }

    fn ids(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    /// "Paste Last Transcript" on fn+V, which Carbon can't have.
    fn bindings() -> HashMap<String, ShortcutBinding> {
        let id = "paste_last_transcript".to_string();
        let binding = ShortcutBinding {
            id: id.clone(),
            name: String::new(),
            description: String::new(),
            default_binding: String::new(),
            current_binding: "fn+v".to_string(),
        };
        HashMap::from([(id, binding)])
    }

    fn lock_of(stopped: &[&str], holder: Option<&str>) -> KeyLock {
        KeyLock::of(&values(), &bindings(), &ids(stopped), holder)
    }

    fn lock(ends: &[&str], holds: &[&str]) -> KeyLock {
        KeyLock {
            holder: Some("Google Chrome".to_string()),
            remedy: KeyLockRemedy::TextField,
            ends: ids(ends),
            holds: ids(holds),
            others: Vec::new(),
            end_with: Some("ctrl+space".to_string()),
        }
    }

    #[test]
    fn each_holder_gets_the_step_that_lets_go() {
        use KeyLockRemedy::*;
        for (holder, remedy) in [
            (Some("Google Chrome"), TextField),
            (Some("Safari"), TextField),
            (Some("Terminal"), TerminalMenu),
            (Some("iTerm2"), ItermMenu),
            (Some("1Password"), PasswordManager),
            (Some("Bitwarden"), PasswordManager),
            (Some("loginwindow"), LockScreen),
            (Some(GONE_HOLDER), LockScreen),
            (None, LockScreen),
        ] {
            assert_eq!(remedy_for(holder), remedy, "{holder:?}");
        }
    }

    #[test]
    fn the_lock_names_the_combinations_that_do_not_get_through() {
        let stopped = [
            "hold_key:space",
            "end_key:return",
            "paste_last_transcript",
            "gone",
        ];
        assert_eq!(
            lock_of(&stopped, Some("Google Chrome")),
            KeyLock {
                others: ids(&["fn+v"]),
                ..lock(&["return"], &["space"])
            }
        );
    }

    #[test]
    fn a_holder_that_ended_is_not_named() {
        assert_eq!(lock_of(&[], Some(GONE_HOLDER)).holder, None);
        assert_eq!(lock_of(&[], Some("loginwindow")).holder, None);
    }

    #[test]
    fn only_a_lock_that_stops_an_end_or_a_hold_shortcut_is_felt() {
        assert_eq!(lock_of(&[], Some("Terminal")).felt(), None);
        let other = lock_of(&["paste_last_transcript"], Some("Terminal"));
        assert_eq!(other.felt(), None);
        for stopped in ["end_key:return", "hold_key:space"] {
            let lock = lock_of(&[stopped], Some("Terminal"));
            assert_eq!(lock.clone().felt(), Some(lock), "{stopped}");
        }
    }

    #[test]
    fn a_start_shortcut_that_does_not_get_through_is_not_offered_as_the_way_out() {
        let offered = lock_of(&["end_key:return"], None).end_with;
        assert_eq!(offered.as_deref(), Some("ctrl+space"));
        let stopped = lock_of(&["start_key:start", "end_key:return"], None);
        assert_eq!(stopped.end_with, None);
    }

    #[test]
    fn a_start_shortcut_is_the_way_out_only_while_an_end_shortcut_is_stopped() {
        let stopped = ids(&["end_key:return"]);
        assert!(way_out(&stopped, "start_key:start"));
        assert!(!way_out(&stopped, "hold_key:both"), "a start shortcut only");
        assert!(!way_out(&ids(&["hold_key:space"]), "start_key:start"));
        assert!(!way_out(&[], "start_key:start"));
    }

    #[test]
    fn a_stopped_end_shortcut_is_told_as_long_as_the_recording_runs() {
        let mut teller = Teller::default();
        let t0 = Instant::now();
        let stopped = lock(&["return"], &["space"]);
        assert_eq!(
            teller.keys(true, Some(stopped.clone()), true, t0),
            Some(Some(KeyLockHint::Ends(stopped.clone())))
        );
        let later = t0 + Duration::from_secs(60);
        assert_eq!(
            teller.keys(true, Some(stopped.clone()), true, later),
            None,
            "nothing new"
        );
        assert_eq!(teller.again(later), None, "it stays");
        assert_eq!(teller.keys(true, Some(stopped), false, later), Some(None));
    }

    #[test]
    fn stopped_hold_shortcuts_are_told_for_a_moment_once_per_lock() {
        let mut teller = Teller::default();
        let t0 = Instant::now();
        let stopped = lock(&[], &["space"]);
        let told = Some(Some(KeyLockHint::Holds(stopped.clone())));
        let keys = |teller: &mut Teller, recording: bool, at: Duration| {
            teller.keys(true, Some(stopped.clone()), recording, t0 + at)
        };
        assert_eq!(keys(&mut teller, false, Duration::ZERO), None, "idle");
        assert_eq!(keys(&mut teller, true, Duration::ZERO), told);
        // A second report of the same moment doesn't take it away.
        assert_eq!(keys(&mut teller, true, Duration::from_millis(2)), None);
        assert_eq!(teller.again(t0 + HOLDS_SHOWN_FOR), Some(None));
        assert_eq!(keys(&mut teller, true, HOLDS_SHOWN_FOR), None);
        // Nor does the next recording say it again.
        assert_eq!(keys(&mut teller, false, HOLDS_SHOWN_FOR), None);
        assert_eq!(keys(&mut teller, true, HOLDS_SHOWN_FOR), None);
        // The keys came free; the next lock is told again.
        assert_eq!(teller.keys(false, None, false, t0), None);
        assert_eq!(keys(&mut teller, true, HOLDS_SHOWN_FOR), told);
    }

    #[test]
    fn a_recording_that_ends_takes_the_hold_shortcuts_hint_along() {
        let mut teller = Teller::default();
        let t0 = Instant::now();
        let stopped = || Some(lock(&[], &["space"]));
        assert!(teller.keys(true, stopped(), true, t0).is_some());
        assert_eq!(teller.keys(true, stopped(), false, t0), Some(None));
        assert_eq!(teller.keys(true, stopped(), true, t0), None, "told");
    }

    #[test]
    fn a_window_that_takes_every_key_is_told_as_long_as_it_is_in_front() {
        let mut teller = Teller::default();
        let t0 = Instant::now();
        assert_eq!(teller.elevated(false, t0), None);
        assert_eq!(teller.elevated(true, t0), Some(Some(KeyLockHint::Elevated)));
        assert_eq!(teller.elevated(true, t0), None, "nothing new");
        assert_eq!(teller.elevated(false, t0), Some(None));
    }

    #[test]
    fn without_a_lock_nothing_is_told() {
        let mut teller = Teller::default();
        assert_eq!(teller.keys(false, None, true, Instant::now()), None);
        assert_eq!(teller.keys(true, None, true, Instant::now()), None);
    }
}
