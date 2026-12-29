//! The release of a state that only waits led to that state itself. A person
//! may draw a state nothing leads out of, and the page warns of it, at the
//! state, exactly where a run stands there for good.

use super::*;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::workflow::evaluator::{Down, Evaluator, Happening, Place};
use crate::workflow::model::Stored;

const SAYS: &str = "no-way-to-rest";

/// The circles the page warns at.
fn warned_at(page: &Page) -> BTreeSet<u32> {
    let view = view(&page.settings, &page.scope, page.platform, false).unwrap();
    let states = view.no_way_to_rest.iter();
    let states = states.map(|one| &view.diagram.states[one.state as usize]);
    states.map(|state| state.circle).collect()
}

/// Whether a run that comes to `circle` with `keys` down stands elsewhere than
/// at rest once all of them went up, in one of the two orders.
fn stands(page: &Page, circle: u32, keys: &[String]) -> bool {
    let values = values_of(&page.settings, &page.scope).unwrap();
    let Stored::Known(workflow) = Stored::read(values.workflow.as_ref().unwrap()) else {
        panic!("the workflow doesn't read");
    };
    let evaluator = Evaluator::of(&workflow);
    let down = |keys: &String| Down {
        keys: keys.clone(),
        reported: keys.clone(),
        since_ms: 0,
        held: true,
        other: false,
        held_back: false,
        began: false,
        shows: false,
    };
    let ends = |up: &mut dyn Iterator<Item = &String>| {
        let there = Place {
            state: circle,
            down: keys.iter().map(down).collect(),
            ..Place::rest()
        };
        let go = |place, keys: &String| {
            let event = Happening::Release(keys.clone());
            evaluator.step(&place, &event, 1_000).place
        };
        up.fold(there, go).state
    };
    ends(&mut keys.iter()) != 0 || ends(&mut keys.iter().rev()) != 0
}

#[test]
fn a_release_led_to_its_own_state_is_warned_of_where_a_run_stands_there() {
    for (platform, template) in SYSTEMS.into_iter().zip(Template::ALL) {
        let mut page = Page::new(platform, KeyboardImplementation::HandyKeys);
        stored::apply_template(&mut page.settings, DEFAULT_PROFILE_ID, template, platform)
            .unwrap();
        stored::settle(&mut page.settings, platform, None);
        assert_eq!(warned_at(&page), BTreeSet::new(), "{template:?}");
        let exits = page.reads().exits;
        let waits = |exit: &&EditableExit| exit.on == "release" && rests(&exits, exit.from);
        let (mut stood, mut went_on) = (0, 0);
        for release in exits.iter().filter(waits).filter(|exit| exit.from != 0) {
            let what = format!("{template:?}, {} at {}", release.id, release.from);
            let mut page = page.copy();
            let itself = json!({ "op": "set_target", "exit": release.id,
                                 "to": { "circle": release.from } });
            let done = page
                .make(&itself)
                .unwrap_or_else(|code| panic!("{what}: refused, {code}"));
            let its = exits.iter().filter(|exit| exit.from == release.from);
            let keys: Vec<String> = its.filter_map(|exit| exit.keys.clone()).collect();
            let hint = page.hints().contains(&(SAYS.to_string(), false));
            let at = match stands(&page, release.from, &keys) {
                true => BTreeSet::from([release.from]),
                false => BTreeSet::new(),
            };
            assert_eq!(warned_at(&page), at, "{what}");
            assert_eq!(hint, !at.is_empty(), "{what}");
            assert!(page.reads().runs, "{what}");
            *(if hint { &mut stood } else { &mut went_on }) += 1;
            page.made(done.undo.unwrap());
            assert_eq!(warned_at(&page), BTreeSet::new(), "{what}, taken back");
        }
        println!("{template:?} on {platform:?}: stands {stood}, goes on {went_on}");
        assert!(stood > 0 && went_on > 0, "{template:?}: {stood} {went_on}");
    }
}
