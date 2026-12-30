//! Whether a key ends a running recording with its text from where it stands
//! ([`WaysOut::by_a_key`]). Where none does, the overlay and the tray's menu
//! offer "Insert", asked for by the coordinator
//! (`transcription_coordinator::insert_offer`): nothing is lost (user,
//! 2026-12-27). Which boxes don't run the picture says ([`super::runnable`]).
//!
//! What counts as a way out: a box whose steps end the recording with its
//! text ([`decide`](super::decide), a stop), reached by any row of presses,
//! releases and hold times. Only presses that come to DanyWhere on the
//! system count (`registration::heard`), which on Linux are the keys of rest
//! alone. "Any other key" counts for none: only a recording that doesn't show
//! hears one. A command from outside is no key's way; but where no key at all is
//! heard on the computer, the commands are how it is used, and then they count
//! as the keys do.

use std::collections::{HashSet, VecDeque};

use super::decide::{of_exit_in, Decision};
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
        Self {
            made: &kept.made,
            idle: &kept.idle,
            heard: &kept.heard,
            commands: !keys_heard || kept.heard.is_empty(),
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
