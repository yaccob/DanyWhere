//! Where a box of any other key ([`OTHER_KEY`]) may be put: read from
//! `any-other-key.json`, which the page reads too, so neither has a rule of
//! its own. Only a change that brings such a box is held to it
//! ([`super::impossible`]); a workflow that has one elsewhere keeps it.

use std::sync::LazyLock;

use serde::Deserialize;

use super::evaluator::Evaluator;
use super::keys_at::StatePhase;
use super::model::{Action, Exit, On, Workflow, OTHER_KEY};
use crate::append_text::KeyPlatform;
use crate::key_combo::Key;
use crate::settings::KeyboardImplementation;

#[derive(Deserialize)]
struct Rules {
    events: Vec<On>,
    recording: Vec<StatePhase>,
    libraries: Vec<KeyboardImplementation>,
    systems: Vec<KeyPlatform>,
    never: Never,
}

#[derive(Deserialize)]
struct Never {
    everywhere: Vec<String>,
    macos: Vec<String>,
}

static RULES: LazyLock<Rules> = LazyLock::new(|| {
    serde_json::from_str(include_str!("any-other-key.json")).expect("the file of this build")
});

/// Why a box of any other key does nothing here: the refusal's code of a change
/// that brings one, the hint's of one that is there, with [`OTHER_KEY`] behind
/// it, and what the page greys the choice with. Through the system's shortcuts:
/// the setting of the keyboard library lets it.
pub const NOT_THROUGH_SYSTEM: &str = "other-key-not-through-system";
/// On this system no setting does.
pub const NOT_ON_LINUX: &str = "other-key-not-on-linux";

/// Why no other key is registered on `platform` with `library`; none where they
/// are.
pub fn why_unheard(platform: KeyPlatform, library: KeyboardImplementation) -> Option<&'static str> {
    if !RULES.systems.contains(&platform) {
        return Some(NOT_ON_LINUX);
    }
    (!RULES.libraries.contains(&library)).then_some(NOT_THROUGH_SYSTEM)
}

/// The keys none of which is any other key on `platform`, whatever it writes.
pub fn never(platform: KeyPlatform) -> Vec<Key> {
    let everywhere = RULES.never.everywhere.iter();
    let macos = RULES.never.macos.iter();
    let there = everywhere.chain(macos.filter(|_| platform == KeyPlatform::Macos));
    there.filter_map(|name| name.parse().ok()).collect()
}

/// The exits of `workflow` that are boxes of any other key without effect here,
/// and why; not those of a secret recording, which drop it whatever is heard.
pub(super) fn unheard(
    workflow: &Workflow,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> Option<(&'static str, Vec<&str>)> {
    let why = why_unheard(platform, library)?;
    let evaluator = Evaluator::of(workflow);
    let shows = |exit: &&Exit| RULES.recording.contains(&evaluator.records(exit.from));
    let exits = workflow.exits.iter();
    let boxes = exits.filter(|exit| exit.on == On::Press && is_box(exit));
    let boxes: Vec<&str> = boxes.filter(shows).map(|exit| exit.id.as_str()).collect();
    (!boxes.is_empty()).then_some((why, boxes))
}

/// Whether `exit` is one of any other key in a state that records `phase`
/// where none may be.
pub(super) fn is_misplaced(exit: &Exit, phase: StatePhase) -> bool {
    is_box(exit) && !(RULES.events.contains(&exit.on) && RULES.recording.contains(&phase))
}

/// Whether `exit` is one of any other key as the page adds it. One that hands
/// the key on to the app in front stands in a secret recording, as the lists
/// make it.
fn is_box(exit: &Exit) -> bool {
    let other = |keys: Option<&str>| keys.map(str::trim) == Some(OTHER_KEY);
    let mut steps = exit.steps.iter();
    let hands_on = steps.any(|step| step.action == Action::PassKey && other(step.key.as_deref()));
    exit.on != On::Command && other(exit.keys.as_deref()) && !hands_on
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name nobody could read would leave the key among the other ones.
    #[test]
    fn every_key_the_file_names_is_one() {
        assert_eq!(never(KeyPlatform::Linux), [Key::Escape]);
        assert_eq!(never(KeyPlatform::Windows), [Key::Escape]);
        let macos = [Key::Escape, Key::F3, Key::F11];
        assert_eq!(never(KeyPlatform::Macos), macos);
    }
}
