//! A release reported late counts from when the key went up
//! ([`RELEASE_GRACE`] says why one is late; the start of a recording may keep
//! the thread that hears the keys busy far longer): a key let go of before
//! its hold time was tapped, though the clock let that time pass meanwhile.
//!
//! What was heard since a key went down is kept as long as one is down. Where
//! a release says that its key was tapped, all that is heard again, in the
//! order it came, by a run that knows how long the key was down. That run goes
//! on where it carries out what was carried out already; where a hold time did
//! something no run can take back, the release counts as it came. As with the
//! coordinator, no release counts from before the last thing a person did:
//! where another key came after the hold time, the key was held. Only while a
//! start waits for the dictation before it, and in the recording that comes of
//! it, the release counts from when it was whatever else was pressed.

use super::*;

/// How long after the first key went down a release may still be such a one.
const LATE_AT_MOST_MS: u64 = 10_000;

/// What the run was told.
#[derive(Debug, Clone)]
enum Told {
    Heard(Heard, Instant),
    Follows(Option<Arc<Kept>>, Option<String>, bool, Instant),
    MayLeave(bool),
    IsOf(Option<u64>),
}

impl Told {
    /// When somebody did what this tells of; none where time alone passed, or
    /// the app says something of itself.
    fn done_at(&self) -> Option<Instant> {
        match self {
            Self::Heard(Heard::Key { .. } | Heard::Command(_) | Heard::Own { .. }, at)
            | Self::Follows(_, _, _, at) => Some(*at),
            _ => None,
        }
    }
}

/// A key that was down for less time than the clock let pass: its press at
/// `pressed_ms` counts from `from_ms` on.
#[derive(Debug, Clone)]
struct Short {
    keys: String,
    pressed_ms: u64,
    from_ms: u64,
}

/// What was heard since a key went down, and what came of it.
#[derive(Debug, Clone)]
pub(super) struct Past {
    /// The run before that.
    before: ByRules,
    since_ms: u64,
    /// When the last thing happened that somebody did.
    done_ms: u64,
    told: Vec<Told>,
    carried: Vec<Effect>,
    short: Vec<Short>,
}

impl Past {
    /// A run that hears it all with these keys down for as short as they were,
    /// and what it carries out.
    fn again(&self, short: &[Short]) -> (ByRules, Vec<Effect>) {
        let mut run = self.before.clone();
        let mut carried = Vec::new();
        for told in &self.told {
            match told.clone() {
                Told::Heard(heard, at) => carried.extend(run.hear(heard, at)),
                Told::Follows(kept, layer, is_followed, at) => {
                    let layer = layer.as_deref();
                    carried.extend(run.follow(kept.as_ref(), layer, is_followed, at));
                }
                Told::MayLeave(may) => run.way_out = may,
                Told::IsOf(session) => run.session = session,
            }
            short.iter().for_each(|short| run.was_short(short));
        }
        (run, carried)
    }
}

impl ByRules {
    /// What is carried out for `heard` at `at`, and for what waited until
    /// then.
    pub(in super::super) fn hears(&mut self, heard: Heard, at: Instant) -> Vec<Effect> {
        let at_ms = self.ms(at);
        if let Heard::Key { keys, what } = &heard {
            match what {
                What::Down(_) => self.remembers(at_ms),
                What::Up => {
                    if let Some(effects) = self.was_tapped(keys, at_ms) {
                        return effects;
                    }
                }
                _ => {}
            }
        }
        let told = self.past.is_some().then(|| heard.clone());
        let effects = self.hear(heard, at);
        self.notes(told.map(|heard| Told::Heard(heard, at)), &effects);
        effects
    }

    /// [`Self::follow`], and what it carries out is kept.
    pub(in super::super) fn follows(
        &mut self,
        kept: Option<&Arc<Kept>>,
        layer: Option<&str>,
        is_followed: bool,
        at: Instant,
    ) -> Vec<Effect> {
        let effects = self.follow(kept, layer, is_followed, at);
        let layer = layer.map(str::to_string);
        let told = Told::Follows(kept.cloned(), layer, is_followed, at);
        self.notes(Some(told), &effects);
        effects
    }

    /// This press may end the recording although no exit says so (`key_lock`).
    pub(super) fn may_leave(&mut self, may: bool) {
        self.way_out = may;
        self.notes(Some(Told::MayLeave(may)), &[]);
    }

    /// The dictation that is worked on is of this recording session.
    pub(super) fn is_of(&mut self, session: Option<u64>) {
        self.session = session;
        self.notes(Some(Told::IsOf(session)), &[]);
    }

