//! The circles in which a recording runs that no key ends with its text.
//! A person may take every box away that does (user, 2026-12-27), and the
//! workflow runs as it is drawn; but nothing is lost: the picture says so at
//! each such circle ([`warned`]), and while a recording stands in one the
//! overlay and the tray's menu offer "Insert" ([`WaysOut::by_a_key`], asked by
//! the coordinator, `transcription_coordinator::insert_offer`).
//!
//! What counts as a way out: a box whose steps end the recording with its
//! text ([`decide`](super::decide), a stop), reached by any row of presses,
//! releases and hold times. Only presses that come to DanyWhere on the
//! system count (`registration::heard`), which on Linux are the keys of rest
//! alone. "Any other key" counts for none: only a recording that doesn't show
//! hears one. A command from outside is named beside the warning
//! ([`CircleWithoutEnd::commands`]) and is no key's way; but where no key at
//! all is heard on the computer, the commands are how it is used, and then
//! they count as the keys do.

use std::collections::{BTreeSet, HashSet, VecDeque};

use serde::Serialize;
use specta::Type;

use super::checks::{phases_of, Phase};
use super::decide::{of_exit_in, Decision};
use super::diagram::{WorkflowDiagram, WorkflowMoves};
use super::from_lists::Made;
use super::kept::Kept;
use super::keys::same_key;
use super::model::{Exit, On, OTHER_KEY};
use super::run::{next_due_with, step_with, Event, Exits, Position};

/// At most this many keys down and this many moments looked at: a person has
/// ten fingers, and a workflow a page made is far smaller. Past it no way
/// counts as found, so that the text is offered.
const MOST_HELD: usize = 6;
const MOST_LOOKED_AT: usize = 20_000;

/// A circle of the drawing in which a recording runs that no key ends with
/// its text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct CircleWithoutEnd {
    /// The index of the state in the drawing.
    pub state: u32,
    /// The commands from outside that end it there with its text, by their
    /// names in the workflow; none where none does.
    pub commands: Vec<String>,
}

/// The exits of a workflow that lead a recording on, as they come to
/// DanyWhere.
pub(crate) struct WaysOut<'a> {
    made: &'a Made,
    idle: &'a HashSet<u32>,
    /// The exits whose press is heard.
    heard: &'a HashSet<String>,
    /// The commands count as keys do: no key is heard at all.
    commands: bool,
}

impl<'a> WaysOut<'a> {
    /// Those of `kept`; `keys_heard`: whether any key comes to DanyWhere on
    /// this computer, whatever the registration of one key says
    /// (`view::WorkflowKeysUnheard`).
    pub(crate) fn of(kept: &'a Kept, keys_heard: bool) -> Self {
        Self::with(&kept.made, &kept.idle, &kept.heard, keys_heard)
    }

    fn with(
        made: &'a Made,
        idle: &'a HashSet<u32>,
        heard: &'a HashSet<String>,
        keys_heard: bool,
    ) -> Self {
        Self {
            made,
            idle,
            heard,
            commands: !keys_heard || heard.is_empty(),
        }
    }

    /// Whether `exit` can be taken by what comes to DanyWhere here.
    fn comes(&self, exit: &Exit) -> bool {
        match exit.on {
            On::Press => {
                !self.commands
                    && exit.keys.as_deref() != Some(OTHER_KEY)
                    && self.heard.contains(&exit.id)
            }
            On::Release | On::Time => true,
            On::Command => self.commands,
            On::Unknown(_) => false,
        }
    }

    /// Whether `exit` ends the recording with its text.
    fn ends(&self, exit: &Exit) -> bool {
        of_exit_in(self.made, exit, &|circle| self.idle.contains(&circle)).is_ok_and(|does| {
            does.iter()
                .any(|decision| matches!(decision, Decision::Stop(_)))
        })
    }

    /// Whether some press in some circle of a recording ends it: what is
    /// known where the circle isn't.
    pub(crate) fn anywhere(&self) -> bool {
        let mut exits = self.made.workflow.exits.iter();
        exits.any(|exit| {
            matches!(exit.on, On::Press | On::Command)
                && !self.idle.contains(&exit.from)
                && self.comes(exit)
                && self.ends(exit)
        })
    }

