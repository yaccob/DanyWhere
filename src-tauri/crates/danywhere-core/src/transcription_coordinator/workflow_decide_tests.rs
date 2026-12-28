//! The entry of the lists each exit of a workflow stands for
//! (`workflow::Made::origins`), as `workflow::decide` hands it to the
//! coordinator: in every case of the proof, every exit that starts, cuts
//! or ends a recording names its entry, and an end's entry, resolved as
//! the dictation's snapshot resolves it today, does what the exit's own
//! steps do. So the `EndChoice` the coordinator would get from the
//! workflow is the one whose values the workflow's end has.

use super::runner::outcome_of;
use super::today::{outcome_in, HOLD_MS};
use super::workflow_proof::cases;
use crate::end_keys::EndChoice;
use crate::workflow::decide::{of_exit, Decision};
use crate::workflow::run::Position;
use crate::workflow::{from_lists, meaning_of, Phase};

#[test]
fn every_end_s_entry_does_what_its_steps_do_in_every_case() {
    let mut ends = 0;
    let mut by_kind = std::collections::BTreeMap::<&str, usize>::new();
    let mut differ = Vec::new();
    for case in cases() {
        let made = from_lists(&case.values, HOLD_MS, case.platform, case.library);
        for exit in &made.workflow.exits {
            let decided = of_exit(&made, exit).unwrap_or_else(|unnamed| {
                panic!("{}: exit {} stands for no entry", case.name, unnamed.exit)
            });
            for decision in decided {
                let Decision::Stop(end) = decision else {
                    continue;
                };
                ends += 1;
                *by_kind
                    .entry(match &end {
                        EndChoice::Key(_) => "key",
                        EndChoice::Held(_) => "held",
                        EndChoice::Start(_) => "start",
                        EndChoice::InsertOnly => "insert only",
                        EndChoice::AsSpoken => "as spoken",
                        EndChoice::OfBox(_) => "of a box",
                        EndChoice::Instruction(_) => "instruction",
                        EndChoice::AfterInstructionKey(_) => "after instruction key",
                        EndChoice::ByNoKey(_) => "by no key",
                    })
                    .or_default() += 1;
                let position = Position {
                    circle: exit.from,
                    held: Vec::new(),
                };
                let instruction = meaning_of(&made.workflow, &position).phase == Phase::Instruction;
                let by_entry = outcome_in(&case.values, case.platform, "", &end, instruction);
                let by_steps = outcome_of(&made.workflow, exit);
                if by_entry != by_steps {
                    differ.push(format!(
                        "{}: exit {} ({end:?}): entry {by_entry:?}, steps {by_steps:?}",
                        case.name, exit.id
                    ));
                }
            }
        }
    }
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    // Every kind of end the lists make is among them.
    for kind in [
        "key",
        "held",
        "start",
        "instruction",
        "after instruction key",
    ] {
        assert!(
            by_kind.get(kind).copied().unwrap_or(0) > 0,
            "{kind}: {by_kind:?}"
        );
    }
    assert!(ends > 1000, "{ends}");
}
