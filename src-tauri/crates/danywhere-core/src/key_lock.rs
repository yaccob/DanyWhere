//! DanyWhere: keys that don't reach DanyWhere because another app holds them
//! (user, 2026-12-15, questions 388 to 391; sidecar note
//! `2026-12-15_1350_auftrag-gesperrte-tasten-deutlich-sagen`): what to say,
//! when to say it, and which press ends the recording all the same.
//!
//! macOS Secure Input silences handy-keys. Its fallback registers the
//! shortcuts through the system's (`secure_input`), which leaves out what
//! Carbon can't have: a hold shortcut without Ctrl, Alt or Cmd, one with fn,
//! one another app took, and a letter without Ctrl or Cmd, which macOS keeps
//! to the password field (`key_combo::rules::heard_under_secure_input`). An end
//! shortcut left out would leave only a cancel, so a press of a start
//! shortcut then ends the recording, inserting only ([`way_out`],
//! `end_keys::EndChoice::InsertOnly`). Which shortcuts there are, and on
//! which keys, says the workflow that runs, as the fallback
//! registers it ([`KeyLock::of`]): one a person took away on the page
//! "Workflow" is never named, nor offered as the way out.
//!
//! The overlay says so only where it concerns the user ([`Told::next`]):
//! while an end shortcut of the running recording doesn't get through, and
//! once per lock when hold shortcuts don't. Which app holds the keys is a
//! guess of macOS's, so every text says "probably".
//!
//! On Windows a window that runs as administrator takes every key from
//! DanyWhere, which doesn't: the overlay says that too, with the same button
//! ([`KeyLockHint::Elevated`]). No shortcut ends the recording there.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::end_keys::end_id_of;
use crate::instruction_keys::instruction_id_of;
use crate::key_sides::{identical_press, same_press};
use crate::settings::ShortcutBinding;
use crate::start_keys::{hold_id_of, start_id_of};
use crate::workflow::decide::{is_exit_binding, is_state_binding, is_switch_binding};
use crate::workflow::{Kept, On, Origin, REST};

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
    /// The lock as the shortcuts feel it: `wanted` are those the fallback
    /// registers, during a recording and while none runs, by their ids,
    /// `starts` the start and hold shortcuts at rest in their order
    /// (`workflow::registration::starts_of`), `ending` those of them whose
    /// key ends a recording too ([`starts_that_end`]), and `stopped` the ids
    /// that don't get through.
    pub fn of(
        wanted: &BTreeMap<String, ShortcutBinding>,
        starts: &[ShortcutBinding],
        ending: &[String],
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
            end_with: starts
                .iter()
                .filter(|start| is_start(&start.id))
                .find(|start| !stopped.contains(&start.id))
                .map(|start| start.current_binding.clone()),
        };
        for id in stopped {
            let Some(keys) = wanted.get(id).map(|one| one.current_binding.clone()) else {
                continue;
            };
            if ends(ending, id) {
                lock.ends.push(keys);
            } else if hold_id_of(id).is_some() {
                lock.holds.push(keys);
            } else if instruction_id_of(id).is_none() {
                lock.others.push(keys);
            }
        }
        // A key that starts and ends is named once, as the end it is.
        lock.others.retain(|keys| !lock.ends.contains(keys));
        lock
    }

    /// The lock, where it stops an end or a hold shortcut.
    pub fn felt(self) -> Option<Self> {
        (!self.ends.is_empty() || !self.holds.is_empty()).then_some(self)
    }
}

/// Whether `binding_id` is a start shortcut's: one of the lists, or a start a
/// person added; not a key that only leads to another circle.
fn is_start(binding_id: &str) -> bool {
    start_id_of(binding_id).is_some()
        || is_exit_binding(binding_id) && !is_switch_binding(binding_id)
}

