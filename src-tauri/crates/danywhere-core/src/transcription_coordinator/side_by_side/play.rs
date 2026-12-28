//! Plays a sequence through a flow and notes what is to be seen, one
//! [`Moment`] after the other, and holds two such notes against each other.

use super::exact::exactly;
use super::meant::{self, Meant, Places};
use super::{Event, Flow, Part, Recorded, Seen, Sequence, Setup, Stands, What};

/// A release may wait this long for a repeat before it counts, so what
/// comes within it still belongs to the event before it.
const SETTLES_MS: u64 = 60;
/// How long a sequence plays on after its last event.
pub(super) const PLAYS_ON_MS: u64 = 1_000;

/// What followed an event, and how things stood then.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Moment {
    /// The event's number in its sequence.
    pub event: usize,
    /// Not of the event itself, but of the time that passed after it.
    pub later: bool,
    pub seen: Vec<Seen>,
    pub stands: Stands,
    /// The number of the state the workflow is in, to tell a cause by; never
    /// held against the other flow's.
    pub circle: u32,
}

/// A flow at a sequence, event by event; cloned, it goes on from where it
/// is, so that sequences that begin alike share their beginning.
#[derive(Clone)]
pub(super) struct Player<F> {
    pub flow: F,
    at_once: bool,
    /// The dictations ended and not worked through.
    pub at_work: usize,
    now: u64,
    events: usize,
    open: bool,
    pub moments: Vec<Moment>,
}

impl<F: Flow> Player<F> {
    pub(super) fn new(flow: F, at_once: bool) -> Self {
        Self {
            flow,
            at_once,
            at_work: 0,
            now: 0,
            events: 0,
            open: false,
            moments: Vec::new(),
        }
    }

    /// Whatever ended by now is worked through, where that takes no time.
    fn work(&mut self, seen: &mut Vec<Seen>) {
        loop {
            let new: Vec<Seen> = self.flow.seen().into_iter().map(|(_, seen)| seen).collect();
            let ended = new.iter().filter(|one| matches!(one, Seen::Ends(_)));
            self.at_work += ended.count();
            seen.extend(new);
            if !self.at_once || self.at_work == 0 {
                return;
            }
            self.at_work -= 1;
            self.flow.happens(&What::Finished);
        }
    }

    fn note(&mut self, later: bool) {
        let mut seen = Vec::new();
        self.work(&mut seen);
        let (event, stands) = (self.events - 1, self.flow.stands());
        let circle = self.flow.circle();
        self.moments.push(Moment {
            circle,
            event,
            later,
            seen,
            stands,
        });
    }

    /// Time passes until `ms`: what the last event came to, and what came
    /// later.
    pub(super) fn until(&mut self, ms: u64) {
        if self.open {
            let settled = ms.min(self.now + SETTLES_MS);
            self.flow.until(settled);
            self.note(false);
            self.flow.until(ms);
            self.note(true);
        } else {
            self.flow.until(ms);
        }
        self.open = false;
        self.now = ms;
    }

    pub(super) fn event(&mut self, event: &Event) {
        self.until(event.at);
        self.events += 1;
        self.open = true;
        // Where nothing is worked on, nobody says that it is done.
        let done = matches!(event.what, What::Finished | What::Failed);
        if !done || self.at_work > 0 {
            self.at_work -= usize::from(done);
            self.flow.happens(&event.what);
        }
        if self.at_once {
            // What follows it at the same moment is still this event's.
            let mut seen = Vec::new();
            self.work(&mut seen);
            if !seen.is_empty() {
                let (event, stands) = (self.events - 1, self.flow.stands());
                let circle = self.flow.circle();
                self.moments.push(Moment {
                    circle,
                    event,
                    later: false,
                    seen,
                    stands,
                });
            }
        }
    }

    /// The time that passes after the last event, a second.
    pub(super) fn plays_on(mut self) -> Self {
        self.until(self.now + PLAYS_ON_MS);
        self
    }
}

/// `sequence` played through a flow.
pub(super) fn played<F: Flow>(sequence: &Sequence) -> Vec<Moment> {
    played_by(F::begin(&sequence.setup), sequence).moments
}

pub(super) fn played_by<F: Flow>(flow: F, sequence: &Sequence) -> Player<F> {
    let mut player = Player::new(flow, sequence.at_once);
    for event in &sequence.events {
        player.event(event);
    }
    player.plays_on()
}

/// From which part on `events` have to come out alike, by what they are and
/// what today's flow makes of them.
pub(super) fn part(events: &[Event], today: &[Moment]) -> Part {
    let mut part = Part::Keys;
    for (nr, event) in events.iter().enumerate() {
        let before = today.iter().rfind(|moment| moment.event < nr);
        let records = before.is_some_and(|moment| moment.stands.records.is_some());
        let needs = match &event.what {
            // At rest Escape is any other key.
            What::Escape if !records => Part::Keys,
            What::Press(_) if !records && ended_and_still_down(events, today, nr) => Part::Rest,
            What::Press(_) | What::Release(_) | What::ReleaseLost(_) | What::Waits => Part::Keys,
            What::Finished | What::Failed => Part::Text,
            _ => Part::Rest,
        };
        part = part.max(needs);
    }
    for seen in today.iter().flat_map(|moment| &moment.seen) {
        part = part.max(match seen {
            Seen::Begins(Recorded::Secret) | Seen::Shows => Part::Rest,
            Seen::Begins(Recorded::Instruction) | Seen::GoesOn => Part::Instruction,
            Seen::Ends(outcome) if outcome.post.is_some() => Part::Instruction,
            Seen::Begins(Recorded::Text) | Seen::Ends(_) | Seen::Dropped => Part::Text,
            Seen::ToApp(_) => Part::Keys,
            Seen::NotOpened
            | Seen::Cancelled { .. }
            | Seen::BrokeOff
            | Seen::StartHeld
            | Seen::WouldEnd(_) => Part::Rest,
        });
    }
    part
}

