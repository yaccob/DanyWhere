//! The differences that are meant and change nothing about a dictation: each
//! is told by its cause and by what exactly differs at that moment, so that
//! the comparison goes on behind it and whatever else differs is found
//! ([`super::play::differences`]). Two more are told where the two go apart
//! for good ([`Exactly::from_there`]): a key that works already in a state that
//! waits for a release, by its cause alone, and an instruction's key only the
//! workflow has, beside a hold shortcut ([`cuts_by_its_box_alone`]).

use super::play::{Moment, Of};
use super::{Event, Recorded, Seen, Setup, What};
use crate::end_keys::EndKey;
use crate::key_sides::identical_press;
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::workflow::{Action, Exit, Kept, On, Workflow};

/// As which of [`super::meant::MEANT`] a difference counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Exactly {
    pub nr: &'static str,
    /// The two went apart there: what follows says nothing more.
    pub from_there: bool,
}

pub(super) fn main_key(keys: &str) -> &str {
    keys.rsplit('+').next().unwrap_or(keys).trim()
}

/// A modifier by its kind, or nothing for any other key.
fn modifier(key: &str) -> Option<&'static str> {
    let key = key.trim();
    let key = key.strip_suffix("_left").unwrap_or(key);
    match key.strip_suffix("_right").unwrap_or(key) {
        "ctrl" | "control" => Some("ctrl"),
        "alt" | "option" => Some("alt"),
        "shift" => Some("shift"),
        "command" | "cmd" | "super" | "win" => Some("super"),
        "fn" => Some("fn"),
        _ => None,
    }
}

/// The modifiers beside the main key of `keys`, by kind.
fn modifiers(keys: &str) -> Vec<&'static str> {
    let mut parts: Vec<&str> = keys.split('+').collect();
    parts.pop();
    parts.into_iter().filter_map(modifier).collect()
}

/// What the hands and the commands did up to an event, that one included.
#[derive(Default)]
struct Hands<'e> {
    down: Vec<&'e str>,
    /// The key this event let go of: until its release counted it is down.
    just_up: Option<&'e str>,
    /// Of the keys that ended a dictation, or were down as it ended, those
    /// whose release nobody heard since.
    since_the_end: Vec<&'e str>,
    /// The keys whose release was lost, until it is heard or they are pressed
    /// again.
    lost: Vec<&'e str>,
    /// The recording that runs was begun by a command or a service.
    by_a_command: bool,
    /// [`Self::just_up`] was one of [`Self::since_the_end`].
    up_since_the_end: bool,
    /// A key did already what it does in the state behind one that waits for
    /// a release.
    went_ahead: bool,
    /// This event pressed a key as [`cuts_by_its_box_alone`] has it.
    cuts_now: bool,
    /// This event or one before it did.
    has_cut: bool,
    layer: &'e str,
    /// The layer the recording began in: its keys may apply on.
    began: &'e str,
}

impl<'e> Hands<'e> {
    fn at(setup: &Setup, events: &'e [Event], today: &[Moment], at: usize) -> Self {
        let mut hands = Self {
            layer: DEFAULT_PROFILE_ID,
            began: DEFAULT_PROFILE_ID,
            ..Self::default()
        };
        let mut asked_by_a_command = false;
        for (nr, event) in events.iter().enumerate().take(at + 1) {
            hands.just_up = None;
            hands.up_since_the_end = false;
            hands.cuts_now = false;
            let before = today.iter().rfind(|moment| moment.event < nr);
            match &event.what {
                What::Press(keys) => {
                    asked_by_a_command = false;
                    let waits = before.is_some_and(|before| {
                        let behind = behind(setup, hands.layer, before, &hands.down);
                        behind.iter().any(|one| names(one, keys, &hands.down))
                    });
                    hands.went_ahead |= waits;
                    if before.is_some_and(|one| one.stands.records.is_some()) {
                        let kept = super::meant::workflow(setup, hands.began);
                        hands.cuts_now = cuts_by_its_box_alone(&kept, keys, &hands.down);
                    }
                    hands.has_cut |= hands.cuts_now;
                    hands.lost.retain(|one| main_key(one) != main_key(keys));
                    hands.down.push(keys);
                }
                What::Release(keys) => {
                    let another = |one: &&str| main_key(one) != main_key(keys);
                    hands.down.retain(another);
                    hands.lost.retain(another);
                    let before = hands.since_the_end.len();
                    hands.since_the_end.retain(another);
                    hands.up_since_the_end = hands.since_the_end.len() < before;
                    hands.just_up = Some(keys);
                }
                What::ReleaseLost(keys) => {
                    hands.down.retain(|one| one != keys);
                    hands.lost.push(keys);
                }
                What::Command(_) | What::ServiceStarts => asked_by_a_command = true,
                What::Profile(front) => hands.layer = front.unwrap_or(DEFAULT_PROFILE_ID),
                _ => {}
            }
            for seen in today
                .iter()
                .filter(|moment| moment.event == nr)
                .flat_map(|moment| &moment.seen)
            {
                match seen {
                    Seen::Begins(_) => {
                        hands.by_a_command = asked_by_a_command;
                        hands.began = hands.layer;
                    }
                    Seen::Ends(_) => {
                        hands.by_a_command = false;
                        hands.since_the_end.extend(&hands.down);
                        hands.since_the_end.extend(&hands.lost);
                    }
                    _ => {}
                }
            }
        }
        hands
    }

