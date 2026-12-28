//! Where the new flow is meant to differ from today's: each difference with
//! its reason, the shortest sequence that shows it ([`sequences`]) and the
//! places where it may show ([`places`]). A difference at another place is a
//! mistake. The places are read off what goes in, the workflow and what
//! today's flow does, never off what the new one does.
//!
//! The numbers are those of the list the user was told. 2 (the hold time
//! counting anew at a change of the app) and 6 (a workflow with an error) were
//! struck off it when today's flow, played, turned out to do the same, 10 (the instruction's
//! key with a modifier nothing holds down) when it was to stay as today; the new one does as
//! today at 12 (the release of the instruction's key) and 14 (that key held
//! while a dictation is worked on). 16, 19, 20 and 21 are mistakes of
//! today's flow this comparison found.
//!
//! What today does in each of them is held in `side_by_side/meant.txt`.
//!
//! [`sequences`]: super::sequences

use super::play::{Moment, Of};
use super::{Event, Recorded, Seen, Setup, What};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::workflow::{Action, Kept, KeptWorkflows, On};

/// Today a press within this of another counts for nothing.
const BOUNCES_MS: u64 = 30;
/// Today a release waits this long.
const WAITS_MS: u64 = 50;
/// A press sooner than this after the key's release is a bounce for the new
/// flow too.
const STILL_BOUNCES_MS: u64 = 15;

/// A difference that is meant.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Meant {
    /// Its number on the list the user was told, or a letter where it has none
    /// known here.
    pub nr: &'static str,
    pub name: &'static str,
    pub today: &'static str,
    pub then: &'static str,
}

pub(super) const MEANT: [Meant; 18] = [
    Meant {
        nr: "1",
        name: "a start at a release while the last dictation is worked on",
        today: "it is lost",
        then: "it waits, and records once the last dictation is worked through",
    },
    Meant {
        nr: "3",
        name: "another app whose workflow has no such recording",
        today: "that profile's lists of keys decide",
        then: "the workflow the recording began in decides until it is over",
    },
    Meant {
        nr: "4",
        name: "the lost release of a key, while nothing is recorded",
        today: "its next press counts as the system's repeat and does nothing",
        then: "the release comes first, then the press does what it does",
    },
    Meant {
        nr: "5",
        name: "a key that does nothing now, during a recording or while a start waits",
        today: "every key that does something in some recording is taken from the app in front",
        then: "only those that do something now; the others reach the app",
    },
    Meant {
        nr: "7",
        name: "two keys at once",
        today: "for 30 ms after a press no other counts; a release waits 50 ms whatever follows",
        then: "each key bounces for itself, and another key's press settles a release",
    },
    Meant {
        nr: "8",
        name: "a key without a box that is still down",
        today: "it counts as down, and its release may do something in the next state",
        then: "it is the app's in front, and so is its release",
    },
    Meant {
        nr: "G",
        name: "a key held whose release ends nothing",
        today: "it is said to hold the recording",
        then: "the recording is said to run on by itself, as it does",
    },
    Meant {
        nr: "9",
        name: "a hold key held back on macOS whose box begins a recording that shows",
        today: "the lists hold it back: it records unseen until its hold time passed",
        then: "it shows at once, as drawn, and a tap doesn't drop it",
    },
    Meant {
        nr: "11",
        name: "an end key with the modifier of the key that holds the recording",
        today: "the lists say which of the two ends it is",
        then: "the box of that very combination goes first",
    },
    Meant {
        nr: "15",
        name: "a key still down after a cancel, or after the end by another",
        today: "it is the app's in front again at once, where the workflow has no use for it",
        then: "it stays taken until it goes up, so that its release is heard",
    },
    Meant {
        nr: "19",
        name: "a recording begun at a release that is cancelled, or doesn't open",
        today: "back in the state that waits for that release: no key does anything any more",
        then: "back in the last state in which nothing was recorded and no key was down",
    },
    Meant {
        nr: "20",
        name: "something in the flow breaks while a dictation is worked on",
        today: "the end of that dictation ends the next recording for the coordinator alone",
        then: "each end carries its dictation's number; another's counts for nothing",
    },
    Meant {
        nr: "16",
        name: "a secret recording held on, with no box that shows it or drops it",
        today: "it records on unseen once the key is up",
        then: "it is dropped when its key goes up, and the app in front gets the key",
    },
    Meant {
        nr: "18",
        name: "the same key again within 50 ms of its release",
        today: "the second press is taken for a bounce and lost",
        then: "from 15 ms on it is a press, unless the release ends a recording",
    },
    Meant {
        nr: "24",
        name: "the same key again within 15 ms of a release that ended no recording",
        today: "it is a press of its own",
        then: "it is a bounce, and the key never went up",
    },
    Meant {
        nr: "21",
        name: "a modifier goes up first, and the system reports the key still down as pressed",
        today: "that is a press of the key with the modifiers left, and may begin a recording",
        then: "a key is pressed again only once it went up itself",
    },
    Meant {
        nr: "17",
        name: "a box at the hold time that goes on to the instruction",
        today: "it does nothing",
        then: "it is done once the hold time passed, counted from when the recording began",
    },
    Meant {
        nr: "13",
        name: "a recording that begins at a release",
        today: "at once",
        then: "after the wait of a release",
    },
];

