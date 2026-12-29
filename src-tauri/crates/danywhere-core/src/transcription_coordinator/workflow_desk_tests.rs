//! The [`Desk`] itself: it decides a dictation as the installed app does, and
//! plays the workflow the app has. What is green at a desk that did neither
//! would say nothing about the app.

use super::workflow_states::{everywhere, factory, known, Desk};
use super::*;
use crate::workflow::complete::{is_marked, testing::rests};
use crate::workflow::{KeptWorkflows, REST};

/// Whoever decides in the app ([`DecidedBy::chosen`]) decides at a desk that
/// says nothing else.
#[test]
fn a_desk_is_decided_by_whoever_decides_in_the_app() {
    assert_eq!(DecidedBy::chosen(), DecidedBy::BY_DEFAULT);
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(&known(&settings, platform).key);
        assert!(desk.records(), "{name}");
        let by_rules = desk.control.is_some();
        assert!(by_rules, "{name}: the coordinator recorded, not the rules");
    });
}

/// The end key of a dictation is still down: the run waits for it to go up, in
/// the state the file has for that, as in the app.
#[test]
fn a_desk_stands_in_the_waiting_states_the_app_keeps() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let of_app = KeptWorkflows::default().of(&settings, platform, library);
        let of_app = &of_app.made.workflow;
        assert!(is_marked(of_app), "{name}: the app has the waiting states");
        let known = known(&settings, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(&known.key);
        desk.press(known.end.keys.as_deref().unwrap());
        let played = desk.shared.app().kept().made.workflow.clone();
        let waits = desk.in_circle().unwrap();
        assert!(played == *of_app, "{name}: another workflow than the app's");
        let only_waits = waits != REST && rests(&of_app.exits, waits);
        assert!(only_waits, "{name}: stands in {waits}");
    });
}

/// `DANYWHERE_BY_RULES=0`: the coordinator, with the workflow as it was before
/// it had waiting states.
#[test]
fn a_desk_by_the_older_way_is_the_coordinator_s() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let asked = Desk::new(&settings, platform, library).by_the_older_way();
        let chosen =
            DecidedBy::Coordinator.while_it_decides(|| Desk::new(&settings, platform, library));
        for mut desk in [asked, chosen] {
            desk.tap(&known(&settings, platform).key);
            assert!(desk.coordinator().phase().records_shown(), "{name}");
            let played = desk.shared.app().kept().made.workflow.clone();
            assert!(!is_marked(&played), "{name}");
        }
    });
}
