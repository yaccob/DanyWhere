//! A new state a key leads to is stored though nothing leads out of it yet,
//! where a key is down in it: its release is what the page's form proposes
//! next (user, 2026-12-27). That holds for a key held as for one pressed, and
//! for one let go of while another stays down.

use super::taking_away::{Page, DEFAULTS, LIBRARIES, SYSTEMS};
use super::*;
use crate::workflow::view::view;

#[test]
fn a_key_held_leads_to_a_new_state_wherever_its_hold_time_runs() {
    let mut tried = 0;
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = Page::new(platform, library);
            let before = page.reads();
            for state in before.keys_at.iter().filter(|state| state.circle != 0) {
                for key in state.down.iter().filter(|key| !key.held) {
                    let has_one = before.exits.iter().any(|exit| {
                        exit.from == state.circle
                            && exit.on == "time"
                            && exit.keys.as_deref() == Some(key.keys.as_str())
                    });
                    if has_one {
                        continue;
                    }
                    let done = page.made(leads(state.circle, "time", &key.keys));
                    tried += 1;
                    page.made(done.undo.expect("its undo"));
                }
            }
        }
    }
    assert!(tried > 5, "{tried}");
}

#[test]
fn a_key_let_go_of_leads_to_a_new_state_while_another_is_down() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = Page::new(platform, library);
            let (first, second) = ("ctrl+alt+f9", "ctrl+alt+f8");
            page.made(leads(0, "press", first));
            page.made(leads(newest(&page), "press", second));
            let both = newest(&page);
            page.made(leads(both, "release", second));
            // The last key let go of brings rest, and nothing is missing.
            let down = newest(&page);
            page.made(json!({
                "op": "add_exit", "from": { "circle": down }, "on": "release",
                "keys": first, "to": { "circle": 0 }, "steps": [], "like": null,
            }));
            // With none down a state nothing leads out of is refused.
            let done = page.make(&leads(down, "release", first));
            assert!(done.is_err(), "{platform:?} {library:?}: {done:?}");
        }
    }
}

/// The page says of the press that it doesn't run yet, and of no other box.
#[test]
fn a_press_that_leads_to_a_state_without_a_box_waits_alone() {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = Page::new(platform, library);
            page.made(leads(0, "press", "ctrl+alt+f9"));
            let begun = newest(&page);
            let exits = page.reads().exits;
            let press = exits.iter().find(|exit| exit.to == begun).unwrap();
            let view = view(&page.settings, &DEFAULTS, platform, false).unwrap();
            let waits: Vec<_> = view.not_running.iter().map(|one| &one.id).collect();
            assert_eq!(waits, [&press.id], "{platform:?} {library:?}");
        }
    }
}

/// `on` of `keys` leads from `circle` to a new state.
fn leads(circle: u32, on: &str, keys: &str) -> Value {
    json!({
        "op": "add_exit", "from": { "circle": circle }, "on": on, "keys": keys,
        "to": { "new": 0 }, "steps": [], "like": null,
    })
}

fn newest(page: &Page) -> u32 {
    page.reads().circles.into_iter().max().unwrap()
}
