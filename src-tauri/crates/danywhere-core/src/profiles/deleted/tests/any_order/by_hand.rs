//! The runs of [`super`] with changes by hand in between, of values none of
//! the runs takes, held against a twin: the same settings where nothing was
//! ever reset, replaced, removed or deleted, and only the changes by hand were
//! made. On the way, a profile that comes back changes nobody else, and has
//! what it had.

use super::*;
use crate::workflow::stored::{lossless, same_workflow};

/// Changes a value none of the runs takes in a layer that is there, in
/// `window` and in `twin` alike.
fn change_by_hand(window: &mut Window, twin: &mut Window, numbers: &mut Numbers) {
    let mut layers = window.there();
    layers.push(DEFAULT_PROFILE_ID.to_string());
    let id = layers.swap_remove(numbers.below(layers.len()));
    let (kind, n) = (numbers.below(3), numbers.below(9));
    let change = |s: &mut AppSettings| match kind {
        0 => {
            let language = ["de", "fr", "it"][n % 3];
            profile_layers::set_value(s, &scope(&id), "selected_language", json!(language))
        }
        1 => {
            let volume = json!(0.1 * n as f32);
            profile_layers::set_value(s, &scope(&id), "audio_feedback_volume", volume)
        }
        _ => {
            let own = format!("later_{n}");
            let entry = list(&own, &["Linz", &format!("w{n}")]);
            profile_layers::set_entry(s, &scope(&id), "word_lists", &own, entry)
        }
    };
    let (here, there) = (window.store(change), twin.store(change));
    window
        .said
        .push(format!("BY HAND {kind} {n} in {id} {}", here.is_ok()));
    assert_eq!(here.is_ok(), there.is_ok(), "{:?}", window.said);
}

fn layer<'a>(all: &'a Value, id: &str) -> Option<&'a Value> {
    let mut profiles = all["profiles"].as_array()?.iter();
    profiles.find(|profile| profile["id"] == id)
}

/// Presses the "Undo" at `index`; whether it worked, and what is wrong where
/// it was a profile's.
fn undo_and_look(window: &mut Window, index: usize) -> (bool, Vec<String>) {
    let deleted = match &window.notices[index].1 {
        Notice::Profile(deleted) => deleted.clone(),
        _ => return (window.undo(index), Vec::new()),
    };
    let was = held(&window.settings);
    let worked = window.undo(index);
    let now = held(&window.settings);
    let id = deleted.profile.id.as_str();
    let mut wrong = differing("defaults", &now["default_values"], &was["default_values"]);
    for other in PROFILES.iter().filter(|other| **other != id) {
        match (layer(&now, other), layer(&was, other)) {
            (Some(now), Some(was)) => wrong.extend(differing(other, now, was)),
            (now, was) => assert_eq!(now.is_some(), was.is_some()),
        }
    }
    let then = &deleted.profile;
    let mut profiles = window.settings.profiles.iter();
    let back = profiles.find(|profile| profile.id == id).unwrap();
    let changed = then.values.workflow.as_ref().filter(|w| !lossless(w));
    if let Some(changed) = changed {
        let kept = back.values.workflow.as_ref().filter(|kept| {
            let same = deleted.taken.is_empty() && !same_workflow(changed, kept);
            !lossless(kept) && kept["hold_ms"] == changed["hold_ms"] && !same
        });
        if kept.is_none() {
            wrong.push(format!("{id} came back without its workflow"));
        }
    }
    if deleted.taken.is_empty() {
        let lost = then.own.difference(&back.own);
        wrong.extend(lost.map(|field| format!("{id} follows in {field}")));
        for (field, held) in &then.own_entries {
            let now = back.own_entries.get(field);
            let is_own = |entry: &&String| now.is_some_and(|now| now.own.contains(*entry));
            let lost = held.own.iter().filter(|entry| !is_own(entry));
            wrong.extend(lost.map(|entry| format!("{id} follows in {field}/{entry}")));
        }
    }
    (worked, wrong)
}

/// Run `seed`: how often it was changed by hand, with what is wrong.
fn run_by_hand(seed: u64) -> (usize, Option<Wrong>) {
    let mut numbers = Numbers(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut window = Window::new();
    for _ in 0..6 + numbers.below(10) {
        window.begin(&mut numbers);
    }
    let at = scope(PROFILES[numbers.below(PROFILES.len())]);
    let edit = json!({ "op": "set_hold_ms", "ms": 470 });
    window
        .store(|s| crate::workflow::page::edit(s, &at, &edit, system_platform()).map(|_| ()))
        .unwrap();
    window.said.push(format!("{at:?} hold time"));
    window.said.push("---".to_string());
    let mut twin = Window {
        settings: window.settings.clone(),
        notices: Vec::new(),
        made: 0,
        said: Vec::new(),
    };
    let (mut hand, mut wrong) = (0, Vec::new());
    for _ in 0..2 + numbers.below(5) {
        window.step(&mut numbers);
        if numbers.below(2) == 0 {
            change_by_hand(&mut window, &mut twin, &mut numbers);
            hand += 1;
        }
        let offered = window.offered();
        if numbers.below(3) == 0 && !offered.is_empty() {
            let index = offered[numbers.below(offered.len())];
            wrong.extend(undo_and_look(&mut window, index).1);
        }
    }
    let mut refused = 0;
    while !window.notices.is_empty() && refused < 20 {
        let offered = window.offered();
        let mut worked = false;
        if !offered.is_empty() {
            let index = offered[numbers.below(offered.len())];
            let (did, other) = undo_and_look(&mut window, index);
            worked = did;
            wrong.extend(other);
        }
        refused = if worked { 0 } else { refused + 1 };
    }
    wrong.extend(differing(
        "",
        &held(&window.settings),
        &held(&twin.settings),
    ));
    let wrong = (!wrong.is_empty()).then_some((window.said, wrong));
    (hand, wrong)
}

#[test]
fn changes_by_hand_in_between_stay_and_everything_else_comes_back() {
    look_at((0..12).collect(), run_by_hand);
}

/// As many of these runs as one likes, by `FROM` and `SEEDS` as above.
#[test]
#[ignore = "takes minutes; the test above runs some of them"]
fn changes_by_hand_in_between_stay_over_many_runs() {
    let number = |name: &str| std::env::var(name).ok().and_then(|n| n.parse::<u64>().ok());
    let from = number("FROM").unwrap_or(0);
    let seeds = (from..from + number("SEEDS").unwrap_or(1500)).collect();
    look_at(seeds, run_by_hand);
}
