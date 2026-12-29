//! The differences that are meant and change nothing about a dictation: each
//! is told by its cause and by what exactly differs at that moment, so that
//! the comparison goes on behind it and whatever else differs is found
//! ([`super::play::differences`]). Two more are told by their cause alone: a
//! key or a command that works already while a key is down whose release leads
//! to the state it works in ([`Exactly::from_there`]).

use super::play::{Moment, Of};
use super::{Event, Seen, Setup, What};
use crate::profiles::DEFAULT_PROFILE_ID;
use crate::workflow::{Exit, On, OTHER_KEY};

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
    /// As which number a key or a command did already what it does in the
    /// state the release of a key still down leads to ([`ahead`]).
    went_ahead: Option<&'static str>,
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
            let before = today.iter().rfind(|moment| moment.event < nr);
            match &event.what {
                What::Press(keys) => {
                    asked_by_a_command = false;
                    hands.goes_ahead(setup, before, &On::Press, keys);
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
                What::Command(name) => {
                    asked_by_a_command = true;
                    hands.goes_ahead(setup, before, &On::Command, name);
                }
                What::ServiceStarts => asked_by_a_command = true,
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

    /// `keys` comes, by a press or a command, where things stood as `before`.
    fn goes_ahead(&mut self, setup: &Setup, before: Option<&Moment>, on: &On, keys: &str) {
        let Some(before) = before.filter(|_| self.went_ahead.is_none()) else {
            return;
        };
        let ahead = ahead(setup, self.layer, before, &self.down);
        let its = ahead.iter().find(|one| one.is(on, keys, &self.down));
        self.went_ahead = its.map(|one| one.nr);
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

/// A press or a command that does something in a state the release of a key
/// still down leads to, and has no box in the state the workflow is in.
struct Ahead {
    on: On,
    keys: String,
    /// 28 where every state on the way there waits only for a release, else 35.
    nr: &'static str,
}

impl Ahead {
    /// Whether it is the press or the command `keys`, with `down` down.
    fn is(&self, on: &On, keys: &str, down: &[&str]) -> bool {
        self.on == *on && takes(&self.keys, on, keys, down)
    }
}

/// Whether a box at `on` for `its` takes `keys`, with `down` down.
fn takes(its: &str, on: &On, keys: &str, down: &[&str]) -> bool {
    match on {
        On::Press => names(its, keys, down),
        _ => its.trim() == keys.trim(),
    }
}

/// What goes ahead at `moment`, with `down` down: only where nothing is
/// recorded, and only past releases that lead on and do nothing else.
fn ahead(setup: &Setup, layer: &str, moment: &Moment, down: &[&str]) -> Vec<Ahead> {
    let mut found = Vec::new();
    if moment.stands.records.is_none() {
        let kept = super::meant::workflow(setup, layer);
        let exits = &kept.made.workflow.exits;
        behind(exits, moment.circle, down, (Vec::new(), "28"), &mut found);
    }
    found
}

/// The boxes at a press or a command in the states the releases of `down` lead
/// to from `state`, but for those of `nearer`, the boxes on the way there.
fn behind<'x>(
    exits: &'x [Exit],
    state: u32,
    down: &[&str],
    (mut nearer, nr): (Vec<&'x Exit>, &'static str),
    found: &mut Vec<Ahead>,
) {
    let from = |state: u32| exits.iter().filter(move |exit| exit.from == state);
    let asked = |exit: &&Exit| matches!(exit.on, On::Press | On::Command);
    nearer.extend(from(state).filter(asked));
    let waits = from(state).all(|exit| exit.on == On::Release);
    let nr = if waits { nr } else { "35" };
    let releases = from(state).filter(|exit| exit.on == On::Release && exit.steps.is_empty());
    for exit in releases {
        let goes_up = |keys: &&str| {
            let own = exit.keys.as_deref();
            own.is_some_and(|own| main_key(own) == main_key(keys))
        };
        if !down.iter().any(&goes_up) {
            continue;
        }
        for there in from(exit.to).filter(asked) {
            let keys = there.keys.as_deref().unwrap_or_default();
            // A box for any other key takes each that has none.
            let first = |one: &&Exit| {
                let its = one.keys.as_deref().unwrap_or_default();
                one.on == there.on && (its == OTHER_KEY || takes(its, &one.on, keys, down))
            };
            if !nearer.iter().any(first) {
                found.push(Ahead {
                    on: there.on.clone(),
                    keys: keys.to_string(),
                    nr,
                });
            }
        }
        let left: Vec<&str> = down.iter().copied().filter(|keys| !goes_up(keys)).collect();
        if !left.is_empty() {
            behind(exits, exit.to, &left, (nearer.clone(), nr), found);
        }
    }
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
    if let Some(nr) = hands.went_ahead {
        return Some(Exactly {
            nr,
            from_there: true,
        });
    }
    let down = hands.down_at(today);
    let (then, now) = (&today.stands, &new.stands);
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
            let its = ahead(setup, hands.layer, today, &down);
            let ahead = |keys: &str| {
                let mut its = its.iter();
                its.find(|one| one.is(&On::Press, keys, &down))
            };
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
            let known = |keys: &&String| {
                still(keys) || ahead(keys).is_some() || with_its(keys) || on_a_key_down(keys)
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
            } else if more.iter().all(|keys| still(keys)) {
                "29"
            } else if more.iter().all(|keys| still(keys) || ahead(keys).is_some()) {
                let not_still = more.iter().filter(|keys| !still(keys));
                let mut its = not_still.filter_map(|keys| ahead(keys));
                its.find(|one| one.nr != "28").map_or("28", |one| one.nr)
            } else if more.iter().any(|keys| with_its(keys)) {
                "11"
            } else {
                "33"
            };
            Some(here(nr))
        }
    }
}
