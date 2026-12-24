//! What a circle means, beside its number, so that a run can go on in
//! another workflow: the application in front changes during a recording,
//! and the keys of the profile that applies now take over
//! (`shortcut::profile_sync`, `choose_at_end`). Numbers hold only within one
//! workflow; a meaning holds in each: where the recording is (secret, of the
//! text, of the instruction), which keys are down, and for which of them
//! the hold time still runs, whether the recording runs free or is held,
//! and by which key, at once or once the other keys down went up.

use std::collections::HashMap;

use super::checks::{phases_of, Phase};
use super::keys::same_key;
use super::model::{Workflow, REST};
use super::run::Position;
use super::walk::{first_reached, Walk, WalkState};
use crate::key_sides::same_press;

/// What a circle with keys down means. The keys are named as the workflow
/// names them ([`super::run::Held::named`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meaning {
    pub phase: Phase,
    /// The keys down.
    pub held: Vec<String>,
    /// The keys down whose hold time still runs.
    pub timing: Vec<String>,
    /// The keys down whose release ends the recording there: a key that
    /// holds it, not one only down in a recording that runs free.
    pub ending: Vec<String>,
    /// The keys down whose release ends the recording once the other keys
    /// down went up: a key that holds it behind an instruction key, say,
    /// not one that was down before a command started it.
    pub holding: Vec<String>,
}

impl Meaning {
    /// Whether `other` is the same: the same phase, and the same keys down
    /// and timing, each as the workflows name them.
    fn same(&self, other: &Meaning, with_timing: bool) -> bool {
        let alike = |a: &[String], b: &[String]| {
            a.len() == b.len() && a.iter().all(|x| b.iter().any(|y| same_press(x, y)))
        };
        self.phase == other.phase
            && alike(&self.held, &other.held)
            && alike(&self.ending, &other.ending)
            && alike(&self.holding, &other.holding)
            && (!with_timing || alike(&self.timing, &other.timing))
    }
}

/// Whether no recording runs in `circle`, rest or another.
fn no_recording(phases: &HashMap<u32, Phase>, circle: u32) -> bool {
    phases.get(&circle) == Some(&Phase::Idle)
}

/// Whether the release of `keys` in `circle` ends the recording.
fn ends_at_release(
    workflow: &Workflow,
    phases: &HashMap<u32, Phase>,
    circle: u32,
    keys: &str,
) -> bool {
    workflow.exits_from(circle).any(|exit| {
        exit.on == super::On::Release
            && no_recording(phases, exit.to)
            && exit
                .keys
                .as_deref()
                .is_some_and(|named| same_key(named, keys))
    })
}

/// Of `keys` down in `circle`, those whose release ends the recording once
/// the others went up, one after the other in their order, as far as the
/// workflow goes on their releases (no hold time passes meanwhile).
fn holding_at_end(
    workflow: &Workflow,
    phases: &HashMap<u32, Phase>,
    circle: u32,
    keys: &[&str],
) -> Vec<String> {
    let after_release = |circle: u32, keys: &str| {
        workflow
            .exits_from(circle)
            .find(|exit| {
                exit.on == super::On::Release
                    && exit
                        .keys
                        .as_deref()
                        .is_some_and(|named| same_key(named, keys))
            })
            .map(|exit| exit.to)
    };
    keys.iter()
        .enumerate()
        .filter(|(index, key)| {
            let mut at = circle;
            for (other, others) in keys.iter().enumerate() {
                if other == *index {
                    continue;
                }
                match after_release(at, others) {
                    Some(next) if no_recording(phases, next) => return false,
                    Some(next) => at = next,
                    None => {}
                }
            }
            after_release(at, key).is_some_and(|to| no_recording(phases, to))
        })
        .map(|(_, key)| key.to_string())
        .collect()
}