    /// The keys down at `moment`.
    fn down_at(&self, moment: &Moment) -> Vec<&'e str> {
        let just_up = self.just_up.filter(|_| !moment.later);
        self.down.iter().copied().chain(just_up).collect()
    }
}

/// Whether a press reported as `keys` is one of `exit`'s, where the modifiers
/// it has beyond those are of a key that is `down`.
fn names(exit: &str, keys: &str, down: &[&str]) -> bool {
    let (its, reported) = (modifiers(exit), modifiers(keys));
    // A key down may be a modifier itself.
    let brings = |down: &str, one: &str| down.split('+').any(|part| modifier(part) == Some(one));
    let brought = |one: &&str| down.iter().any(|down| brings(down, one));
    main_key(exit) == main_key(keys)
        && its.iter().all(|one| reported.contains(one))
        && reported.iter().all(|one| its.contains(one) || brought(one))
}

/// Whether a box goes on from a recording to the instruction with the key of
/// `keys`, which has modifiers more: those of a key that is `down`.
pub(super) fn cuts_beside(kept: &Kept, keys: &str, down: &[&str]) -> bool {
    let mut boxes = kept.made.workflow.exits.iter();
    boxes.any(|exit| {
        let mut steps = exit.steps.iter();
        let with_more = |own: &str| !identical_press(own, keys) && names(own, keys, down);
        !kept.idle.contains(&exit.from)
            && exit.on == On::Press
            && exit.keys.as_deref().is_some_and(with_more)
            && steps.any(|step| step.action == Action::StartInstruction)
    })
}

/// [`cuts_beside`], where only the workflow says so: the lists have no
/// instruction's key there, and the key that is down is a hold shortcut of
/// theirs.
fn cuts_by_its_box_alone(kept: &Kept, keys: &str, down: &[&str]) -> bool {
    let (listed, holds) = (&kept.values.instruction_keys, &kept.values.hold_keys);
    let on_it = |one: &EndKey| main_key(&one.shortcut) == main_key(keys);
    let holds = |down: &&str| {
        let mut holds = holds.iter();
        holds.any(|one| identical_press(&one.shortcut, down))
    };
    let held: Vec<&str> = down.iter().copied().filter(holds).collect();
    !listed.iter().any(on_it) && cuts_beside(kept, keys, &held)
}

/// The combinations whose press does something in the state behind the one
/// `moment` is in, where nothing is recorded in that one and nothing but the
/// release of a key that is `down` leads out of it; else none.
fn behind(setup: &Setup, layer: &str, moment: &Moment, down: &[&str]) -> Vec<String> {
    fn of(workflow: &Workflow, state: u32, down: &[&str], found: &mut Vec<String>) {
        let from = |state: u32| workflow.exits.iter().filter(move |exit| exit.from == state);
        for exit in from(state).filter(|exit| exit.on == On::Release) {
            let goes_up = |keys: &&str| {
                let own = exit.keys.as_deref();
                own.is_some_and(|own| main_key(own) == main_key(keys))
            };
            if !down.iter().any(&goes_up) {
                continue;
            }
            let left: Vec<&str> = down.iter().copied().filter(|keys| !goes_up(keys)).collect();
            let presses = from(exit.to).filter(|exit| exit.on == On::Press);
            found.extend(presses.filter_map(|exit| exit.keys.clone()));
            if waits(from(exit.to)) && !left.is_empty() {
                of(workflow, exit.to, &left, found);
            }
        }
    }
    fn waits<'x>(exits: impl Iterator<Item = &'x Exit>) -> bool {
        let mut exits = exits.peekable();
        exits.peek().is_some() && exits.all(|exit| exit.on == On::Release)
    }
    let mut found = Vec::new();
    if moment.stands.records.is_some() {
        return found;
    }
    let kept = super::meant::workflow(setup, layer);
    let workflow = &kept.made.workflow;
    if waits(
        workflow
            .exits
            .iter()
            .filter(|exit| exit.from == moment.circle),
    ) {
        of(workflow, moment.circle, down, &mut found);
    }
    found
}