    /// A key goes down at `at_ms`: from here on what is heard is kept.
    fn remembers(&mut self, at_ms: u64) {
        let past = self.past.as_ref();
        if past.is_some_and(|past| at_ms < past.since_ms + LATE_AT_MOST_MS) {
            return;
        }
        self.past = None;
        let past = Past {
            before: self.clone(),
            since_ms: at_ms,
            done_ms: at_ms,
            told: Vec::new(),
            carried: Vec::new(),
            short: Vec::new(),
        };
        self.past = Some(Arc::new(past));
    }

    /// `told` came to `effects`; with no key down any more it is over.
    fn notes(&mut self, told: Option<Told>, effects: &[Effect]) {
        let over = |past: &mut Arc<Past>| past.since_ms + LATE_AT_MOST_MS < self.now_ms;
        if self.reports.down().is_empty() || self.past.as_mut().is_some_and(over) {
            self.past = None;
        }
        let done_ms = told.as_ref().and_then(Told::done_at).map(|at| self.ms(at));
        if let Some(past) = &mut self.past {
            let past = Arc::make_mut(past);
            past.done_ms = past.done_ms.max(done_ms.unwrap_or_default());
            past.told.extend(told);
            past.carried.extend_from_slice(effects);
        }
    }

    /// `keys` went up at `at_ms`, before their hold time that counts as
    /// passed: what is still to carry out, once all since their press was
    /// heard with that. None where they were held, or where something was
    /// carried out that a tap doesn't do.
    fn was_tapped(&mut self, keys: &str, at_ms: u64) -> Option<Vec<Effect>> {
        let pressed_ms = self.reports.down_since(keys)?;
        if at_ms >= self.now_ms || !self.counts_as_held(keys) {
            return None;
        }
        let past = self.past.as_ref()?;
        let done_ms = past.done_ms.max(at_ms);
        let waited = self.runs.as_ref().map_or_else(
            || matches!(self.orders.recorder(), Recorder::Waits(_)),
            |runs| runs.waited,
        );
        let up_ms = if waited { at_ms } else { done_ms };
        let was_down_ms = up_ms.saturating_sub(pressed_ms);
        let mut short = past.short.clone();
        short.push(Short {
            keys: keys.to_string(),
            pressed_ms,
            from_ms: self.now_ms.saturating_sub(was_down_ms),
        });
        let (mut run, mut carried) = past.again(&short);
        if run.counts_as_held(keys) {
            return None;
        }
        let release = Heard::Key {
            keys: keys.to_string(),
            what: What::Up,
        };
        let now = self.clock.at(self.now_ms)?;
        carried.extend(run.hear(release.clone(), now));
        if !carried.starts_with(&past.carried) {
            debug!("A release came late, after its key's hold time did something");
            return None;
        }
        debug!("A release came late: its key was tapped");
        let left = carried[past.carried.len()..].to_vec();
        run.past = Some(Arc::new(Past {
            told: [&past.told[..], &[Told::Heard(release, now)]].concat(),
            carried,
            short,
            done_ms,
            ..Past::clone(past)
        }));
        *self = run;
        self.notes(None, &[]);
        Some(left)
    }

    /// Whether the key of `keys` is down past its hold time by what the run
    /// made of it.
    fn counts_as_held(&self, keys: &str) -> bool {
        let same = |down: &str| crate::workflow::keys::same_key(down, keys);
        let own = self.own.as_ref().and_then(Own::cut_since);
        let hold_ms = self
            .ready
            .as_ref()
            .map(|ready| ready.whole.workflow.hold_ms);
        let in_own = own.zip(hold_ms).is_some_and(|((cut_by, since), hold)| {
            same(cut_by) && since.saturating_add(hold) <= self.now_ms
        });
        let mut down = self.place.down.iter();
        in_own || down.any(|down| down.held && (same(&down.keys) || same(&down.reported)))
    }

    /// The press `short` tells of counts from its later moment on, wherever
    /// that key is down.
    fn was_short(&mut self, short: &Short) {
        let Short {
            keys,
            pressed_ms,
            from_ms,
        } = short;
        let is_it = |down: &str, since_ms: u64| {
            since_ms == *pressed_ms && crate::workflow::keys::same_key(down, keys)
        };
        self.reports.counts_from(keys, *pressed_ms, *from_ms);
        let places = [&mut self.place].into_iter().chain(&mut self.before_cut);
        for place in places.chain(self.homes.places()) {
            for down in &mut place.down {
                if is_it(&down.reported, down.since_ms) {
                    down.since_ms = *from_ms;
                }
            }
        }
        if let Some((cut_by, since_ms)) = self.own.as_mut().and_then(Own::cut_since_mut) {
            if is_it(cut_by, *since_ms) {
                *since_ms = *from_ms;
            }
        }
    }
}