/// The start shortcuts among `wanted`, what the fallback registers during a
/// recording, and the keys that lead to another circle, by their ids, whose
/// key ends one in the workflow `kept` too
/// while nothing else has it then (F9 starts and ends): where such a one
/// doesn't get through, its recording has lost its end.
pub fn starts_that_end(wanted: &BTreeMap<String, ShortcutBinding>, kept: &Kept) -> Vec<String> {
    if !kept.runs {
        return Vec::new();
    }
    let made = &kept.made;
    let ends_one = |keys: &str| {
        made.workflow.exits.iter().any(|exit| {
            exit.from != REST
                && exit.on == On::Press
                && exit
                    .keys
                    .as_deref()
                    .is_some_and(|other| identical_press(other, keys))
                && matches!(made.origins.get(&exit.id), Some(Origin::Ends(_)))
        })
    };
    let alone = |start: &ShortcutBinding| {
        !wanted.values().any(|other| {
            other.id != start.id && same_press(&other.current_binding, &start.current_binding)
        })
    };
    wanted
        .values()
        .filter(|one| is_start(&one.id) || is_switch_binding(&one.id))
        .filter(|one| ends_one(&one.current_binding) && alone(one))
        .map(|one| one.id.clone())
        .collect()
}

/// Whether the key `binding`, registered for the recordings of the workflow
/// `kept`, means nothing in the one that runs, begun in `circle`: no box of
/// a recording begun there or at rest waits for it, only one of a recording
/// begun in another circle. A start or hold shortcut at rest never is.
pub fn only_in_another_recording(kept: &Kept, circle: u32, binding: &ShortcutBinding) -> bool {
    let of_a_recording = is_state_binding(&binding.id) || end_id_of(&binding.id).is_some();
    if !kept.runs || !of_a_recording {
        return false;
    }
    let workflow = &kept.made.workflow;
    // A command from outside may begin one as at rest from any circle.
    let mut reached = vec![circle, REST];
    let mut next = 0;
    while let Some(from) = reached.get(next).copied() {
        next += 1;
        for exit in workflow.exits_from(from) {
            if !kept.idle.contains(&exit.to) && !reached.contains(&exit.to) {
                reached.push(exit.to);
            }
        }
    }
    let mut waiting = workflow
        .exits
        .iter()
        .filter(|exit| !kept.idle.contains(&exit.from) && exit.on == On::Press)
        .filter(|exit| {
            exit.keys
                .as_deref()
                .is_some_and(|keys| same_press(keys, &binding.current_binding))
        })
        .peekable();
    waiting.peek().is_some() && waiting.all(|exit| !reached.contains(&exit.from))
}

/// Whether the shortcut `id` ends a recording: an end shortcut, or one of
/// `ending` ([`starts_that_end`]).
fn ends(ending: &[String], id: &String) -> bool {
    end_id_of(id).is_some() || ending.contains(id)
}