/// What `position` means in `workflow`: its circle's phase, its keys down,
/// those whose hold time runs there (the circle waits for it), and those
/// whose release ends the recording.
pub fn meaning_of(workflow: &Workflow, position: &Position) -> Meaning {
    let phases = phases_of(workflow);
    let phase = phases
        .get(&position.circle)
        .copied()
        .unwrap_or(if position.circle == REST {
            Phase::Idle
        } else {
            Phase::Text
        });
    let timing = position
        .held
        .iter()
        .filter(|held| {
            !held.passed
                && workflow.exits_from(position.circle).any(|exit| {
                    exit.on == super::On::Time
                        && exit
                            .keys
                            .as_deref()
                            .is_some_and(|keys| same_key(keys, &held.keys))
                })
        })
        .map(|held| held.named.clone())
        .collect();
    Meaning {
        phase,
        held: position
            .held
            .iter()
            .map(|held| held.named.clone())
            .collect(),
        timing,
        ending: position
            .held
            .iter()
            .filter(|held| ends_at_release(workflow, &phases, position.circle, &held.keys))
            .map(|held| held.named.clone())
            .collect(),
        holding: {
            let keys: Vec<&str> = position
                .held
                .iter()
                .map(|held| held.keys.as_str())
                .collect();
            let holding = holding_at_end(workflow, &phases, position.circle, &keys);
            position
                .held
                .iter()
                .filter(|held| holding.contains(&held.keys))
                .map(|held| held.named.clone())
                .collect()
        },
    }
}

/// The circle of `to` that means what `position` means in `from`: the
/// first state a walk through `to` reaches with the same phase, keys
/// down and timing, else with the same phase and keys down. The keys stay
/// as they are. `None` where `to` has no such circle: no way of its own
/// leads there (a key down that holds nothing in `to`, say). Without a
/// recording rest: which circle without one a workflow is in is its own
/// (`transcription_coordinator::standing`), and means nothing in another.
pub fn same_state(from: &Workflow, position: &Position, to: &Workflow) -> Option<Position> {
    let wanted = meaning_of(from, position);
    if wanted.phase == Phase::Idle {
        return Some(Position {
            circle: REST,
            ..position.clone()
        });
    }
    let walk = Walk::with_keys(to, &wanted.held);
    let same = states_meaning(&wanted, to, &walk.states);
    first_reached(to, &wanted.held, &same).map(|circle| Position {
        circle,
        ..position.clone()
    })
}

/// Of `states`, those of a walk through `to`, the ones that mean `wanted`:
/// those with the same keys timing, or without any such, whatever is timing.
pub(super) fn states_meaning<'a>(
    wanted: &Meaning,
    to: &Workflow,
    states: &'a [WalkState],
) -> Vec<&'a WalkState> {
    let phases = phases_of(to);
    let meanings: Vec<(&WalkState, Meaning)> = states
        .iter()
        .filter_map(|state| {
            let phase = *phases.get(&state.circle)?;
            Some((
                state,
                Meaning {
                    phase,
                    held: state.keys().into_iter().map(str::to_string).collect(),
                    timing: state
                        .timing()
                        .into_iter()
                        .filter(|keys| {
                            to.exits_from(state.circle).any(|exit| {
                                exit.on == super::On::Time
                                    && exit
                                        .keys
                                        .as_deref()
                                        .is_some_and(|named| same_key(named, keys))
                            })
                        })
                        .map(str::to_string)
                        .collect(),
                    ending: state
                        .keys()
                        .into_iter()
                        .filter(|keys| ends_at_release(to, &phases, state.circle, keys))
                        .map(str::to_string)
                        .collect(),
                    holding: holding_at_end(to, &phases, state.circle, &state.keys()),
                },
            ))
        })
        .collect();
    let same = |with_timing: bool| -> Vec<&WalkState> {
        let same = |(_, meaning): &&(_, Meaning)| meaning.same(wanted, with_timing);
        meanings
            .iter()
            .filter(same)
            .map(|(state, _)| *state)
            .collect()
    };
    let timing = same(true);
    if timing.is_empty() {
        same(false)
    } else {
        timing
    }
}
