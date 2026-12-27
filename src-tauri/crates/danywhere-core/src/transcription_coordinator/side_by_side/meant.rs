//! Where the new flow is meant to differ from today's: each difference with
//! its reason, the shortest sequence that shows it ([`sequences`]) and the
//! places where it may show ([`Meant::at`]). A difference at another place
//! is a mistake. The places are read off what goes in, the workflow and what
//! today's flow does, never off what the new one does.
//!
//! What today does in each of them is held in `side_by_side/meant.txt`.
//!
//! [`sequences`]: super::sequences

use super::play::{Moment, Of};
use super::{Event, Recorded, Seen, Setup, What, HOLD_MS};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::workflow::{Action, Kept, KeptWorkflows, On, Workflow};

/// Today a press within this of another counts for nothing.
const BOUNCES_MS: u64 = 30;
/// Today a release waits this long.
const WAITS_MS: u64 = 50;

/// A difference that is meant.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Meant {
    pub nr: u8,
    pub name: &'static str,
    pub today: &'static str,
    pub then: &'static str,
}

pub(super) const MEANT: [Meant; 11] = [
    Meant {
        nr: 1,
        name: "a start at a release while the last dictation is worked on",
        today: "it is lost",
        then: "it waits, and records once the last dictation is worked through",
    },
    Meant {
        nr: 2,
        name: "another app right after a long hold",
        today:
            "the hold time counts anew from the change, so a release right after it ends nothing",
        then: "what is held stays held: the release ends the recording",
    },
    Meant {
        nr: 3,
        name: "another app whose workflow has no such recording",
        today: "that profile's lists of keys decide",
        then: "the workflow the recording began in decides until it is over",
    },
    Meant {
        nr: 4,
        name: "the lost release of a key, while nothing is recorded",
        today: "its next press counts as the system's repeat and does nothing",
        then: "the release comes first, then the press does what it does",
    },
    Meant {
        nr: 5,
        name: "a key that does nothing now, during a recording",
        today: "every key that does something in some recording is taken from the app in front",
        then: "only those that do something now; the others reach the app",
    },
    Meant {
        nr: 6,
        name: "a workflow with an error",
        today: "the lists of keys decide by rules of their own",
        then: "the workflow those lists make runs",
    },
    Meant {
        nr: 7,
        name: "two keys at once",
        today: "for 30 ms after a press no other counts; a release waits 50 ms whatever follows",
        then: "each key bounces for itself, and another key's press settles a release",
    },
    Meant {
        nr: 8,
        name: "a key without a box that is still down",
        today: "it counts as down, and its release may do something in the next state",
        then: "it is the app's in front, and so is its release",
    },
    Meant {
        nr: 9,
        name: "a start that shows, at a key the system holds back",
        today: "it records secretly until the hold time all the same, and a tap drops it",
        then: "it shows at once, as it is drawn, and a tap drops nothing",
    },
    Meant {
        nr: 10,
        name: "a recording begun at a release that is cancelled, or doesn't open",
        today: "back in the state that waits for that release: no key does anything any more",
        then: "back in the last state in which nothing was recorded and no key was down",
    },
    Meant {
        nr: 11,
        name: "something in the flow breaks while a dictation is worked on",
        today: "the end of that dictation ends the next recording for the coordinator alone",
        then: "each end carries its dictation's number; another's counts for nothing",
    },
];

/// As which of [`MEANT`] a difference at event `at` may count; `today`:
/// what today's flow made of `events`.
pub(super) fn meant(
    setup: &Setup,
    events: &[Event],
    today: &[Moment],
    at: usize,
    of: Of,
) -> Option<&'static Meant> {
    let of_nr = |nr: u8| MEANT.iter().find(|one| one.nr == nr);
    let places = places(setup, events, today);
    let fits = |place: &&Place| place.of.is_none_or(|one| one == of) && place.events.contains(&at);
    places.iter().find(fits).and_then(|place| of_nr(place.nr))
}

/// Where a difference may begin: at one of `events`.
struct Place {
    nr: u8,
    of: Option<Of>,
    events: std::ops::Range<usize>,
}

