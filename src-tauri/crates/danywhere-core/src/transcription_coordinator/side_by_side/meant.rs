//! Where the new flow is meant to differ from today's: each difference with
//! its reason, the shortest sequence that shows it ([`sequences`]) and the
//! places where it may show ([`places`]). A difference at another place is a
//! mistake. The places are read off what goes in, the workflow and what
//! today's flow does, never off what the new one does. 27 to 30 have no place,
//! and 5 says which keys too: the cause and what exactly may differ is in [`exact`](super::exact).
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

use super::exact::main_key;
use super::play::{Moment, Of};
use super::{Event, Recorded, Seen, Setup, What};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::workflow::{Action, Kept, KeptWorkflows, On, REST};

/// Today a press within this of another counts for nothing.
const BOUNCES_MS: u64 = 30;
/// Today a release waits this long.
const WAITS_MS: u64 = 50;
/// A release that comes late is reported right before the next press of its
/// main key.
const AT_ONCE_MS: u64 = 1;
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

pub(super) const MEANT: [Meant; 25] = [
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
        name: "the lost release of a key, while nothing is recorded, or of an end key before the next dictation",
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
        nr: "27",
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
        name: "a key still down after a cancel",
        today: "it is the app's in front again at once, where the workflow has no use for it",
        then: "it stays taken until it goes up, so that its release is heard",
    },
    Meant {
        nr: "19",
        name: "a recording begun at a release that is cancelled, doesn't open, or goes on in another profile",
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
    Meant {
        nr: "31",
        name: "the start key's release, reported late in an instruction, and an end key on it at that moment",
        today: "the end key does nothing: the start key counts as held on",
        then: "it ends the recording",
    },
    Meant {
        nr: "32",
        name: "the instruction's key right after the release of the key whose start had waited",
        today: "the instruction ends as soon as it began: that release still counts",
        then: "it goes on until its end key",
    },
    Meant {
        nr: "33",
        name: "another combination on the key that is down in a recording",
        today: "it is the app's in front",
        then: "it is taken: it can only come where nobody heard that key go up",
    },
    Meant {
        nr: "34",
        name: "a start key pressed right after another key's release",
        today: "the start is lost: that release hasn't counted yet",
        then: "it begins, as asked for",
    },
    Meant {
        nr: "28",
        name: "a state that waits only for a release",
        today: "no key does anything until that key is up",
        then: "the keys of the state behind it work already, so that a quick next one isn't lost",
    },
    Meant {
        nr: "29",
        name: "a key that ended a dictation, or was down as it ended, until its release is heard",
        today: "it is the app's in front again at once, where the workflow has no use for it",
        then: "it stays taken until it goes up, or the app would get its repeats",
    },
    Meant {
        nr: "30",
        name: "a dictation begun by a command or a service that no key ends",
        today: "\"Insert\" isn't offered",
        then: "it is offered",
    },
];

pub(super) fn of_nr(nr: &str) -> Option<&'static Meant> {
    MEANT.iter().find(|one| one.nr == nr)
}

/// Where a difference between the two flows may show, of one sequence.
pub(super) struct Places(Vec<Place>);

impl Places {
    /// `today`: what today's flow made of `events`.
    pub(super) fn of(setup: &Setup, events: &[Event], today: &[Moment]) -> Self {
        Self(places(setup, events, today))
    }

    /// As which of [`MEANT`] a difference at event `at` may count.
    pub(super) fn meant(&self, at: usize, of: Of) -> Option<&'static Meant> {
        let fits = |place: &&Place| {
            place.nr != "5" && place.of.is_none_or(|one| one == of) && place.events.contains(&at)
        };
        // What came last before it says most about it.
        let last = self
            .0
            .iter()
            .filter(fits)
            .max_by_key(|one| one.events.start);
        last.and_then(|place| of_nr(place.nr))
    }

    /// Whether other keys may be taken at event `at` as 5 has it, where
    /// today's flow then `records`: during a recording, or while a start
    /// waits.
    pub(super) fn during_a_recording(&self, at: usize, records: bool) -> bool {
        // Which keys are taken once a recording is over is no matter of 5.
        let over = |place: &&Place| records || place.after_the_end;
        let mut fives = self.0.iter().filter(|place| place.nr == "5");
        fives.any(|place| place.events.contains(&at) && over(&place))
    }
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
pub(super) fn workflow(setup: &Setup, layer: &str) -> std::sync::Arc<Kept> {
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
    let same = |one: &&crate::settings::ShortcutBinding| {
        crate::key_sides::identical_press(&one.current_binding, keys)
    };
    let binding = setup.app.registered.values().find(same);
    binding.is_some_and(|one| setup.app.holds_back(one).is_some())
        && kept.made.workflow.exits.iter().any(|exit| {
            let mut steps = exit.steps.iter();
            exit.on == On::Press
                && exit.from == crate::workflow::REST
                && exit.keys.as_deref().is_some_and(|one| one.trim() == keys)
                && steps.any(|step| step.action == Action::StartRecording)
        })
}