/// As which number a difference between `today` and `new`, two moments of
/// event `at`, counts by its cause and by exactly what differs; `during`: 5
/// may be a cause there ([`super::meant::Places::during_a_recording`]).
pub(super) fn exactly(
    setup: &Setup,
    events: &[Event],
    todays: &[Moment],
    (at, during): (usize, bool),
    [today, new]: [&Moment; 2],
    of: Of,
) -> Option<Exactly> {
    let hands = Hands::at(setup, events, todays, at);
    let here = |nr| Exactly {
        nr,
        from_there: false,
    };
    if hands.went_ahead {
        return Some(Exactly {
            nr: "28",
            from_there: true,
        });
    }
    let down = hands.down_at(today);
    let (then, now) = (&today.stands, &new.stands);
    // The recording goes on to the instruction at that very press, and nothing
    // else happens to it.
    let goes_on = || {
        let seen = |moment: &Moment| super::play::side(moment, Of::Dictation).seen;
        seen(today).is_empty()
            && seen(new) == [Seen::GoesOn]
            && then.records == Some(Recorded::Text)
            && now.records == Some(Recorded::Instruction)
    };
    let apart = match of {
        Of::Dictation => hands.cuts_now && goes_on(),
        Of::Said | Of::Keys => hands.has_cut,
    };
    if apart {
        return Some(Exactly {
            nr: "A",
            from_there: true,
        });
    }
    match of {
        Of::Said => {
            let kept = super::meant::workflow(setup, hands.layer);
            let ends = |keys: &&str| super::meant::ends_at_release(&kept, keys);
            let same = then.state == now.state && then.records == now.records;
            let said = then.held && !now.held && then.records.is_some();
            (said && same && !down.is_empty() && !down.iter().any(ends)).then(|| here("27"))
        }
        Of::Dictation => {
            let mut offered = super::play::side(today, of);
            offered.stands.offers = true;
            let only_that = !then.offers && offered == super::play::side(new, of);
            (only_that && hands.by_a_command).then(|| here("30"))
        }
        Of::Keys => {
            let missing = |of: &Moment, than: &Moment| -> Vec<String> {
                let (keys, there) = (&of.stands.keys, &than.stands.keys);
                let less = keys.iter().filter(|keys| !there.contains(keys));
                less.cloned().collect()
            };
            let (less, more) = (missing(today, new), missing(new, today));
            let still = |keys: &str| {
                let up = hands
                    .just_up
                    .filter(|_| hands.up_since_the_end && !today.later);
                let mut down = hands.since_the_end.iter().copied().chain(up);
                down.any(|one| main_key(one) == main_key(keys))
            };
            // One pressed during the recording and still down is taken until it
            // goes up, today. Escape is no key of the workflow, and what
            // cancels stays taken.
            // Its release changes nothing until the shortcuts are gone through
            // again.
            let was_down = |keys: &str| {
                let up = hands.just_up.filter(|_| hands.up_since_the_end);
                still(keys) || up.is_some_and(|one| main_key(one) == main_key(keys))
            };
            let known = |keys: &String| keys != "escape" && (during || was_down(keys));
            if !less.iter().all(known) {
                return None;
            }
            let behind = behind(setup, hands.layer, today, &down);
            let ahead = |keys: &str| behind.iter().any(|one| names(one, keys, &down));
            // One of a box, with the modifiers of a key that is down.
            let layers = [hands.layer, hands.began];
            let kept = layers.map(|layer| super::meant::workflow(setup, layer));
            let boxes = kept.iter().flat_map(|kept| &kept.made.workflow.exits);
            let presses = boxes.filter(|exit| exit.on == On::Press);
            let named: Vec<&str> = presses.filter_map(|exit| exit.keys.as_deref()).collect();
            let with_its = |keys: &str| {
                let more = |one: &&&str| modifiers(one).len() < modifiers(keys).len();
                during && named.iter().filter(more).any(|one| names(one, keys, &down))
            };
            // Another box's on the main key of one that is down.
            let on_a_key_down = |keys: &str| {
                let on_it = down.iter().any(|one| main_key(one) == main_key(keys));
                during && on_it && named.iter().any(|one| names(one, keys, &down))
            };
            // The instruction's, with those modifiers, only as the lists have
            // it, or as A.
            let began = &kept[1];
            let cuts = |keys: &str| cuts_beside(began, keys, &down);
            let by_its_box = |keys: &str| during && cuts_by_its_box_alone(began, keys, &down);
            // Nobody would hear it go up else.
            let is_down = |keys: &str| down.contains(&keys);
            let known = |keys: &&String| {
                let of_a_box = || !cuts(keys) && (with_its(keys) || on_a_key_down(keys));
                still(keys) || is_down(keys) || ahead(keys) || by_its_box(keys) || of_a_box()
            };
            if !more.iter().all(|keys| known(&keys)) {
                return None;
            }
            // The app gets a key only where this one's press is left to it.
            let app = |moment: &Moment| super::play::side(moment, of).seen;
            let (theirs, theirs_now) = (app(today), app(new));
            let gets_it = theirs != theirs_now;
            let pressed = match &events[at].what {
                What::Press(keys) => Some(Seen::ToApp(keys.clone())),
                _ => None,
            };
            let its = theirs.is_empty() && theirs_now.iter().eq(pressed.iter());
            if gets_it && !(during && its) {
                return None;
            }
            let nr = if !less.is_empty() || gets_it {
                "5"
            } else if more.is_empty() {
                return None;
            } else if more.iter().all(|keys| still(keys) || is_down(keys)) {
                "29"
            } else if more.iter().all(|keys| still(keys) || ahead(keys)) {
                "28"
            } else if more.iter().any(|keys| by_its_box(keys)) {
                "A"
            } else if more.iter().any(|keys| with_its(keys)) {
                "11"
            } else {
                "33"
            };
            Some(here(nr))
        }
    }
}
