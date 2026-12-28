//! A complete workflow as the coordinator plays it: without the circles that
//! only wait for a release.
//!
//! What a person changes while the run by the rules decides is stored
//! complete. The coordinator doesn't know a circle that waits (another key
//! does nothing in it), so it never plays one: where it decides, a workflow
//! marked complete is read as if it had not been completed. The file keeps
//! it complete until a person changes it there, and the rules, deciding
//! again, have it as it was.

use std::collections::BTreeSet;

use super::{made, COMPLETE};
use crate::workflow::checks::{phases_of, Phase};
use crate::workflow::model::{On, Workflow, REST};

/// `workflow` without the circles [`super::complete`] made in it that still
/// only wait: what led into one leads to rest. What completing made of a
/// workflow comes back as it was; one a person has drawn something in since
/// stays, as theirs.
pub fn undone(workflow: &Workflow) -> Workflow {
    let waits = only_wait(workflow);
    let mut undone = workflow.clone();
    undone.exits.retain(|exit| !waits.contains(&exit.from));
    for exit in &mut undone.exits {
        if waits.contains(&exit.to) {
            exit.to = REST;
        }
    }
    undone
        .circle_names
        .retain(|circle, _| !waits.contains(circle));
    undone.extra.remove(COMPLETE);
    undone
}

/// The circles made by completing in which no recording runs and nothing but
/// releases without a step lead out, to rest or to another such circle.
fn only_wait(workflow: &Workflow) -> BTreeSet<u32> {
    let phases = phases_of(workflow);
    let idle = |circle: &u32| phases.get(circle).is_none_or(|phase| *phase == Phase::Idle);
    let mut waits: BTreeSet<u32> = made(workflow).into_iter().collect();
    waits.retain(|circle| *circle != REST && idle(circle));
    loop {
        let more = |circle: &u32| {
            workflow.exits_from(*circle).any(|exit| {
                let leads_on = exit.to != REST && !waits.contains(&exit.to);
                leads_on || exit.on != On::Release || !exit.steps.is_empty()
            })
        };
        let drawn_in: Vec<u32> = waits.iter().copied().filter(more).collect();
        if drawn_in.is_empty() {
            return waits;
        }
        waits.retain(|circle| !drawn_in.contains(circle));
    }
}