/// Whether some box at the release of `keys` ends a recording.
pub(super) fn ends_at_release(kept: &Kept, keys: &str) -> bool {
    kept.made.workflow.exits.iter().any(|exit| {
        let own = exit.keys.as_deref();
        let mut steps = exit.steps.iter();
        exit.on == On::Release
            && own.is_some_and(|one| main_key(one) == main_key(keys))
            && steps.any(|step| step.action == Action::StopRecording)
    })
}

/// Whether a box at the press of `keys`, that very combination, begins a
/// recording in some state, or only leads into another state.
fn starts_or_switches(kept: &Kept, keys: &str) -> (bool, bool) {
    let mut found = (false, false);
    for exit in &kept.made.workflow.exits {
        let own = exit.keys.as_deref();
        if exit.on == On::Press && own.is_some_and(|one| one.trim() == keys) {
            let mut steps = exit.steps.iter();
            let begins =
                |action: &Action| matches!(action, Action::StartRecording | Action::StartSecret);
            found.0 |= steps.any(|step| begins(&step.action));
            found.1 |= exit.steps.is_empty();
        }
    }
    found
}

/// Whether a box at the press of `keys` goes on to the instruction.
fn instructs_at_a_press(kept: &Kept, keys: &str) -> bool {
    kept.made.workflow.exits.iter().any(|exit| {
        let mut steps = exit.steps.iter();
        exit.on == On::Press
            && exit
                .keys
                .as_deref()
                .is_some_and(|one| main_key(one) == main_key(keys))
            && steps.any(|step| step.action == Action::StartInstruction)
    })
}

