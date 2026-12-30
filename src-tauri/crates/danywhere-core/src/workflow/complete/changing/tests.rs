//! The older form of a complete workflow, which the lists of keys change.

use crate::workflow::complete::tests::older;
use crate::workflow::complete::{complete, made};
use crate::workflow::model::Workflow;

/// `workflow` as text, its circles numbered as the exits come to them and
/// without ids: what is the same then does the same with every row of keys.
fn shape(workflow: &Workflow) -> Vec<String> {
    let mut exits: Vec<_> = workflow.exits.iter().collect();
    let waits = made(workflow);
    // Those that wait last, each circle's by its keys.
    let of = |circle: u32| -> String {
        if !waits.contains(&circle) {
            return circle.to_string();
        }
        let mut keys: Vec<&str> = workflow
            .exits_from(circle)
            .filter_map(|exit| exit.keys.as_deref())
            .collect();
        keys.sort_unstable();
        format!("waits for {keys:?}")
    };
    exits.sort_by_key(|exit| exit.from);
    let mut lines: Vec<String> = exits
        .into_iter()
        .map(|exit| {
            let (from, to) = (of(exit.from), of(exit.to));
            let steps = serde_json::to_string(&exit.steps).unwrap();
            let pieces = &exit.pieces;
            let (on, keys, ms) = (&exit.on, &exit.keys, exit.ms);
            format!("{from} {on:?} {keys:?} {ms:?} -> {to}: {steps} {pieces:?}")
        })
        .collect();
    lines.sort();
    lines.push(format!("{:?} {}", workflow.circle_names, workflow.hold_ms));
    lines
}

/// What the older run plays: the same as before the workflow was completed.
#[test]
fn the_older_form_of_a_complete_workflow_is_the_one_it_was_made_of() {
    for (name, old) in older() {
        let whole = complete(&old);
        let back = super::older(&whole);
        assert_eq!(made(&back), Vec::<u32>::new(), "{name}");
        assert_eq!(shape(&complete(&back)), shape(&whole), "{name}");
        // A release at rest that did nothing is all that may be missing, and
        // one that did something has moved to the end.
        let (was, is) = (shape(&old), shape(&back));
        let missing: Vec<_> = was.iter().filter(|exit| !is.contains(exit)).collect();
        let nothing = |exit: &&String| exit.starts_with("0 Release") && exit.contains("-> 0: []");
        assert!(missing.iter().all(nothing), "{name}: {missing:?}");
        assert!(is.iter().all(|exit| was.contains(exit)), "{name}");
    }
}