/// Whether a press of `binding_id` during a recording ends it although no end
/// shortcut has its combination: it is a start shortcut's ([`KeyLock::of`]
/// offers the first), and one that ends a recording doesn't get through
/// (question 389): an end shortcut or one of `ending`
/// ([`starts_that_end`]).
pub fn way_out(uncovered: &[String], ending: &[String], binding_id: &str) -> bool {
    is_start(binding_id) && uncovered.iter().any(|id| ends(ending, id))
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
    use std::collections::HashMap;

    use super::*;
    use crate::end_keys::EndKey;
    use crate::profiles::ProfileValues;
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
        lock_in(&values(), stopped, holder)
    }

    /// The lock as the shortcuts of `values` and [`bindings`] feel it, on
    /// macOS with handy-keys and the fallback's Tauri shortcuts.
    fn lock_in(values: &ProfileValues, stopped: &[&str], holder: Option<&str>) -> KeyLock {
        use crate::append_text::KeyPlatform::Macos;
        use crate::settings::KeyboardImplementation::Tauri;
        let kept = crate::workflow::make(values, 300, Macos, Tauri);
        let mut settings = crate::settings::get_default_settings();
        values.apply_to(&mut settings);
        settings.bindings = bindings();
        let starts = crate::workflow::registration::starts_of(values, &kept);
        let mut starting: Vec<ShortcutBinding> = bindings().into_values().collect();
        starting.extend(crate::start_keys::bindings_to_register(
            &values.start_keys,
            &values.hold_keys,
        ));
        let wanted = crate::workflow::registration::registered_now(
            starting,
            &settings,
            true,
            crate::workflow::REST,
            Macos,
            Tauri,
            &kept,
        );
        let ending = starts_that_end(&wanted, &kept);
        KeyLock::of(&wanted, &starts, &ending, &ids(stopped), holder)
    }

    /// The starts that end a recording too with the keys of `values`.
    fn ending(values: &ProfileValues) -> Vec<String> {
        use crate::append_text::KeyPlatform::Macos;
        use crate::settings::KeyboardImplementation::Tauri;
        let kept = crate::workflow::make(values, 300, Macos, Tauri);
        let mut settings = crate::settings::get_default_settings();
        values.apply_to(&mut settings);
        let starting =
            crate::start_keys::bindings_to_register(&values.start_keys, &values.hold_keys);
        let wanted = crate::workflow::registration::registered_now(
            starting, &settings, true, REST, Macos, Tauri, &kept,
        );
        starts_that_end(&wanted, &kept)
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

    /// [`values`] with a second start shortcut on ⌥D, their workflow
    /// changed on the page: the box of the first start shortcut taken away
    /// at rest, Return's end moved to F9, and a start box added on ⌃F11,
    /// whose binding is the second value.
    fn changed() -> (ProfileValues, String) {
        changed_with("ctrl+f11")
    }

    /// [`changed`] with the start box added on `added`.
    fn changed_with(added_keys: &str) -> (ProfileValues, String) {
        use crate::append_text::KeyPlatform::Macos;
        use crate::workflow::edit::{Edit, Target};
        use crate::workflow::{stored, Action, On, Step, REST};
        let mut settings = crate::settings::get_default_settings();
        settings.keyboard_implementation = crate::settings::KeyboardImplementation::HandyKeys;
        let mut values = values();
        values.start_keys.push(StartKey {
            id: "second".to_string(),
            shortcut: "ctrl+alt+d".to_string(),
        });
        // The hold shortcut on the same keys would keep them registered.
        values.hold_keys.remove(0);
        values.workflow = None;
        values.apply_to(&mut settings);
        settings.default_values = Some(values);
        settings.profiles.clear();
        crate::profiles::ensure_profiles(&mut settings);
        stored::settle(&mut settings, Macos, None);
        let exits = {
            let stored = settings.workflow.as_ref().unwrap();
            crate::workflow::Workflow::from_json(stored).unwrap().exits
        };
        let on = |keys: &str| {
            let named = |exit: &&crate::workflow::Exit| exit.keys.as_deref() == Some(keys);
            let pressed = exits.iter().filter(|exit| exit.on == On::Press);
            pressed.filter(named).cloned().collect::<Vec<_>>()
        };
        let first = on("ctrl+space").into_iter().find(|exit| exit.from == REST);
        let ends = on("return");
        let mut edits = vec![Edit::RemoveExit {
            exit: first.unwrap().id,
        }];
        edits.extend(ends.iter().map(|exit| Edit::SetEvent {
            exit: exit.id.clone(),
            on: On::Press,
            keys: Some("f9".to_string()),
        }));
        let end = ends.iter().find(|exit| exit.to == REST).unwrap();
        let add =
            |from: Target, to: Target, steps: Vec<Step>, like: Option<&String>| Edit::AddExit {
                from,
                on: On::Press,
                keys: Some(added_keys.to_string()),
                ms: None,
                to,
                steps,
                like: like.cloned(),
            };
        let start = vec![Step::of(Action::StartRecording)];
        edits.push(add(Target::Circle(REST), Target::New(1), start, None));
        edits.push(add(
            Target::New(1),
            Target::Circle(REST),
            end.steps.clone(),
            Some(&end.id),
        ));
        let edit = Edit::Several { edits };
        stored::edit_layer(&mut settings, "default", &edit, Macos).expect("the changes");
        stored::settle(&mut settings, Macos, None);
        let values = settings.default_values.unwrap();
        let workflow = crate::workflow::Workflow::from_json(values.workflow.as_ref().unwrap());
        let added = workflow
            .unwrap()
            .exits
            .into_iter()
            .find(|exit| exit.from == REST && exit.keys.as_deref() == Some(added_keys));
        let binding = crate::workflow::decide::binding_of_exit(&added.unwrap().id);
        (values, binding)
    }

    #[test]
    fn a_start_shortcut_taken_away_in_the_workflow_is_never_the_way_out() {
        let (values, added) = changed();
        let lock = lock_in(&values, &["end_key:return"], None);
        assert_eq!(
            lock.end_with.as_deref(),
            Some("ctrl+alt+d"),
            "the next start"
        );
        // That one stopped too: the box the person added, which ends then.
        let stopped = ["end_key:return", "start_key:second"];
        let lock = lock_in(&values, &stopped, None);
        assert_eq!(lock.end_with.as_deref(), Some("ctrl+f11"));
        assert!(way_out(&ids(&stopped), &ending(&values), &added));
        assert!(!way_out(&[], &ending(&values), &added));
        // All stopped: none, and not the one taken away.
        let stopped = ["end_key:return", "start_key:second", added.as_str()];
        assert_eq!(lock_in(&values, &stopped, None).end_with, None);
    }

    /// F10 starts a recording and ends it, by boxes a person added: the
    /// system's shortcuts don't take it at rest, but its end is a key of its
    /// own during the recording. Where that one doesn't get through either,
    /// it is told, and another start ends the recording.
    #[test]
    fn a_start_box_that_ends_its_recording_too_ends_it_by_a_key_of_its_own() {
        let (values, added) = changed_with("f10");
        assert_eq!(ending(&values), Vec::<String>::new());
        let lock = lock_in(&values, &["hold_key:space", &added], None);
        assert_eq!(lock.ends, Vec::<String>::new());
        assert_eq!(lock.others, ids(&["f10"]));
        let its_end = "end_key:return#box:w2";
        let lock = lock_in(&values, &["hold_key:space", &added, its_end], None);
        assert_eq!(lock.ends, ids(&["f10"]));
        assert_eq!(lock.end_with.as_deref(), Some("ctrl+alt+d"));
        assert!(way_out(&ids(&[its_end]), &[], "start_key:second"));
        assert!(!way_out(&ids(&["hold_key:space"]), &[], "start_key:second"));
    }

    /// An end shortcut of the lists on a start shortcut's key comes through
    /// during a recording by itself.
    #[test]
    fn a_start_shortcut_whose_key_an_end_shortcut_has_during_a_recording_ends_nothing_itself() {
        let mut values = values();
        values.start_keys.push(StartKey {
            id: "single".to_string(),
            shortcut: "f10".to_string(),
        });
        values.end_keys.push(key("single", "f10"));
        assert!(!ending(&values).contains(&"start_key:single".to_string()));
        let lock = lock_in(&values, &["start_key:single"], None);
        assert_eq!(lock.ends, Vec::<String>::new());
        assert_eq!(lock.others, ids(&["f10"]));
    }

    #[test]
    fn the_lock_names_the_keys_the_changed_workflow_gives_its_ends() {
        let (values, added) = changed();
        let lock = lock_in(&values, &["end_key:return", "hold_key:space", &added], None);
        assert_eq!(lock.ends, ids(&["f9", "ctrl+f11"]), "the box ends too");
        assert_eq!(lock.holds, ids(&["space"]));
        assert_eq!(lock.others, Vec::<String>::new());
    }

    #[test]
    fn a_start_shortcut_is_the_way_out_only_while_an_end_shortcut_is_stopped() {
        let stopped = ids(&["end_key:return"]);
        assert!(way_out(&stopped, &[], "start_key:start"));
        assert!(
            !way_out(&stopped, &[], "hold_key:both"),
            "a start shortcut only"
        );
        assert!(!way_out(&ids(&["hold_key:space"]), &[], "start_key:start"));
        assert!(!way_out(&[], &[], "start_key:start"));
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