/// As which of [`MEANT`] a difference at event `at` may count, where today's
/// flow then `records`; `today`: what that made of `events`.
pub(super) fn meant(
    setup: &Setup,
    events: &[Event],
    today: &[Moment],
    (at, records): (usize, bool),
    of: Of,
) -> Option<&'static Meant> {
    let of_nr = |nr: &str| MEANT.iter().find(|one| one.nr == nr);
    let places = places(setup, events, today);
    let fits = |place: &&Place| place.of.is_none_or(|one| one == of) && place.events.contains(&at);
    // What came last before it says most about it.
    // Which keys are taken once a recording is over is no matter of 5.
    let over = |place: &&Place| place.nr != "5" || records || place.after_the_end;
    let fitting = places.iter().filter(fits).filter(over);
    let last = fitting.max_by_key(|place| place.events.start);
    last.and_then(|place| of_nr(place.nr))
}

/// Where a difference may begin: at one of `events`.
struct Place {
    nr: &'static str,
    of: Option<Of>,
    events: std::ops::Range<usize>,
    /// Also where nothing is recorded any more.
    after_the_end: bool,
}

/// The workflow of `layer`, by its id.
fn workflow(setup: &Setup, layer: &str) -> std::sync::Arc<Kept> {
    if let Some(kept) = setup.app.fresh.get(layer) {
        return kept.clone();
    }
    let settings = &setup.settings;
    let own = settings.profiles.iter().find(|one| one.id == layer);
    let keys = crate::app_profiles::with_values(settings, own.map(|one| &one.values));
    KeptWorkflows::default().of(&keys, setup.platform, setup.library)
}

fn has(kept: &Kept, action: &Action) -> bool {
    let mut exits = kept.made.workflow.exits.iter();
    exits.any(|exit| exit.steps.iter().any(|step| step.action == *action))
}

fn main_key(keys: &str) -> &str {
    keys.rsplit('+').next().unwrap_or(keys).trim()
}

/// Whether a box at the release of `keys` begins a recording.
fn starts_at_release(kept: &Kept, keys: &str) -> bool {
    kept.made.workflow.exits.iter().any(|exit| {
        exit.on == On::Release
            && exit
                .keys
                .as_deref()
                .is_some_and(|one| main_key(one) == main_key(keys))
            && exit.steps.iter().any(|step| {
                matches!(
                    step.action,
                    Action::StartRecording | Action::StartSecret | Action::StartInstruction
                )
            })
    })
}

/// Whether handy-keys holds `keys` back on macOS by its name in the lists,
/// though its box begins a recording that shows.
fn shows_though_held_back(setup: &Setup, kept: &Kept, keys: &str) -> bool {
    use crate::settings::KeyboardImplementation::HandyKeys;
    let holds = |one: &crate::end_keys::EndKey| crate::key_sides::same_press(&one.shortcut, keys);
    setup.platform == crate::append_text::KeyPlatform::Macos
        && setup.library == HandyKeys
        && setup.settings.hold_keys.iter().any(holds)
        && kept.made.workflow.exits.iter().any(|exit| {
            let mut steps = exit.steps.iter();
            exit.on == On::Press
                && exit.from == crate::workflow::REST
                && exit.keys.as_deref().is_some_and(|one| one.trim() == keys)
                && steps.any(|step| step.action == Action::StartRecording)
        })
}

/// Whether some box at the release of `keys` ends or drops a recording.
fn ends_at_release(kept: &Kept, keys: &str) -> bool {
    kept.made.workflow.exits.iter().any(|exit| {
        let own = exit.keys.as_deref();
        let mut steps = exit.steps.iter();
        exit.on == On::Release
            && own.is_some_and(|one| main_key(one) == main_key(keys))
            && steps.any(|step| {
                matches!(
                    step.action,
                    Action::StopRecording | Action::DiscardRecording
                )
            })
    })
}

/// Whether a box at the hold time of `keys` goes on to the instruction.
fn instructs_once_held(kept: &Kept, keys: &str) -> bool {
    kept.made.workflow.exits.iter().any(|exit| {
        exit.on == On::Time
            && exit
                .keys
                .as_deref()
                .is_some_and(|one| main_key(one) == main_key(keys))
            && exit
                .steps
                .iter()
                .any(|step| step.action == Action::StartInstruction)
    })
}