    /// Whether a recording at `position` can be ended with its text from
    /// there: played by the run itself, every heard press of the circle,
    /// every release and every hold time, until one does.
    pub(crate) fn by_a_key(&self, position: &Position, now_ms: u64) -> bool {
        let workflow = &self.made.workflow;
        let waits = |keys: &str| {
            workflow.exits.iter().any(|exit| {
                matches!(exit.on, On::Release | On::Time)
                    && exit
                        .keys
                        .as_deref()
                        .is_some_and(|named| same_key(named, keys))
            })
        };
        let known = |position: &Position| {
            let held = position.held.iter();
            let held: Vec<(String, bool)> =
                held.map(|key| (key.keys.clone(), key.passed)).collect();
            (position.circle, held)
        };
        let mut exits = Exits::of(workflow);
        let mut seen = HashSet::from([known(position)]);
        let mut open = VecDeque::from([(position.clone(), now_ms)]);
        while let Some((at, now)) = open.pop_front() {
            let due = next_due_with(&mut exits, &at);
            let mut events: Vec<(Event, u64)> = Vec::new();
            for exit in workflow
                .exits_from(at.circle)
                .filter(|exit| self.comes(exit))
            {
                let keys = exit.keys.as_deref().unwrap_or_default();
                match exit.on {
                    On::Press if at.held.len() < MOST_HELD => {
                        events.push((Event::Press(keys), now));
                    }
                    On::Release => events.push((Event::Release(keys), now)),
                    On::Command => events.push((Event::Command(keys), now)),
                    _ => {}
                }
            }
            let held = at.held.iter();
            events.extend(held.map(|held| (Event::Release(&held.keys), now)));
            events.extend(due.map(|due| (Event::Tick, due.max(now))));
            for (event, now) in events {
                let ran = step_with(&mut exits, &at, event, now);
                if ran.refused.is_some() {
                    continue;
                }
                if ran.taken.iter().any(|exit| self.ends(exit)) {
                    return true;
                }
                let mut next = ran.position;
                // Dropped, or never one: no way on from there.
                if self.idle.contains(&next.circle) {
                    continue;
                }
                // A key nothing waits for may go up at any moment.
                next.held.retain(|held| waits(&held.keys));
                if seen.len() < MOST_LOOKED_AT && seen.insert(known(&next)) {
                    open.push_back((next, now));
                }
            }
        }
        false
    }
}

/// The states of `diagram`, the drawing of `made`, in which a recording runs
/// that no key ends with its text here: by the drawn ways that happen
/// (`never` those that don't, `unreached` the states nothing comes to,
/// `diagram::unreached`). With `heard` and `keys_heard` as for
/// [`WaysOut::of`].
pub(super) fn warned(
    made: &Made,
    diagram: &WorkflowDiagram,
    heard: &HashSet<String>,
    keys_heard: bool,
    unreached: &[u32],
) -> Vec<CircleWithoutEnd> {
    let idle = super::without_recording(&made.workflow);
    let ways = WaysOut::with(made, &idle, heard, keys_heard);
    let phases = phases_of(&made.workflow);
    let exit_of = |id: &str| made.workflow.exits.iter().find(|exit| exit.id == id);
    let commands_of = |circle: u32| -> Vec<String> {
        let exits = made.workflow.exits_from(circle);
        exits
            .filter(|exit| exit.on == On::Command && ways.ends(exit))
            .filter_map(|exit| exit.keys.as_deref().map(|name| name.trim().to_string()))
            .collect()
    };
    // Backwards from the drawn ways that end it with its text.
    let mut found: BTreeSet<u32> = BTreeSet::new();
    let mut into: Vec<Vec<u32>> = vec![Vec::new(); diagram.states.len()];
    for way in &diagram.transitions {
        let exit = way.exit.as_deref().and_then(exit_of);
        if way.on == WorkflowMoves::Press && !exit.is_some_and(|exit| ways.comes(exit)) {
            continue;
        }
        if exit.is_some_and(|exit| ways.ends(exit)) {
            found.insert(way.from);
        } else if let Some(to) = way.to {
            let circle = diagram.states[to as usize].circle;
            if !idle.contains(&circle) {
                into[to as usize].push(way.from);
            }
        }
    }
    if ways.commands {
        let states = diagram.states.iter().zip(0u32..);
        found.extend(
            states
                .filter(|(state, _)| !commands_of(state.circle).is_empty())
                .map(|(_, index)| index),
        );
    }
    let mut open: Vec<u32> = found.iter().copied().collect();
    while let Some(at) = open.pop() {
        for &from in &into[at as usize] {
            if found.insert(from) {
                open.push(from);
            }
        }
    }
    let states = diagram.states.iter().zip(0u32..);
    states
        .filter(|(state, index)| {
            phases
                .get(&state.circle)
                .is_some_and(|phase| *phase != Phase::Idle)
                && !found.contains(index)
                && !unreached.contains(index)
        })
        .map(|(state, index)| CircleWithoutEnd {
            state: index,
            commands: commands_of(state.circle),
        })
        .collect()
}