/// Whether a box at the press of `keys` ends a recording, by that very
/// combination.
fn ends_at_a_press(kept: &Kept, keys: &str) -> bool {
    kept.made.workflow.exits.iter().any(|exit| {
        let mut steps = exit.steps.iter();
        exit.on == On::Press
            && exit.keys.as_deref().is_some_and(|one| one.trim() == keys)
            && steps.any(|step| step.action == Action::StopRecording)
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
    // The key whose press began the recording that runs.
    let mut begun_with: Option<&str> = None;
    // A start asked for while the release before it hadn't counted: 34.
    let mut asked_early = false;
    // The state was switched at the very moment a release was told late: 34.
    let mut switched_late = false;
    // The key whose release began it.
    let mut begun_at: Option<&str> = None;
    // Whether that start had waited for the last dictation.
    let mut had_waited = false;
    // The keys whose release was lost, until they are pressed again.
    let mut lost: Vec<&str> = Vec::new();
    // The key that asked last for the start that waits.
    let mut asked_with: Option<&str> = None;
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
                if recorded.is_none() && at_work > 0 {
                    waits = true;
                    asked_with = Some(keys);
                }
                let let_go = events[..nr].last().and_then(|last| match &last.what {
                    What::Release(up) if up != keys => Some((up, event.at - last.at)),
                    _ => None,
                });
                let (starts, switches) = starts_or_switches(&workflow(setup, layer), keys);
                if recorded.is_none() && starts {
                    asked_early = at_work > 0 && let_go.is_some_and(|(_, ago)| ago < WAITS_MS);
                    let theirs = Seen::ToApp(keys.clone());
                    let lost = of_event(nr).any(|moment| moment.seen.contains(&theirs));
                    if std::mem::take(&mut switched_late) && lost {
                        add("34", Some(Of::Dictation), nr..nr + 1);
                        add("34", Some(Of::Said), nr..end);
                        add("34", Some(Of::Keys), nr..end);
                    }
                }
                let on_it = |up: &str| main_key(up) == main_key(keys);
                switched_late |=
                    switches && let_go.is_some_and(|(up, ago)| on_it(up) && ago <= AT_ONCE_MS);
                // An end key on the key whose release was lost: today it ends
                // at its second press, or never.
                let of = workflow(setup, layer);
                let on_a_lost_one = lost.iter().any(|one| main_key(one) == main_key(keys));
                if on_a_lost_one && recorded.is_some() && ends_at_a_press(&of, keys) {
                    add("4", None, nr..nr + 2);
                }
                lost.retain(|one| main_key(one) != main_key(keys));
                let close = |other: &&Event| {
                    matches!(other.what, What::Press(_)) && event.at - other.at < BOUNCES_MS
                };
                if events[..nr].iter().rev().take(4).any(|one| close(&one)) {
                    add("7", None, nr..end);
                }
                let just_up = |event: &Event| matches!(&event.what, What::Release(up) if main_key(up) == main_key(keys));
                let last = events[..nr].iter().rfind(|one| just_up(one));
                let apart = last.map(|last| event.at - last.at);
                let soon = events[..nr].last().is_some_and(|last| {
                    let start = begun_with.map(|keys| What::Release(keys.to_string()));
                    Some(&last.what) == start.as_ref() && event.at - last.at < WAITS_MS
                });
                if recorded == Some(Recorded::Text)
                    && had_waited
                    && soon
                    && instructs_at_a_press(&workflow(setup, layer), keys)
                {
                    add("32", None, nr..nr + 1);
                }
                let since_the_start = begun_with.is_some_and(|start: &str| {
                    let late = nr > 0 && last.is_some_and(|last| *last == events[nr - 1]);
                    let on_it = start != keys && main_key(start) == main_key(keys);
                    late && on_it && !down.iter().any(|(one, _)| *one == start)
                });
                if recorded == Some(Recorded::Instruction)
                    && since_the_start
                    && apart.is_some_and(|apart| apart <= AT_ONCE_MS)
                    && ends_at_a_press(&workflow(setup, layer), keys)
                {
                    add("31", None, nr..nr + 2);
                }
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
                    // Its press did nothing, whoever had it, and a box waits
                    // for its release.
                    let theirs = Seen::ToApp(keys.clone());
                    let mut seen = of_event(pressed).flat_map(|moment| &moment.seen);
                    let of = workflow(setup, layer);
                    let mut exits = of.made.workflow.exits.iter();
                    let waits = exits.any(|exit| {
                        let own = exit.keys.as_deref();
                        exit.on == On::Release
                            && own.is_some_and(|one| main_key(one) == main_key(keys))
                    });
                    let stands = |one: &Moment| (one.circle, one.stands.records);
                    let after = of_event(pressed).next_back().map(stands);
                    let was = before(pressed).map_or((REST, None), stands);
                    let stayed = after == Some(was);
                    if waits && stayed && seen.all(|one| *one == theirs) {
                        add("8", None, nr..nr + 1);
                    }
                }
            }
            What::ReleaseLost(keys) => {
                // The key that ended a dictation, pressed again in one begun
                // since.
                let ended = down.iter().any(|(one, pressed)| {
                    let mut seen = of_event(*pressed).flat_map(|moment| &moment.seen);
                    one == keys && seen.any(|one| matches!(one, Seen::Ends(_)))
                });
                let pressed = down.iter().any(|(one, _)| one == keys);
                down.retain(|(one, _)| one != keys);
                lost.push(keys);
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
                if let Some(again) = again.filter(|again| ended && records(*again).is_some()) {
                    let mut since = (nr + 1..again).flat_map(of_event);
                    let begins = |one: &Seen| matches!(one, Seen::Begins(_));
                    if since.any(|moment| moment.seen.iter().any(begins)) {
                        add("4", None, again..end);
                    }
                }
            }
            What::Profile(front) => {
                layer = front.unwrap_or(DEFAULT_PROFILE_ID);
                // The state that waits for that release is none of the other's.
                let of = workflow(setup, layer);
                let there = begun_at.is_some_and(|keys| starts_at_release(&of, keys));
                if at_a_release && recorded.is_some() && !there {
                    add("19", None, nr..end);
                }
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
            What::Finished | What::Failed => {
                at_work = at_work.saturating_sub(1);
                let begins = |one: &Seen| matches!(one, Seen::Begins(_));
                let begun = of_event(nr).any(|moment| moment.seen.iter().any(begins));
                if std::mem::take(&mut asked_early) && !begun {
                    add("34", Some(Of::Dictation), nr..nr + 1);
                    add("34", Some(Of::Said), nr..end);
                    add("34", Some(Of::Keys), nr..end);
                }
                // It asked for a start, and holds nothing any more.
                let gone = asked_with.filter(|keys| waits && lost.contains(keys));
                let kept = workflow(setup, layer);
                if gone.is_some_and(|keys| ends_at_release(&kept, keys)) {
                    add("4", None, nr..nr + 1);
                }
            }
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
            begun_at = match &event.what {
                What::Release(keys) => Some(keys),
                _ => None,
            };
            had_waited = matches!(event.what, What::Finished | What::Failed);
            begun_with = match &event.what {
                What::Press(keys) => Some(keys),
                What::Finished | What::Failed => asked_with,
                _ => None,
            };
            if at_a_release {
                // Where a cancel leads is no state that waits for a release.
                add("19", Some(Of::Said), nr..end);
            }
        }
        if waits {
            waits_at.push(nr);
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
