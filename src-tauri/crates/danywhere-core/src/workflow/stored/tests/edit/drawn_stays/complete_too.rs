//! A drawn workflow with every key let go in a circle of its own
//! ([`crate::workflow::complete`]) takes a change of the lists as the same
//! one without those circles does: whichever run decides the dictations, the
//! drawing afterwards is one and the same.

use super::*;
use crate::workflow::complete::testing::{switched_off, switched_on};

type Change = fn(&MemoryFile, &str) -> Result<(), String>;

/// The changes of the lists and of the choice, each made in one layer.
const CHANGES: [(&str, Change); 7] = [
    ("always", |memory, id| set_mode(memory, id, Always)),
    ("never", |memory, id| set_mode(memory, id, Never)),
    ("a new end", |memory, id| {
        change_list(memory, id, "end_keys", |ends| {
            ends.push(new_end("f7", "{Tab}", false))
        })
    }),
    ("an end taken away", |memory, id| {
        change_list(memory, id, "end_keys", |ends| {
            ends.retain(|end| end["id"] != "return")
        })
    }),
    ("another key for an end", |memory, id| {
        change_list(memory, id, "end_keys", |ends| {
            let end = ends.iter_mut().find(|end| end["id"] == "shift_return");
            end.unwrap()["shortcut"] = json!("ctrl+f6");
        })
    }),
    ("another text after an end", |memory, id| {
        change_list(memory, id, "end_keys", |ends| {
            let end = ends.iter_mut().find(|end| end["id"] == "return");
            end.unwrap()["append_text"] = json!("{Tab}");
        })
    }),
    ("another key to start with", |memory, id| {
        change_list(memory, id, "start_keys", |starts| {
            starts[0]["shortcut"] = json!("f6");
        })
    }),
];

/// What a change came to: whether it was made, and what runs in the layer
/// read then, as the person drew it, with the entry of each box.
fn after(at: &str, change: &str, read: &str, made: Change) -> (bool, Made) {
    let mut keys = users_keys();
    keys.hold_keys.truncate(1);
    let memory = with_these(keys, WithInstructionKey, true);
    draw(&memory, at);
    undraw_the_clipboard(&memory, at);
    let stored = made(&memory, change).is_ok();
    (stored, runs_drawn(&memory, read))
}

#[test]
fn a_change_of_the_lists_makes_the_same_of_a_complete_workflow() {
    let mut told = Vec::new();
    // In a profile's own drawing one of the defaults' changes that reaches it.
    let in_a_profile = CHANGES.iter().filter(|(what, _)| *what == "a new end");
    let of = |place, changes: Vec<(&'static str, Change)>| (place, changes);
    for ((at, change, read), changes) in [
        of((D, D, D), CHANGES.to_vec()),
        of((FOLLOWS, D, FOLLOWS), in_a_profile.copied().collect()),
    ] {
        for (what, made) in changes {
            let one = || after(at, change, read, made);
            let (off, on) = (switched_off(one), switched_on(one));
            let place = format!("{what}, drawn in {at}, changed in {change}, read in {read}");
            if on.0 != off.0 {
                told.push(format!("{place}: made {}, but {} complete", off.0, on.0));
                continue;
            }
            if !same_shape(&on.1.workflow, &off.1.workflow) {
                told.push(format!("{place}: another drawing"));
            }
            // Each box by its id: its event, what it does and its entry.
            let boxes = |made: &Made| -> std::collections::BTreeMap<String, String> {
                let exits = made.workflow.exits.iter();
                let boxes = exits.map(|exit| {
                    let event = (&exit.on, &exit.keys, exit.ms);
                    let does = (&exit.steps, &exit.pieces, made.origins.get(&exit.id));
                    (exit.id.clone(), format!("{event:?} {does:?}"))
                });
                boxes.collect()
            };
            if boxes(&on.1) != boxes(&off.1) {
                told.push(format!("{place}: other boxes"));
            }
        }
    }
    assert!(told.is_empty(), "{} wrong: {told:#?}", told.len());
}