/// Whether a press of `keys` is one no box names as it is, though one names
/// its main key with fewer modifiers, and a key of `held` was pressed with one
/// of its modifiers.
fn by_another_combination(kept: &Kept, keys: &str, held: &[&str]) -> bool {
    let modifiers = |keys: &str| -> Vec<String> {
        let mut parts: Vec<String> = keys.split('+').map(str::to_string).collect();
        parts.pop();
        parts
    };
    let own = modifiers(keys);
    let boxes = kept.made.workflow.exits.iter();
    let named = boxes.filter(|exit| exit.on == On::Press);
    let fewer = named.filter_map(|exit| exit.keys.as_deref()).any(|one| {
        let its = modifiers(one);
        main_key(one) == main_key(keys)
            && its.len() < own.len()
            && its.iter().all(|modifier| own.contains(modifier))
    });
    let shared = held
        .iter()
        .any(|one| modifiers(one).iter().any(|modifier| own.contains(modifier)));
    fewer && shared
}

fn places(setup: &Setup, events: &[Event], today: &[Moment]) -> Vec<Place> {
    let mut places = Vec::new();
    let mut waits_at = Vec::new();
    let mut add = |nr: &'static str, of: Option<Of>, events: std::ops::Range<usize>| {
        places.push(Place {
            nr,
            of,
            events,
            after_the_end: false,
        })
    };
    let end = events.len();
    let of_event = |nr: usize| today.iter().filter(move |moment| moment.event == nr);
    let before = |nr: usize| today.iter().rfind(move |moment| moment.event < nr);
    let records = |nr: usize| before(nr).and_then(|moment| moment.stands.records);
    let mut layer = DEFAULT_PROFILE_ID;
    let mut at_work = 0usize;
    // The keys down, each with the number and the moment of its press.
    let mut down: Vec<(&str, usize)> = Vec::new();
    // Whether the recording that runs began at a release.
    let mut at_a_release = false;
    // Whether a key asked for a start while the last dictation is worked on.
    let mut waits = false;
    for (nr, event) in events.iter().enumerate() {
        let recorded = records(nr);
        let asks = recorded.is_none() && at_work > 0 && matches!(event.what, What::Press(_));
        if recorded.is_some()
            || waits
            || asks
            || of_event(nr).any(|moment| moment.stands.records.is_some())
        {
            add("5", Some(Of::Keys), nr..nr + 1);
        }
        match &event.what {
            What::Press(keys) => {
                waits |= recorded.is_none() && at_work > 0;
                let close = |other: &&Event| {
                    matches!(other.what, What::Press(_)) && event.at - other.at < BOUNCES_MS
                };
                if events[..nr].iter().rev().take(4).any(|one| close(&one)) {
                    add("7", None, nr..end);
                }
                let just_up = |event: &Event| matches!(&event.what, What::Release(up) if main_key(up) == main_key(keys));
                let last = events[..nr].iter().rfind(|one| just_up(one));
                let apart = last.map(|last| event.at - last.at);
                let same = last.is_some_and(|last| last.what == What::Release(keys.clone()));
                match apart {
                    Some(..STILL_BOUNCES_MS) if same => add("24", None, nr..end),
                    Some(..STILL_BOUNCES_MS) => {}
                    Some(STILL_BOUNCES_MS..WAITS_MS) => {
                        add("18", None, nr.saturating_sub(1)..end);
                    }
                    _ => {}
                }
                let still =
                    |(one, _): &(&str, usize)| *one != keys && main_key(one) == main_key(keys);
                if down.iter().any(still) {
                    add("21", None, nr..end);
                }
                // Its release was lost, as a report of the rules has it.
                let again = down.iter().any(|(one, _)| one == keys);
                if again && recorded.is_none() {
                    add("4", None, nr..end);
                }
                if recorded.is_some() {
                    let of = workflow(setup, layer);
                    let held: Vec<&str> = down.iter().map(|(one, _)| *one).collect();
                    // It shows at once, or never.
                    if by_another_combination(&of, keys, &held) {
                        add("11", None, nr..nr + 2);
                    }
                }
                let of = workflow(setup, layer);
                if recorded.is_none() && shows_though_held_back(setup, &of, keys) {
                    add("9", None, nr..end);
                }
                if !ends_at_release(&of, keys) {
                    let same =
                        |event: &Event| matches!(&event.what, What::Release(up) if up == keys);
                    let up = events[nr..].iter().position(same);
                    add(
                        "G",
                        Some(Of::Said),
                        nr..up.map_or(end, |after| nr + after + 1),
                    );
                }
                if instructs_once_held(&workflow(setup, layer), keys) {
                    add("17", None, nr..end);
                }
                down.push((keys, nr));
            }
            What::Release(keys) => {
                let next = events.get(nr + 1);
                if next.is_some_and(|next| next.at - event.at < WAITS_MS) {
                    // Nothing says so before the longer of the two waits is over.
                    let over = |next: &Event| next.at - event.at >= WAITS_MS;
                    let after = events[nr..].iter().position(over);
                    add("7", None, nr..after.map_or(end, |after| nr + after));
                    let mut seen = of_event(nr).flat_map(|moment| &moment.seen);
                    if seen.any(|one| matches!(one, Seen::Begins(_))) {
                        add("13", None, nr..end);
                    }
                }
                if at_work > 0 && starts_at_release(&workflow(setup, layer), keys) {
                    add("1", None, nr..end);
                }
                let last = of_event(nr).next_back();
                if last.is_some_and(|moment| moment.stands.records == Some(Recorded::Secret)) {
                    add("16", None, nr..end);
                }
                if let Some(at) = down.iter().rposition(|(one, _)| one == keys) {
                    let (_, pressed) = down.remove(at);
                    let theirs = |moment: &Moment| moment.seen.contains(&Seen::ToApp(keys.clone()));
                    if of_event(pressed).any(theirs) {
                        add("8", None, nr..nr + 1);
                    }
                }
            }
            What::ReleaseLost(keys) => {
                let pressed = down.iter().any(|(one, _)| one == keys);
                down.retain(|(one, _)| one != keys);
                let again = events[nr..]
                    .iter()
                    .position(|event| matches!(&event.what, What::Press(again) if again == keys));
                // While something is recorded the key counts as held on, as
                // today.
                let again = again.map(|after| nr + after);
                let quiet = again.filter(|again| pressed && records(*again).is_none());
                if let Some(again) = quiet {
                    add("4", None, again..end);
                }
            }
            What::Profile(front) => {
                layer = front.unwrap_or(DEFAULT_PROFILE_ID);
                if let Some(what) = recorded {
                    let over = (nr..end).find(|at| {
                        of_event(*at)
                            .next_back()
                            .is_some_and(|one| one.stands.records.is_none())
                    });
                    let other = workflow(setup, layer);
                    let same = match what {
                        Recorded::Secret => has(&other, &Action::StartSecret),
                        Recorded::Text => true,
                        Recorded::Instruction => has(&other, &Action::StartInstruction),
                    };
                    if !same {
                        add("3", None, nr..over.map_or(end, |over| over + 1));
                    }
                }
            }
            What::Escape | What::Cancel if at_a_release && recorded.is_some() => {
                add("19", None, nr..end);
            }
            What::Escape | What::Cancel if !down.is_empty() => {
                let up = events[nr..].iter().rposition(|event| {
                    matches!(&event.what, What::Release(keys) if down.iter().any(|(one, _)| one == keys))
                });
                add(
                    "15",
                    Some(Of::Keys),
                    nr..up.map_or(end, |after| nr + after + 1),
                );
            }
            What::Breaks => add("20", None, nr..end),
            What::Finished | What::Failed => at_work = at_work.saturating_sub(1),
            _ => {}
        }
        if matches!(event.what, What::Release(_)) {
            let mut seen = of_event(nr).flat_map(|moment| &moment.seen);
            if seen.any(|one| matches!(one, Seen::NotOpened)) {
                add("19", None, nr..end);
            }
        }
        if of_event(nr).any(|moment| moment.seen.iter().any(|one| matches!(one, Seen::Begins(_)))) {
            at_a_release = matches!(event.what, What::Release(_));
            if at_a_release {
                // Where a cancel leads is no state that waits for a release.
                add("19", Some(Of::Said), nr..end);
            }
        }
        if waits {
            waits_at.push(nr);
        }
        let mut over = of_event(nr).flat_map(|moment| &moment.seen);
        if !down.is_empty() && over.any(|one| matches!(one, Seen::Ends(_))) {
            let up = events[nr..].iter().rposition(|event| {
                matches!(&event.what, What::Release(keys) if down.iter().any(|(one, _)| one == keys))
            });
            let until = up.map_or(end, |after| nr + after + 1);
            add("15", Some(Of::Keys), nr..until);
        }
        let ended = of_event(nr).flat_map(|moment| &moment.seen);
        at_work += ended.filter(|one| matches!(one, Seen::Ends(_))).count();
        waits &= at_work > 0;
    }
    for place in &mut places {
        place.after_the_end = waits_at.contains(&place.events.start);
    }
    places
}
