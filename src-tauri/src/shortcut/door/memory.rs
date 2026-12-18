//! DanyWhere: handy-keys as the debug builds' door plays it (`super`):
//! registrations kept in memory only, presses only from the door. On macOS
//! the real manager needs Accessibility for its event tap, which a script
//! can't grant; with this one the app runs as with Accessibility (no
//! "Continue without Accessibility", so no shortcuts are released during a
//! locked recording) and the coordinator, the workflow and the hold time
//! get each key as handy-keys would hand it over.
//!
//! What it keeps of handy-keys (DanyWhere's fork, `tap_through.rs` and
//! `manager.rs`): a combination is registered once; a plain hotkey reports
//! its press and its release; a tap-through hotkey (a hold shortcut with a
//! keyboard key on macOS, `key_combo::registration`) reports `Pressed` at
//! its press, then once per press whichever comes first: its release before
//! the hold time (`Tapped`), or the hold time with the key still down
//! (`Held`, and `Released` at its release); while tap-through is paused
//! (a recording shows) its press is `Pressed` and `Held` at once. Reports
//! are made under one lock, so those of one press come in order. What it
//! leaves out: the keyboard itself (another key or a modifier changed
//! during a held-back press, which would make it a tap), the key handed on
//! to the application after a tap. The sluice of "Forward Typed Keys" is
//! played beside it (`super::sluice`).

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use danywhere_core::transcription_coordinator::TapThroughPhase;

/// What the keys report, as handy-keys' manager hands it on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Reported {
    /// A plain hotkey's press (`down`) or release.
    Plain {
        id: String,
        combination: String,
        down: bool,
    },
    /// A tap-through hotkey's phase.
    Tap {
        id: String,
        combination: String,
        phase: TapThroughPhase,
    },
}

/// Where the reports go; called under the keys' lock.
pub(crate) type Reporter = Arc<dyn Fn(Reported) + Send + Sync>;

struct Entry {
    combination: String,
    /// The hold time of a tap-through hotkey.
    hold: Option<Duration>,
}

/// A press of a tap-through hotkey under way.
struct Press {
    /// Which press it is, so that a deadline of an earlier one decides
    /// nothing.
    number: u64,
    held: bool,
}

#[derive(Default)]
struct State {
    entries: BTreeMap<String, Entry>,
    presses: BTreeMap<String, Press>,
    /// Plain hotkeys down now.
    down: BTreeMap<String, ()>,
    next_press: u64,
}

/// The keys in memory.
#[derive(Clone)]
pub(crate) struct Keys {
    state: Arc<Mutex<State>>,
    paused: Arc<AtomicBool>,
    report: Reporter,
}

impl Keys {
    pub(crate) fn new(report: Reporter) -> Self {
        Self {
            state: Arc::default(),
            paused: Arc::default(),
            report,
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut self.state.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Registers `combination` as `id`, a tap-through hotkey with `hold`.
    /// Refused where another id has the same combination, as handy-keys
    /// refuses it.
    pub(crate) fn register(
        &self,
        id: &str,
        combination: &str,
        hold: Option<Duration>,
    ) -> Result<(), String> {
        self.with(|state| {
            if let Some((other, _)) = state.entries.iter().find(|(other, entry)| {
                other.as_str() != id
                    && danywhere_core::key_sides::identical_press(&entry.combination, combination)
            }) {
                return Err(format!("{combination} is registered already (as {other})"));
            }
            state.entries.insert(
                id.to_string(),
                Entry {
                    combination: combination.to_string(),
                    hold,
                },
            );
            Ok(())
        })
    }

    /// Lets go of `id`; a press of it under way ends without a report, as
    /// handy-keys forgets an unregistered hotkey's press.
    pub(crate) fn unregister(&self, id: &str) {
        self.with(|state| {
            state.entries.remove(id);
            state.presses.remove(id);
            state.down.remove(id);
        });
    }

    /// While `paused`, a tap-through press is the hotkey's at once.
    pub(crate) fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::SeqCst);
    }

    /// The hold time of every tap-through hotkey is now `hold`.
    pub(crate) fn set_hold(&self, hold: Duration) {
        self.with(|state| {
            for entry in state.entries.values_mut() {
                if entry.hold.is_some() {
                    entry.hold = Some(hold);
                }
            }
        });
    }

