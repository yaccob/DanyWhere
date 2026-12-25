//! The run of a workflow: an event at a moment, in a circle with keys
//! down, gives the exits taken, with their steps, and where it is then.
//! Pure: no clock, no window, no system. The caller hands in the moment of
//! each event and keeps the [`Position`] the run gives back; it carries out
//! the steps, and asks again with [`Event::Tick`] at [`next_due`].
//!
//! The hold time belongs to a press, not to a circle: an exit for the time
//! names the key it waits for, and counts from that key's press, whatever
//! circles came between (today's coordinator measures a press so). Before
//! an event, the run plays every hold time that passed by its moment, the
//! earliest first: a release that comes after the hold time, before
//! anybody said the time passed, is a long one. A hold time passes at the
//! very millisecond it reaches.
//!
//! A press is taken by the exit that names its combination; else, in a
//! recording, by the exit whose key it is with a held key's modifiers
//! added ([`super::registration`], as `instruction_keys::bindings_while_holding_on`
//! registers it); else by the exit for any other key. A release and a hold
//! time go by the main key ([`super::keys::same_key`]): the combination
//! whose main key goes up ends, whatever modifiers went up before (519 a).

use super::keys::{can_press, release_of, same_key, Up};
use super::model::{Action, Exit, On, Workflow, OTHER_KEY, REST};

/// What happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event<'a> {
    /// A combination went down, as the system reported it.
    Press(&'a str),
    /// A combination went up.
    Release(&'a str),
    /// A command came from outside ([`super::TOGGLE`],
    /// [`super::TOGGLE_POST_PROCESS`]).
    Command(&'a str),
    /// Only time passed (asked at [`next_due`]).
    Tick,
}

/// A key that is down, as the system reported it, since when, and whether
/// its hold time passed already: it passes once per press.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Held {
    pub keys: String,
    /// The key as the workflow names it: the key of the exit its press
    /// took (⇥ for ⌃⇥ pressed while ⌃Space holds the recording), else as
    /// the system reported it.
    pub named: String,
    pub since_ms: u64,
    pub passed: bool,
}

impl Held {
    /// `keys` down since `since_ms`, named as reported.
    pub fn new(keys: &str, since_ms: u64) -> Self {
        Self {
            keys: keys.trim().to_string(),
            named: keys.trim().to_string(),
            since_ms,
            passed: false,
        }
    }
}

/// Where a run is: the circle and the keys down.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub struct Position {
    pub circle: u32,
    pub held: Vec<Held>,
}

impl Position {
    /// Rest, no key down.
    pub fn rest() -> Self {
        Self {
            circle: REST,
            held: Vec::new(),
        }
    }

    fn down(&self) -> impl Iterator<Item = &str> {
        self.held.iter().map(|held| held.keys.as_str())
    }
}

/// What an event did.
#[derive(Debug, Clone, PartialEq)]
pub struct Ran<'w> {
    /// The exits taken, in their order: the hold times that passed, then
    /// the event's own. Their steps are carried out in this order.
    pub taken: Vec<&'w Exit>,
    /// An exit the event would take, but that has a step this version
    /// doesn't know: it isn't taken, and the app says so.
    pub refused: Option<&'w Exit>,
    /// Where the run is now.
    pub position: Position,
}

/// What `event` at `now_ms` does in `workflow` at `position`.
pub fn step<'w>(workflow: &'w Workflow, position: &Position, event: Event, now_ms: u64) -> Ran<'w> {
    let mut ran = Ran {
        taken: Vec::new(),
        refused: None,
        position: position.clone(),
    };
    // The hold times that passed by now, the earliest first.
    while let Some((exit, due)) = earliest_due(workflow, &ran.position) {
        if due > now_ms {
            break;
        }
        let keys = exit.keys.as_deref().unwrap_or_default();
        if let Some(held) = ran
            .position
            .held
            .iter_mut()
            .find(|held| !held.passed && same_key(&held.keys, keys))
        {
            held.passed = true;
        }
        if !ran.take(exit) {
            break;
        }
    }
    if ran.refused.is_some() {
        return ran;
    }
    match event {
        Event::Press(keys) => {
            if !can_press(ran.position.down(), keys) {
                // The system's repeat of a key that is down.
                return ran;
            }
            let exit = press_exit(workflow, ran.position.circle, keys);
            let named = exit
                .and_then(|exit| exit.keys.as_deref())
                .filter(|named| *named != OTHER_KEY)
                .unwrap_or(keys);
            ran.position.held.push(Held {
                named: named.trim().to_string(),
                ..Held::new(keys, now_ms)
            });
            if let Some(exit) = exit {
                ran.take(exit);
            }
        }
        Event::Release(keys) => {
            let named = match release_of(ran.position.down(), keys) {
                Up::Held(index) => ran.position.held.remove(index).keys,
                Up::Modifiers => keys.trim().to_string(),
                Up::Nothing => return ran,
            };
            let exit = workflow.exits_from(ran.position.circle).find(|exit| {
                exit.on == On::Release
                    && exit
                        .keys
                        .as_deref()
                        .is_some_and(|keys| same_key(keys, &named))
            });
            if let Some(exit) = exit {
                ran.take(exit);
            }
        }
        Event::Command(name) => {
            let exit = workflow.exits_from(ran.position.circle).find(|exit| {
                exit.on == On::Command && exit.keys.as_deref().map(str::trim) == Some(name.trim())
            });
            if let Some(exit) = exit {
                ran.take(exit);
            }
        }
        Event::Tick => {}
    }
    ran
}