/// Whether the key is still down whose press ended the last recording, when
/// event `nr` comes: the press of another one then comes too early.
fn ended_and_still_down(events: &[Event], today: &[Moment], nr: usize) -> bool {
    let ends = |moment: &&Moment| moment.seen.iter().any(|one| matches!(one, Seen::Ends(_)));
    let mut before = today.iter().filter(|moment| moment.event < nr);
    let Some(ended) = before.rfind(ends) else {
        return false;
    };
    let What::Press(keys) = &events[ended.event].what else {
        return false;
    };
    let up = |event: &Event| matches!(&event.what, What::Release(up) | What::ReleaseLost(up) if up == keys);
    let another = !matches!(&events[nr].what, What::Press(again) if again == keys);
    another && !events[ended.event..nr].iter().any(up)
}

/// What of a moment is held against the other's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Of {
    /// What happens to a recording, and what shows.
    Dictation,
    /// Whether a key is said to hold the recording, and the state's name.
    Said,
    /// The keys taken from the app in front, and those it gets.
    Keys,
}

/// A place at which two flows differ: for each [`Of`] the first, and the
/// first behind each that is meant and changes nothing about the dictation
/// ([`exactly`]).
#[derive(Debug, Clone)]
pub(super) struct Difference {
    pub of: Of,
    pub event: usize,
    pub today: Option<Moment>,
    pub new: Option<Moment>,
    /// As what it is meant so; none: it is a mistake.
    pub meant: Option<&'static Meant>,
}

fn nothing() -> Stands {
    Stands {
        records: None,
        microphone: false,
        shown: super::Shown::Nothing,
        held: false,
        offers: false,
        state: None,
        keys: Vec::new(),
    }
}

pub(super) fn side(moment: &Moment, of: Of) -> Moment {
    let mut moment = moment.clone();
    moment.circle = 0;
    match of {
        Of::Dictation => {
            moment.seen.retain(|one| !matches!(one, Seen::ToApp(_)));
            moment.stands.keys.clear();
            moment.stands.held = false;
            moment.stands.state = None;
        }
        Of::Said => {
            moment.seen.clear();
            moment.stands = Stands {
                held: moment.stands.held,
                state: moment.stands.state.take(),
                ..nothing()
            };
        }
        Of::Keys => {
            moment.seen.retain(|one| matches!(one, Seen::ToApp(_)));
            let keys = std::mem::take(&mut moment.stands.keys);
            moment.stands = Stands { keys, ..nothing() };
        }
    }
    moment
}

/// `moments` with those of an event itself as one.
pub(super) fn settled(moments: &[Moment]) -> Vec<Moment> {
    let mut settled: Vec<Moment> = Vec::with_capacity(moments.len());
    for moment in moments {
        match settled.last_mut() {
            Some(last) if last.event == moment.event && !last.later && !moment.later => {
                last.seen.extend(moment.seen.iter().cloned());
                last.stands = moment.stands.clone();
                last.circle = moment.circle;
            }
            _ => settled.push(moment.clone()),
        }
    }
    settled
}

/// Where `today` and `new` differ.
pub(super) fn differences(
    setup: &Setup,
    events: &[Event],
    today: &[Moment],
    new: &[Moment],
) -> Vec<Difference> {
    // What follows an event before it settled is one, whichever of the two
    // flows was a little quicker with it.
    let (today, new) = (&settled(today)[..], &settled(new)[..]);
    if today == new {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut places = None;
    for of in [Of::Dictation, Of::Said, Of::Keys] {
        let mut told: Vec<&str> = Vec::new();
        for at in 0..today.len().max(new.len()) {
            let (then, now) = (today.get(at), new.get(at));
            let one = |moment: Option<&Moment>| moment.map(|moment| side(moment, of));
            if one(then) == one(now) {
                continue;
            }
            let event = then.or(now).map_or(0, |one| one.event);
            let records = then.is_some_and(|one| one.stands.records.is_some());
            let places = places.get_or_insert_with(|| Places::of(setup, events, today));
            let during = places.during_a_recording(event, records);
            let exact = then.zip(now).and_then(|(then, now)| {
                exactly(setup, events, today, (event, during), [then, now], of)
            });
            let meant = match exact {
                Some(exact) => meant::of_nr(exact.nr),
                None => places.meant(event, of),
            };
            let again = exact.is_some_and(|exact| told.contains(&exact.nr));
            if !again {
                found.push(Difference {
                    of,
                    event,
                    today: then.cloned(),
                    new: now.cloned(),
                    meant,
                });
            }
            match exact {
                Some(exact) if !exact.from_there => told.push(exact.nr),
                _ => break,
            }
        }
    }
    found
}