/// The workflow of `layer`, by its id.
fn workflow(setup: &Setup, layer: &str) -> std::sync::Arc<Kept> {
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

/// Whether a box at the press of `keys` begins a recording that shows.
fn starts_openly(kept: &Kept, keys: &str) -> bool {
    kept.made.workflow.exits.iter().any(|exit| {
        exit.on == On::Press
            && exit
                .keys
                .as_deref()
                .is_some_and(|one| crate::key_sides::identical_press(one, keys))
            && exit
                .steps
                .iter()
                .any(|step| step.action == Action::StartRecording)
    })
}

/// Whether the defaults' stored workflow has a step this version doesn't
/// know, and so doesn't run.
fn has_an_error(setup: &Setup) -> bool {
    let values = setup.settings.default_values.as_ref();
    let stored = values.and_then(|values| values.workflow.as_ref());
    let workflow = stored.and_then(|stored| Workflow::from_json(stored).ok());
    workflow.is_some_and(|workflow| {
        let mut steps = workflow.exits.iter().flat_map(|exit| &exit.steps);
        steps.any(|step| matches!(step.action, Action::Unknown(_)))
    })
}

fn places(setup: &Setup, events: &[Event], today: &[Moment]) -> Vec<Place> {
    let mut places = Vec::new();
    let mut add = |nr: u8, of: Option<Of>, events: std::ops::Range<usize>| {
        places.push(Place { nr, of, events })
    };
    let end = events.len();
    let of_event = |nr: usize| today.iter().filter(move |moment| moment.event == nr);
    let before = |nr: usize| today.iter().rfind(move |moment| moment.event < nr);
    let records = |nr: usize| before(nr).and_then(|moment| moment.stands.records);
    let mut layer = DEFAULT_PROFILE_ID;
    let mut at_work = 0usize;
    // The keys down, each with the number and the moment of its press.
    let mut down: Vec<(&str, usize)> = Vec::new();
    // What became of the last change of the profile during a recording.
    let mut held_at_change: Option<(&str, u64)> = None;
    if has_an_error(setup) {
        add(6, None, 0..end);
    }
    // Whether the recording that runs began at a release.
    let mut at_a_release = false;
    for (nr, event) in events.iter().enumerate() {
        let recorded = records(nr);
        if recorded.is_some() || of_event(nr).any(|moment| moment.stands.records.is_some()) {
            add(5, Some(Of::Keys), nr..nr + 1);
        }
        match &event.what {
            What::Press(keys) => {
                let close = |other: &&Event| {
                    matches!(other.what, What::Press(_)) && event.at - other.at < BOUNCES_MS
                };
                if events[..nr].iter().rev().take(4).any(|one| close(&one)) {
                    add(7, None, nr..end);
                }
                // Its release was lost, as a report of the rules has it.
                let again = down.iter().any(|(one, _)| one == keys);
                if again && recorded.is_none() {
                    add(4, None, nr..end);
                }
                let mut seen = of_event(nr).flat_map(|moment| &moment.seen);
                if seen.any(|one| *one == Seen::Begins(Recorded::Secret))
                    && starts_openly(&workflow(setup, layer), keys)
                {
                    add(9, None, nr..end);
                }
                down.push((keys, nr));
            }
            What::Release(keys) => {
                let next = events.get(nr + 1);
                if next.is_some_and(|next| next.at - event.at < WAITS_MS) {
                    add(7, None, nr..nr + 2);
                }
                if at_work > 0 && starts_at_release(&workflow(setup, layer), keys) {
                    add(1, None, nr..end);
                }
                let long = |(held, at): &(&str, u64)| *held == keys && event.at - at < HOLD_MS;
                if held_at_change.as_ref().is_some_and(long) {
                    add(2, None, nr..end);
                }
                if let Some(at) = down.iter().rposition(|(one, _)| one == keys) {
                    let (_, pressed) = down.remove(at);
                    let theirs = |moment: &Moment| moment.seen.contains(&Seen::ToApp(keys.clone()));
                    if of_event(pressed).any(theirs) {
                        add(8, None, nr..nr + 1);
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
                    add(4, None, again..end);
                }
            }
            What::Profile(front) => {
                layer = front.unwrap_or(DEFAULT_PROFILE_ID);
                if let Some(what) = recorded {
                    let over = (nr..end).find(|at| {
                        of_event(*at)
                            .last()
                            .is_some_and(|one| one.stands.records.is_none())
                    });
                    let other = workflow(setup, layer);
                    let same = match what {
                        Recorded::Secret => has(&other, &Action::StartSecret),
                        Recorded::Text => true,
                        Recorded::Instruction => has(&other, &Action::StartInstruction),
                    };
                    if !same {
                        add(3, None, nr..over.map_or(end, |over| over + 1));
                    }
                    let long =
                        |(_, pressed): &&(&str, usize)| event.at - events[*pressed].at >= HOLD_MS;
                    held_at_change = down.iter().find(long).map(|(keys, _)| (*keys, event.at));
                }
            }
            What::Escape | What::Cancel if at_a_release && recorded.is_some() => {
                add(10, None, nr..end);
            }
            What::Breaks => add(11, None, nr..end),
            What::Finished | What::Failed => at_work = at_work.saturating_sub(1),
            _ => {}
        }
        if matches!(event.what, What::Release(_)) {
            let mut seen = of_event(nr).flat_map(|moment| &moment.seen);
            if seen.any(|one| matches!(one, Seen::NotOpened)) {
                add(10, None, nr..end);
            }
        }
        if of_event(nr).any(|moment| moment.seen.iter().any(|one| matches!(one, Seen::Begins(_)))) {
            at_a_release = matches!(event.what, What::Release(_));
        }
        let ended = of_event(nr).flat_map(|moment| &moment.seen);
        at_work += ended.filter(|one| matches!(one, Seen::Ends(_))).count();
    }
    places
}
