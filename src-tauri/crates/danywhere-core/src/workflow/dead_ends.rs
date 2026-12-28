//! The states of the drawing no key leads back to rest from, also over
//! others: the page warns at each of them.
//!
//! Whether rest is reached is `leads_to_rest`'s question ([`super::keys_at`])
//! and has its answer, the walk by the rules ([`Walk::reaching_by`]). Two
//! things are asked more closely here: only a way that comes to DanyWhere on
//! this computer counts, and each state of the drawing is asked for by
//! itself, a circle with the keys down in it.
//!
//! A command from outside is no key's way, as in [`super::without_end`]; nor
//! is a press that isn't registered here. But where no key at all is heard,
//! or nothing leads to a state here, the page says that already, and the
//! presses count.

use std::collections::HashSet;

use super::diagram::{WorkflowDiagram, WorkflowState};
use super::keys_at::without_way_to_rest;
use super::model::{Exit, On, Workflow, OTHER_KEY, REST};
use super::walk::{Walk, WalkState};

/// The states of `diagram`, the drawing of `workflow`, by their indices, no
/// way that counts leads to rest from. `heard`: the exits whose press comes
/// to DanyWhere (`registration::heard`), none where no key at all is heard;
/// `unreached`: the states nothing leads to here (`diagram::unreached`).
pub(super) fn no_way_to_rest(
    workflow: &Workflow,
    diagram: &WorkflowDiagram,
    heard: Option<&HashSet<String>>,
    unreached: &[u32],
) -> Vec<u32> {
    let is_unreached = |index: &usize| unreached.iter().any(|one| *one as usize == *index);
    let comes = |exit: &Exit| match exit.on {
        On::Press => {
            exit.keys.as_deref() == Some(OTHER_KEY)
                || heard.is_none_or(|heard| heard.contains(&exit.id))
        }
        On::Release | On::Time => true,
        On::Command | On::Unknown(_) => false,
    };
    // What of a workflow happens where nothing leads to is no matter of the
    // keys heard here.
    let counts = |exit: &Exit, drawn: &[usize]| {
        comes(exit) || (exit.on == On::Press && !drawn.is_empty() && drawn.iter().all(is_unreached))
    };
    let in_circle = |circle: u32| -> Vec<usize> {
        let states = diagram.states.iter().enumerate();
        let there = states.filter(|(_, state)| state.circle == circle);
        there.map(|(index, _)| index).collect()
    };
    let by_circle = without_way_to_rest(workflow, |exit| counts(exit, &in_circle(exit.from)));

    let mut stuck: HashSet<usize> = HashSet::new();
    let mut asked: Vec<&[String]> = Vec::new();
    for state in &diagram.states {
        if asked.contains(&state.held.as_slice()) {
            continue;
        }
        asked.push(&state.held);
        // One walk for each set of keys down: it names them wherever they
        // are down, and of the others only those something waits for.
        let walk = Walk::with_keys(workflow, &state.held);
        let drawn: Vec<Vec<usize>> = walk
            .states
            .iter()
            .map(|at| drawn_as(&diagram.states, at))
            .collect();
        let reaching = walk.reaching_by(|at, exit| {
            exit.is_none_or(|exit| counts(&workflow.exits[exit], &drawn[at]))
        });
        let shown = before_rest(&walk);
        for (index, one) in diagram.states.iter().enumerate() {
            if one.held != state.held {
                continue;
            }
            // Other keys may be down that the drawing doesn't show there:
            // the state is what it is with the fewest of them.
            let ways = shown.iter().filter(|at| drawn[**at].contains(&index));
            let down = |at: usize| walk.states[at].held.len();
            let fewest = ways.clone().map(|at| down(*at)).min();
            let is_stuck = match fewest {
                Some(fewest) => ways
                    .filter(|at| down(**at) == fewest)
                    .any(|at| !reaching.contains(at)),
                None => by_circle.contains(&one.circle),
            };
            if is_stuck {
                stuck.insert(index);
            }
        }
    }
    let states = 0..diagram.states.len();
    states
        .filter(|index| stuck.contains(index))
        .map(|index| index as u32)
        .collect()
}

/// The states of `walk` come to from rest with no key down before rest is
/// come to again: a way of the drawing ends there. Which keys are still down
/// from the end before, it doesn't show, so no state is judged by them.
fn before_rest(walk: &Walk) -> Vec<usize> {
    let mut found = vec![0];
    let mut known = HashSet::from([0]);
    let mut next = 0;
    while let Some(&at) = found.get(next) {
        next += 1;
        if at != 0 && walk.states[at].circle == REST {
            continue;
        }
        let ways = walk.edges[at].iter();
        found.extend(ways.filter(|to| known.insert(**to)));
    }
    found
}

/// The states of the drawing that show `at`: those of its circle that name
/// the most of the keys down there and no other, each as its press's exit
/// writes it. A key that went on to the app in front, or that a circle
/// without a recording doesn't wait for, the walk still knows and the drawing
/// leaves out.
fn drawn_as(states: &[WorkflowState], at: &WalkState) -> Vec<usize> {
    let down = at.keys();
    let shows = |state: &WorkflowState| {
        let mut held = state.held.iter();
        state.circle == at.circle && held.all(|keys| down.contains(&keys.trim()))
    };
    let shown: Vec<(usize, usize)> = states
        .iter()
        .enumerate()
        .filter(|(_, state)| shows(state))
        .map(|(index, state)| (index, state.held.len()))
        .collect();
    let most = shown.iter().map(|(_, held)| *held).max();
    shown
        .into_iter()
        .filter(|(_, held)| Some(*held) == most)
        .map(|(index, _)| index)
        .collect()
}