impl<'w> Ran<'w> {
    /// Takes `exit`, unless it has a step this version doesn't know.
    fn take(&mut self, exit: &'w Exit) -> bool {
        if exit
            .steps
            .iter()
            .any(|step| matches!(step.action, Action::Unknown(_)))
        {
            self.refused = Some(exit);
            return false;
        }
        self.taken.push(exit);
        self.position.circle = exit.to;
        true
    }
}

/// The exit of `circle` a press of `keys` takes.
fn press_exit<'w>(workflow: &'w Workflow, circle: u32, keys: &str) -> Option<&'w Exit> {
    let presses = || {
        workflow
            .exits_from(circle)
            .filter(|exit| exit.on == On::Press)
    };
    let named = |exit: &&Exit| {
        exit.keys
            .as_deref()
            .is_some_and(|named| named != OTHER_KEY && crate::key_sides::same_press(named, keys))
    };
    presses()
        .find(named)
        .or_else(|| {
            (circle != REST)
                .then(|| super::registration::with_held_modifiers(workflow, circle, keys))
                .flatten()
        })
        .or_else(|| presses().find(|exit| exit.keys.as_deref() == Some(OTHER_KEY)))
}

/// The exit for the time in `position`'s circle whose key is down, and
/// when its hold time passes; the earliest if there are several.
fn earliest_due<'w>(workflow: &'w Workflow, position: &Position) -> Option<(&'w Exit, u64)> {
    workflow
        .exits_from(position.circle)
        .filter(|exit| exit.on == On::Time)
        .filter_map(|exit| {
            let keys = exit.keys.as_deref()?;
            let held = position
                .held
                .iter()
                .find(|held| !held.passed && same_key(&held.keys, keys))?;
            Some((exit, held.since_ms + workflow.hold_ms_of(exit)))
        })
        .min_by_key(|(_, due)| *due)
}

/// When the next hold time in `position` passes, if one runs: ask again
/// with [`Event::Tick`] then.
pub fn next_due(workflow: &Workflow, position: &Position) -> Option<u64> {
    earliest_due(workflow, position).map(|(_, due)| due)
}

/// Lets the hold times that passed already, and that the circle `position` is
/// in waits for, pass anew with the next event; whether there is one.
pub fn wait_again(workflow: &Workflow, position: &mut Position) -> bool {
    let mut again = false;
    for held in position.held.iter_mut().filter(|held| held.passed) {
        let mut exits = workflow.exits_from(position.circle);
        if exits.any(|exit| {
            let named = exit.keys.as_deref();
            exit.on == On::Time && named.is_some_and(|keys| same_key(keys, &held.named))
        }) {
            held.passed = false;
            again = true;
        }
    }
    again
}

/// Whether an exit of `workflow` names a combination on the main key of
/// `keys`: whether the system reports that key to its run at all.
pub fn names_key(workflow: &Workflow, keys: &str) -> bool {
    workflow.exits.iter().any(|exit| {
        exit.keys
            .as_deref()
            .is_some_and(|named| named != OTHER_KEY && same_key(named, keys))
    })
}

/// A press of `keys` reported while another combination on its main key is
/// down by `position`: that key went up first, where the run didn't hear
/// it (its release came while nothing registered it). Forgets it, so the
/// press is a press and not a repeat. A press of the very combination down
/// stays a repeat, unless the caller knows it is a new press (`fresh`: an
/// end or instruction shortcut, whose repeats the system doesn't report).
pub fn forget_unheard_release(position: &mut Position, keys: &str, fresh: bool) {
    position.held.retain(|held| {
        !same_key(&held.keys, keys)
            || (!fresh && crate::key_sides::identical_press(&held.keys, keys))
    });
}

/// `keys` went down (`pressed`) or up at `now_ms` where the run takes no
/// exit for them (the coordinator decides outside the workflow while a
/// dictation is processed): only the keys down change, the circle stays.
/// So the run knows, once the coordinator is idle again, that a key let go
/// of meanwhile is up, and its next press is a press, not a repeat; a press
/// of a key still down stays its repeat.
pub fn note_edge(position: &mut Position, keys: &str, pressed: bool, now_ms: u64) {
    if pressed {
        forget_unheard_release(position, keys, false);
        if can_press(position.down(), keys) {
            position.held.push(Held::new(keys, now_ms));
        }
    } else {
        let_go(position, keys);
    }
}

/// The key of `position` that goes up with `keys`, taken out of the keys
/// down; the circle stays.
pub fn let_go(position: &mut Position, keys: &str) -> Option<Held> {
    match release_of(position.down(), keys) {
        Up::Held(index) => Some(position.held.remove(index)),
        Up::Modifiers | Up::Nothing => None,
    }
}
