//! The templates a person makes a layer's workflow from on the page
//! "Workflow" (the three simple proposals for beginners): each is a whole
//! workflow, written per system with that system's keys, as the four lists
//! of keys make it ([`Template::lists`], from the factory's combinations,
//! `start_keys::factory_combinations_on`) and the factory key ⌃⇧I besides,
//! which starts a spoken instruction from rest ([`INSTRUCTION_FROM_REST`],
//! [`Template::extra`]). Applying one is `stored::apply_template`; nothing
//! here reads or writes the settings.
//!
//! - [`Template::OneKeyAsSpoken`]: one key, tapped or held, inserts as
//!   spoken; the instruction shortcut post-processes;
//! - [`Template::OneKeyTapPostProcesses`]: the same key, tapped it
//!   post-processes, held it inserts as spoken: what a new installation
//!   gets (the factory's lists, unchanged);
//! - [`Template::SeparateKeys`]: one key to tap and another to hold, both
//!   insert as spoken; the instruction shortcut post-processes.

use serde::{Deserialize, Serialize};
use specta::Type;

use super::checks::{phases_of, Phase};
use super::edit::{Edit, Target};
use super::from_lists::Made;
use super::model::{Action, On, Step};
use crate::append_text::KeyPlatform;
use crate::end_keys::EndKey;
use crate::start_keys::{factory_combinations_on, StartKey};

/// The key that starts a spoken instruction from rest in every template
/// (the factory key ⌃⇧I of the plan), on every system.
pub const INSTRUCTION_FROM_REST: &str = "ctrl+shift+i";

/// One template, named after what it does.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Type)]
#[serde(rename_all = "snake_case")]
pub enum Template {
    OneKeyAsSpoken,
    OneKeyTapPostProcesses,
    SeparateKeys,
}

/// The four lists of keys a template's workflow is made of.
#[derive(Debug, Clone, PartialEq)]
pub struct TemplateLists {
    pub start_keys: Vec<StartKey>,
    pub hold_keys: Vec<EndKey>,
    pub end_keys: Vec<EndKey>,
    pub instruction_keys: Vec<EndKey>,
}

impl Template {
    /// Every template, in the order the page offers them.
    pub const ALL: [Template; 3] = [
        Template::OneKeyAsSpoken,
        Template::OneKeyTapPostProcesses,
        Template::SeparateKeys,
    ];

    /// The template's lists on `platform`: the factory's, whose end on the
    /// start combination post-processes, or the same without that, or the
    /// start combination tapped only beside the second combination held
    /// only.
    pub fn lists(self, platform: KeyPlatform) -> TemplateLists {
        let factory = TemplateLists {
            start_keys: crate::start_keys::factory_start_keys_on(platform),
            hold_keys: crate::start_keys::factory_hold_keys_on(platform),
            end_keys: crate::end_keys::factory_end_keys_on(platform),
            instruction_keys: crate::instruction_keys::factory_instruction_keys_on(platform),
        };
        let as_spoken = |mut ends: Vec<EndKey>| {
            for end in ends.iter_mut() {
                end.post_processes = false;
            }
            ends
        };
        match self {
            Template::OneKeyTapPostProcesses => factory,
            Template::OneKeyAsSpoken => TemplateLists {
                end_keys: as_spoken(factory.end_keys),
                ..factory
            },
            Template::SeparateKeys => {
                let (_, second) = factory_combinations_on(platform);
                // The hold shortcut on the second combination alone, as
                // variant b had it (Linux's factory keeps it beside the
                // first already: the instruction's combination there).
                let hold_keys = crate::start_keys::variant_b_hold_keys_on(platform)
                    .into_iter()
                    .filter(|hold| hold.shortcut == second)
                    .collect();
                TemplateLists {
                    hold_keys,
                    end_keys: as_spoken(factory.end_keys),
                    ..factory
                }
            }
        }
    }

    /// What the template adds to the workflow its lists make (`lists`):
    /// [`INSTRUCTION_FROM_REST`] starts a spoken instruction at rest;
    /// tapped, its next press sends it, held past the hold time, its
    /// release does, each as the instruction shortcut's end sends one
    /// (the steps and the entry of an exit out of the spoken instruction).
    /// `None` where those lists make no spoken instruction to send by.
    pub fn extra(self, lists: &Made) -> Option<Edit> {
        let _ = self;
        let workflow = &lists.workflow;
        let phases = phases_of(workflow);
        let in_instruction = |exit: &&super::model::Exit| {
            phases.get(&exit.from) == Some(&Phase::Instruction) && exit.to == super::model::REST
        };
        let tapped_end = workflow
            .exits
            .iter()
            .filter(in_instruction)
            .find(|exit| exit.on == On::Press)?;
        let held_end = workflow
            .exits
            .iter()
            .filter(in_instruction)
            .find(|exit| exit.on == On::Release)
            .unwrap_or(tapped_end);
        let key = || Some(INSTRUCTION_FROM_REST.to_string());
        let add = |from: Target, on: On, to: Target, steps: Vec<Step>, like: Option<&str>| {
            Edit::AddExit {
                from,
                on,
                keys: key(),
                ms: None,
                to,
                steps,
                like: like.map(str::to_string),
            }
        };
        let rest = Target::Circle(super::model::REST);
        Some(Edit::Several {
            edits: vec![
                add(
                    rest,
                    On::Press,
                    Target::New(1),
                    vec![Step::of(Action::StartInstruction)],
                    None,
                ),
                add(
                    Target::New(1),
                    On::Release,
                    Target::New(2),
                    Vec::new(),
                    None,
                ),
                add(Target::New(1), On::Time, Target::New(3), Vec::new(), None),
                add(
                    Target::New(2),
                    On::Press,
                    rest,
                    tapped_end.steps.clone(),
                    Some(&tapped_end.id),
                ),
                add(
                    Target::New(3),
                    On::Release,
                    rest,
                    held_end.steps.clone(),
                    Some(&held_end.id),
                ),
            ],
        })
    }
}

#[cfg(test)]
pub(super) mod tests;
