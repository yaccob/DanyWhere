//! A new state a key leads to is stored though nothing leads out of it yet,
//! where a key is down in it: its release is what the page's form proposes
//! next (user, 2026-12-27). That holds for a key held as for one pressed.

use super::taking_away::{Page, LIBRARIES, SYSTEMS};
use super::*;

#[test]
fn a_key_held_leads_to_a_new_state_wherever_its_hold_time_runs() {
    let mut tried = 0;
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let mut page = Page::new(platform, library);
            let before = page.reads();
            for state in before.keys_at.iter().filter(|state| state.circle != 0) {
                for key in state.down.iter().filter(|key| !key.held) {
                    let mut exits = before.exits.iter();
                    if exits.any(|exit| {
                        exit.from == state.circle
                            && exit.on == "time"
                            && exit.keys.as_deref() == Some(key.keys.as_str())
                    }) {
                        continue;
                    }
                    let done = page.made(json!({
                        "op": "add_exit", "from": { "circle": state.circle }, "on": "time",
                        "keys": key.keys, "to": { "new": 0 }, "steps": [], "like": null,
                    }));
                    tried += 1;
                    page.made(done.undo.expect("its undo"));
                }
            }
        }
    }
    assert!(tried > 5, "{tried}");
}
