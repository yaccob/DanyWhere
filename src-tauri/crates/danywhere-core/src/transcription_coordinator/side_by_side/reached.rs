//! Sequences for the lines of today's flow that no other sequence reaches,
//! each the shortest found, on the workflow it needs: what
//! `scripts/flow-coverage.ts` told as never run. And a way to try others
//! without a build ([`from_file`]).

use std::sync::{Arc, OnceLock};

use super::super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::sequences::{nr, sequence, Group};
use super::setups::*;
use super::{Sequence, Setup};
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;

type Make = fn(KeyPlatform, KeyboardImplementation) -> Arc<Setup>;

/// The workflows by the names the files call them.
const SETUPS: &[(&str, Make)] = &[
    ("factory", as_new),
    ("changes-app", |platform, library| {
        changes_app(&as_new(platform, library))
    }),
    ("users", users),
    ("option-space-and-back", option_space),
    ("option-space-and-space", option_and_space),
    ("f9-and-t", f9_and_t),
    ("while-down", while_down),
    ("two-ways-in", two_ways_in),
    ("starts-at-release", starts_at_release),
    ("instructs-once-held", instructs_once_held),
    ("f8-in-the-instruction", f8_in_the_instruction),
    ("with-an-error", with_an_error),
    ("secret", secret),
    ("hold-runs-on", hold_runs_on),
    ("no-key-ends", no_key_ends),
    ("never-shows", never_shows),
    ("tap-undrawn", tap_undrawn),
    ("drawn-open", drawn_open),
    ("starts-openly", starts_openly),
    ("ends-if-tapped", ends_if_tapped),
    ("hold-instructs", hold_instructs),
];

/// The groups, each a workflow with its sequences.
const REACHED: &[(&str, &str, &[(&str, &str)])] = &[];

fn setup_named(name: &str, platform: KeyPlatform, library: KeyboardImplementation) -> Arc<Setup> {
    if let Some(boxes) = name.strip_prefix("boxes ") {
        let boxes: Vec<crate::workflow::Exit> = serde_json::from_str(boxes).unwrap();
        let setup = of_boxes("boxes", platform, library, &boxes);
        return setup.unwrap_or_else(|why| panic!("the page refuses {name}: {why}"));
    }
    let found = SETUPS.iter().find(|(one, _)| *one == name);
    let (_, make) = found.unwrap_or_else(|| panic!("no workflow {name}"));
    make(platform, library)
}

pub(super) fn reached(platform: KeyPlatform, library: KeyboardImplementation) -> &'static [Group] {
    static MADE: [OnceLock<Vec<Group>>; 6] = [const { OnceLock::new() }; 6];
    MADE[nr(platform, library)].get_or_init(|| {
        let group = |(name, setup, rows): &(&'static str, &str, &[(&str, &str)])| {
            let setup = setup_named(setup, platform, library);
            let one = |(name, words): &(&str, &str)| sequence(&setup, name, words);
            Group {
                name,
                sequences: rows.iter().map(one).collect(),
            }
        };
        REACHED.iter().map(group).collect()
    })
}

/// The sequences of a file, one a line: a workflow of [`SETUPS`], or `boxes`
/// and a workflow's boxes as JSON; a system or `all`, and a library or `all`,
/// each as the files beside this one name them; and the events. A tab stands
/// between them.
pub(super) fn from_file(path: &str) -> Vec<Sequence> {
    let text = std::fs::read_to_string(path).unwrap();
    let mut all = Vec::new();
    for line in text.lines().filter(|line| !line.is_empty()) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [name, system, through, words] = fields[..] else {
            panic!("not four fields: {line}");
        };
        for platform in SYSTEMS {
            for library in LIBRARIES {
                if (system == "all" || system == system_name(platform))
                    && (through == "all" || through == library_name(library))
                {
                    let setup = setup_named(name, platform, library);
                    all.push(sequence(&setup, name, words));
                }
            }
        }
    }
    assert!(!all.is_empty(), "{path} has no sequence");
    all
}