    /// A press (`down`) or release of `id`; what was reported, in words.
    pub(crate) fn key(&self, id: &str, down: bool) -> Result<String, String> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = state
            .entries
            .get(id)
            .ok_or_else(|| format!("{id} isn't registered"))?;
        let combination = entry.combination.clone();
        let Some(hold) = entry.hold else {
            if down {
                state.down.insert(id.to_string(), ());
            } else if state.down.remove(id).is_none() {
                return Err(format!("{id} isn't down"));
            }
            (self.report)(Reported::Plain {
                id: id.to_string(),
                combination,
                down,
            });
            return Ok(if down { "pressed" } else { "released" }.into());
        };
        let tap = |phase| Reported::Tap {
            id: id.to_string(),
            combination: combination.clone(),
            phase,
        };
        if !down {
            let press = state
                .presses
                .remove(id)
                .ok_or_else(|| format!("{id} isn't down"))?;
            let phase = if press.held {
                TapThroughPhase::Released
            } else {
                TapThroughPhase::Tapped
            };
            (self.report)(tap(phase));
            return Ok(format!("{phase:?}").to_lowercase());
        }
        if state.presses.contains_key(id) {
            // A repeat: handy-keys holds it back with its press.
            return Ok("repeat".into());
        }
        state.next_press += 1;
        let number = state.next_press;
        let paused = self.paused.load(Ordering::SeqCst);
        state.presses.insert(
            id.to_string(),
            Press {
                number,
                held: paused,
            },
        );
        (self.report)(tap(TapThroughPhase::Pressed));
        if paused {
            (self.report)(tap(TapThroughPhase::Held));
            return Ok("pressed and held at once (tap-through paused)".into());
        }
        drop(state);
        // The deadline: the hold time with the key still down decides.
        let (keys, id) = (self.clone(), id.to_string());
        std::thread::Builder::new()
            .name("door-hold-time".into())
            .spawn(move || {
                std::thread::sleep(hold);
                keys.with(|state| {
                    let Some(press) = state.presses.get_mut(&id) else {
                        return;
                    };
                    if press.number != number || press.held {
                        return;
                    }
                    press.held = true;
                    let combination = state.entries.get(&id).map(|e| e.combination.clone());
                    if let Some(combination) = combination {
                        (keys.report)(Reported::Tap {
                            id: id.clone(),
                            combination,
                            phase: TapThroughPhase::Held,
                        });
                    }
                });
            })
            .map_err(|error| format!("no thread for the hold time: {error}"))?;
        Ok("pressed (held back until its hold time)".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use TapThroughPhase::{Held, Pressed, Released, Tapped};

    fn keys() -> (Keys, Arc<Mutex<Vec<Reported>>>) {
        let seen: Arc<Mutex<Vec<Reported>>> = Arc::default();
        let into = seen.clone();
        let keys = Keys::new(Arc::new(move |r| into.lock().unwrap().push(r)));
        (keys, seen)
    }

    fn phases(seen: &Arc<Mutex<Vec<Reported>>>) -> Vec<TapThroughPhase> {
        seen.lock()
            .unwrap()
            .iter()
            .filter_map(|r| match r {
                Reported::Tap { phase, .. } => Some(*phase),
                Reported::Plain { .. } => None,
            })
            .collect()
    }

    fn wait_for(seen: &Arc<Mutex<Vec<Reported>>>, count: usize) {
        let until = Instant::now() + Duration::from_secs(5);
        while seen.lock().unwrap().len() < count && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    const HOLD: Duration = Duration::from_millis(150);

    #[test]
    fn a_plain_hotkey_reports_its_press_and_its_release() {
        let (keys, seen) = keys();
        keys.register("start_key:start", "ctrl+space", None)
            .unwrap();
        keys.key("start_key:start", true).unwrap();
        keys.key("start_key:start", false).unwrap();
        assert_eq!(
            *seen.lock().unwrap(),
            [true, false].map(|down| Reported::Plain {
                id: "start_key:start".into(),
                combination: "ctrl+space".into(),
                down,
            })
        );
    }

    #[test]
    fn a_tap_through_press_released_before_its_hold_time_is_a_tap() {
        // A wide hold time: a busy machine may wake the test late.
        let hold = Duration::from_millis(1000);
        let (keys, seen) = keys();
        keys.register("hold_key:alone", "ctrl+alt+h", Some(hold))
            .unwrap();
        let pressed = Instant::now();
        keys.key("hold_key:alone", true).unwrap();
        std::thread::sleep(Duration::from_millis(50));
        keys.key("hold_key:alone", false).unwrap();
        let released_in_time = pressed.elapsed() < hold;
        // The deadline that passes later decides nothing.
        std::thread::sleep(hold + Duration::from_millis(300));
        if released_in_time {
            assert_eq!(phases(&seen), [Pressed, Tapped]);
        }
    }

    #[test]
    fn a_tap_through_press_held_past_its_hold_time_is_the_hotkeys() {
        let (keys, seen) = keys();
        keys.register("hold_key:alone", "ctrl+alt+h", Some(HOLD))
            .unwrap();
        let pressed = Instant::now();
        keys.key("hold_key:alone", true).unwrap();
        wait_for(&seen, 2);
        assert!(pressed.elapsed() >= HOLD);
        assert_eq!(phases(&seen), [Pressed, Held]);
        keys.key("hold_key:alone", false).unwrap();
        assert_eq!(phases(&seen), [Pressed, Held, Released]);
    }

    #[test]
    fn while_paused_a_tap_through_press_is_held_at_once() {
        let (keys, seen) = keys();
        keys.register("hold_key:alone", "ctrl+alt+h", Some(HOLD))
            .unwrap();
        keys.set_paused(true);
        keys.key("hold_key:alone", true).unwrap();
        assert_eq!(phases(&seen), [Pressed, Held]);
        keys.key("hold_key:alone", false).unwrap();
        std::thread::sleep(HOLD * 2);
        assert_eq!(phases(&seen), [Pressed, Held, Released]);
    }

    #[test]
    fn a_second_press_counts_from_its_own_start() {
        // Wide margins: the deadlines are threads that a busy machine may
        // wake late, never early.
        let hold = Duration::from_millis(600);
        let (keys, seen) = keys();
        keys.register("hold_key:alone", "ctrl+alt+h", Some(hold))
            .unwrap();
        keys.key("hold_key:alone", true).unwrap();
        keys.key("hold_key:alone", false).unwrap();
        std::thread::sleep(Duration::from_millis(400));
        // The first press's deadline passes while the second is down: it
        // mustn't make the second held before its own hold time.
        let second = Instant::now();
        keys.key("hold_key:alone", true).unwrap();
        std::thread::sleep(Duration::from_millis(300));
        keys.key("hold_key:alone", false).unwrap();
        if second.elapsed() < hold {
            assert_eq!(phases(&seen), [Pressed, Tapped, Pressed, Tapped]);
        }
    }

    #[test]
    fn a_new_hold_time_applies_to_the_next_press() {
        let (keys, seen) = keys();
        keys.register("hold_key:alone", "ctrl+alt+h", Some(HOLD * 20))
            .unwrap();
        keys.set_hold(HOLD);
        keys.key("hold_key:alone", true).unwrap();
        wait_for(&seen, 2);
        assert_eq!(phases(&seen), [Pressed, Held]);
    }

    #[test]
    fn a_combination_registers_once_and_goes_with_its_release() {
        let (keys, seen) = keys();
        keys.register("start_key:start", "ctrl+space", None)
            .unwrap();
        assert!(keys.register("hold_key:other", "space+ctrl", None).is_err());
        keys.unregister("start_key:start");
        assert!(keys.key("start_key:start", true).is_err());
        keys.register("hold_key:other", "ctrl+space", None).unwrap();
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn a_release_without_a_press_reports_nothing() {
        let (keys, seen) = keys();
        keys.register("start_key:start", "ctrl+space", None)
            .unwrap();
        keys.register("hold_key:alone", "ctrl+alt+h", Some(HOLD))
            .unwrap();
        assert!(keys.key("start_key:start", false).is_err());
        assert!(keys.key("hold_key:alone", false).is_err());
        assert!(seen.lock().unwrap().is_empty());
    }
}
