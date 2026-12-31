//! The queue between a workflow and a computer that fails: real workflows
//! (the factory's and the ones of `rules_cases.json`) take their exits in
//! random order while microphones don't open or go away, cuts fail, work
//! ends late, twice or for another dictation, a person cancels, another
//! profile's workflow applies and whoever carries the orders out crashes.
//! This world knows nothing of the queue's rules, only what must never
//! happen: see [`World::check`].

use std::collections::BTreeMap;

use serde_json::Value;

use super::player::{factory, CASES};
use super::*;
use crate::workflow::{Exit, REST};

/// What came of a recording that began.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    Records,
    /// Its flow works on it.
    AtWork,
    /// Its flow is over: its text is in History or put in.
    Worked,
    /// Dropped by an order that says so.
    Dropped,
    /// The microphone never opened, or went away.
    BrokeOff,
}

struct Drawn {
    exits: Vec<Exit>,
    /// What each state records.
    records: BTreeMap<u32, Option<Recording>>,
}

impl Drawn {
    fn of(exits: Vec<Exit>) -> Self {
        let mut records = BTreeMap::from([(REST, None)]);
        let mut open = vec![REST];
        while let Some(from) = open.pop() {
            for exit in exits.iter().filter(|exit| exit.from == from) {
                let mut now = records[&from];
                for step in &exit.steps {
                    now = match step.action {
                        Action::StartRecording | Action::RevealRecording => Some(Text),
                        Action::StartSecret => Some(Secret),
                        Action::StartInstruction => Some(Instruction),
                        Action::StopRecording | Action::DiscardRecording => None,
                        _ => now,
                    };
                }
                let before = records.insert(exit.to, now);
                assert!(before.is_none_or(|before| before == now), "{}", exit.to);
                if before.is_none() {
                    open.push(exit.to);
                }
            }
        }
        Self { exits, records }
    }
}

/// A workflow whose secret recording can be cut for an instruction, with a
/// start at a release and one of an instruction alone.
const MORE: &str = r#"[
  {"id":"a","from":0,"on":"press","keys":"x","to":1,"steps":[{"do":"start_secret"}]},
  {"id":"b","from":1,"on":"release","keys":"x","to":0,"steps":[{"do":"discard_recording"},{"do":"pass_key","key":"x"}]},
  {"id":"c","from":1,"on":"time","keys":"x","to":2,"steps":[{"do":"reveal_recording"}]},
  {"id":"d","from":2,"on":"release","keys":"x","to":0,"steps":[{"do":"stop_recording"},{"do":"recognize"},{"do":"history"},{"do":"insert"}]},
  {"id":"e","from":2,"on":"press","keys":"tab","to":3,"steps":[{"do":"stop_recording"},{"do":"recognize"},{"do":"start_instruction"}]},
  {"id":"f","from":3,"on":"release","keys":"x","to":0,"steps":[{"do":"stop_recording"},{"do":"recognize"},{"do":"post_process"},{"do":"history"},{"do":"insert"}]},
  {"id":"g","from":0,"on":"press","keys":"f7","to":4,"steps":[]},
  {"id":"h","from":4,"on":"release","keys":"f7","to":5,"steps":[{"do":"start_recording"}]},
  {"id":"i","from":5,"on":"press","keys":"f7","to":6,"steps":[{"do":"stop_recording"},{"do":"recognize"},{"do":"history"},{"do":"clipboard"}]},
  {"id":"j","from":6,"on":"release","keys":"f7","to":0,"steps":[]},
  {"id":"k","from":0,"on":"press","keys":"f8","to":7,"steps":[{"do":"start_instruction"}]},
  {"id":"l","from":7,"on":"release","keys":"f8","to":0,"steps":[{"do":"stop_recording"},{"do":"recognize"},{"do":"post_process"},{"do":"history"},{"do":"insert"}]},
  {"id":"m","from":5,"on":"release","keys":"f9","to":8,"steps":[{"do":"stop_recording"},{"do":"recognize"},{"do":"start_instruction"}]},
  {"id":"n","from":8,"on":"press","keys":"f7","to":6,"steps":[{"do":"stop_recording"},{"do":"recognize"},{"do":"post_process"},{"do":"history"},{"do":"insert"}]}
]"#;

fn drawn() -> Vec<Drawn> {
    let cases: Value = serde_json::from_str(CASES).unwrap();
    let cases = cases["cases"].as_array().unwrap();
    let of_cases = cases
        .iter()
        .filter(|case| case["exits"].is_array())
        .map(|case| serde_json::from_value(case["exits"].clone()).unwrap());
    let mut all: Vec<Vec<Exit>> = of_cases.collect();
    all.push(factory());
    all.push(serde_json::from_str(MORE).unwrap());
    all.into_iter().map(Drawn::of).collect()
}

/// A text being put in, and whether a cancel cut it short.
struct Paste {
    nr: DictationNr,
    cancelled: bool,
}

/// The work on a dictation, and whether a cancel cut it short.
struct Flow {
    nr: DictationNr,
    cancelled: bool,
    /// From before a crash: the queue doesn't wait for it any more.
    forgotten: bool,
    pastes: bool,
}

struct World<'a> {
    drawn: &'a [Drawn],
    /// Which workflow applies, and where each is.
    applies: usize,
    states: Vec<u32>,
    /// Where a recording that breaks off leads.
    origin: u32,
    orders: Orders,
    /// The recording the microphone is open for.
    open: Option<DictationNr>,
    fates: BTreeMap<DictationNr, Fate>,
    flows: Vec<Flow>,
    pastes: Vec<Paste>,
    log: Vec<String>,
}

impl World<'_> {
    fn state(&self) -> u32 {
        self.states[self.applies]
    }

    fn records(&self) -> Option<Recording> {
        self.drawn[self.applies].records[&self.state()]
    }

    fn goes_to(&mut self, state: u32) {
        self.states[self.applies] = state;
        if self.records().is_none() {
            self.origin = state;
        }
    }

    /// An exit of the state is asked for; `fails` says whether the
    /// microphone or the cut it needs does.
    fn exit(&mut self, which: usize, fails: bool) {
        let drawn = &self.drawn[self.applies];
        let here: Vec<&Exit> = drawn
            .exits
            .iter()
            .filter(|exit| exit.from == self.state())
            .collect();
        if here.is_empty() {
            return;
        }
        let exit = here[which % here.len()];
        self.log.push(format!("exit {} (fails: {fails})", exit.id));
        let actions = Actions {
            from: Source {
                layer: Some(self.applies.to_string()),
                exit: exit.id.clone(),
                on: exit.on.clone(),
                keys: exit.keys.clone(),
                pressed: None,
                start: None,
            },
            steps: exit.steps.clone(),
            at: None,
        };
        let (from, to) = (exit.from, exit.to);
        match self.orders.meets(&actions) {
            Meets::LeftOut => {}
            Meets::BreaksOff => {
                self.orders.give_up_waiting();
                self.goes_to(self.origin);
            }
            Meets::Taken => {
                self.goes_to(to);
                let orders = self.orders.take(actions);
                self.carry_out(orders, fails, from);
            }
        }
    }

    fn carry_out(&mut self, orders: Vec<Order>, fails: bool, from: u32) {
        for order in orders {
            match order {
                Order::Start { nr, .. } => {
                    assert_eq!(self.open, None, "{:?}: two microphones", self.log);
                    let before = self.fates.insert(nr, Fate::Records);
                    assert_eq!(before, None, "{:?}: {nr:?} twice", self.log);
                    self.open = Some(nr);
                    if fails {
                        self.breaks_off();
                    }
                }
                Order::Cut { nr, goes_on_as, .. } => {
                    assert_eq!(self.open, Some(nr), "{:?}", self.log);
                    assert_eq!(goes_on_as, nr, "{:?}: one dictation", self.log);
                    if fails {
                        self.orders.not_cut(nr);
                        self.goes_to(from);
                    }
                }
                Order::End { nr, steps, .. } => {
                    assert_eq!(self.open.take(), Some(nr), "{:?}", self.log);
                    let kept = steps.iter().any(|step| step.action == Action::History);
                    assert!(kept, "{:?}: nothing keeps {nr:?}", self.log);
                    self.works_on(nr);
                }
                Order::Discard { nr, .. } => {
                    assert_eq!(self.open.take(), Some(nr), "{:?}", self.log);
                    self.fates.insert(nr, Fate::Dropped);
                }
                Order::Reveal { nr, .. } => assert_eq!(self.open, Some(nr), "{:?}", self.log),
                Order::PassKey { .. } | Order::Press { .. } => {}
                Order::Cancel(found) => self.cancelled(found),
            }
        }
    }

    fn works_on(&mut self, nr: DictationNr) {
        self.fates.insert(nr, Fate::AtWork);
        self.flows.push(Flow {
            nr,
            cancelled: false,
            forgotten: false,
            pastes: false,
        });
    }

    fn cancelled(&mut self, found: Cancelling) {
        let log = &self.log;
        assert_eq!(found.recording, self.open.is_some(), "{log:?}");
        let known: Vec<&Flow> = self.flows.iter().filter(|flow| !flow.forgotten).collect();
        assert_eq!(found.processing, !known.is_empty(), "{log:?}");
        let fresh = known.iter().any(|flow| !flow.cancelled);
        // One that goes in with nothing newer to be seen can be cut short.
        let shows = self.records().is_some_and(|kind| kind != Secret) && self.open.is_some();
        let goes_in = self.pastes.iter().any(|paste| !paste.cancelled);
        if goes_in && !fresh && !shows {
            assert!(found.inserting, "{log:?}: a text goes in unseen");
        }
        if found.inserting {
            self.pastes.iter_mut().for_each(|one| one.cancelled = true);
        }
        if let Some(nr) = self.open.take() {
            self.fates.insert(nr, Fate::Dropped);
        }
        for flow in &mut self.flows {
            flow.cancelled = true;
        }
    }

    /// The microphone is gone or never opened.
    fn breaks_off(&mut self) {
        let Some(nr) = self.open.take() else {
            return;
        };
        self.fates.insert(nr, Fate::BrokeOff);
        self.orders.broke_off(nr);
        self.goes_to(self.origin);
    }

    fn cancel(&mut self) {
        let orders = self.orders.cancel();
        self.carry_out(orders, false, REST);
        if self.records().is_some() {
            self.goes_to(self.origin);
        }
    }

    /// The flow at `which` ends; the start that waited may fail.
    fn worked(&mut self, which: usize, fails: bool) {
        if self.flows.is_empty() {
            return;
        }
        let flow = self.flows.remove(which % self.flows.len());
        self.fates.insert(flow.nr, Fate::Worked);
        self.says_worked(flow.nr, fails);
    }

    fn says_worked(&mut self, nr: DictationNr, fails: bool) {
        let from = self.state();
        let orders = self.orders.worked(nr);
        self.carry_out(orders, fails, from);
    }

    /// The other workflow's keys apply: in a recording in a state that
    /// records the same, else it stays.
    fn switch(&mut self, to: usize) {
        let to = to % self.drawn.len();
        if to == self.applies {
            return;
        }
        if let Some(kind) = self.records() {
            let states = &self.drawn[to].records;
            let same = states.iter().find(|(_, records)| **records == Some(kind));
            let Some((state, _)) = same else {
                return;
            };
            self.states[to] = *state;
            self.states[self.applies] = REST;
            self.origin = REST;
        } else {
            self.origin = self.states[to];
        }
        self.applies = to;
    }

    fn crash(&mut self) {
        let orders = self.orders.start_over();
        self.carry_out(orders, false, REST);
        for flow in &mut self.flows {
            flow.forgotten = true;
        }
        self.states.iter_mut().for_each(|state| *state = REST);
        self.origin = REST;
    }

    fn happens(&mut self, what: usize, which: usize, fails: bool) {
        self.log.push(format!("{what} {which} {fails}"));
        match what {
            0..=9 => {
                self.log.pop();
                self.exit(which, fails);
            }
            10..=12 => self.worked(which, fails),
            // An end named before, or of a recording that still runs.
            13 => {
                let known: Vec<DictationNr> = self.fates.keys().copied().collect();
                let other = known.iter().cycle().skip(which).take(known.len());
                let works = |nr: &&DictationNr| self.flows.iter().any(|flow| flow.nr == **nr);
                if let Some(nr) = other.clone().find(|nr| !works(nr)) {
                    let orders = self.orders.worked(*nr);
                    assert_eq!(orders, [], "{:?}: another's end", self.log);
                }
            }
            14 => self.cancel(),
            15 => self.breaks_off(),
            16 => self.switch(which),
            17 if which.is_multiple_of(4) => self.crash(),
            // A flow hands its text over, before it ends.
            18 => {
                let may = |flow: &&mut Flow| !flow.cancelled && !flow.pastes;
                if let Some(flow) = self.flows.iter_mut().find(may) {
                    flow.pastes = true;
                    self.orders.inserting(flow.nr);
                    self.pastes.push(Paste {
                        nr: flow.nr,
                        cancelled: false,
                    });
                }
            }
            19 if !self.pastes.is_empty() => {
                let paste = self.pastes.remove(which % self.pastes.len());
                self.orders.inserted(paste.nr);
            }
            // DanyWhere's own field dictated, while the workflow rested.
            20 if self.records().is_none() && self.flows.is_empty() => {
                let nr = self.orders.at_work_from_outside();
                self.works_on(nr);
            }
            _ => {}
        }
    }

    /// Whatever happened: the microphone is open exactly while the queue
    /// says that it records; what it records or waits for is what the state
    /// says; a start waits only for work that isn't over; every recording
    /// that began runs, is worked on, or came to an end that somebody said.
    fn check(&self) {
        let log = &self.log;
        let recorder = self.orders.recorder();
        let (open, says) = match recorder {
            Recorder::Records(kind) => (true, Some(kind)),
            Recorder::Waits(kind) => (false, Some(kind)),
            Recorder::Nothing => (false, None),
        };
        assert_eq!(self.open.is_some(), open, "{log:?}: the microphone");
        assert_eq!(self.records(), says, "{log:?}: the state");
        let waits_for = self.flows.iter().filter(|flow| !flow.forgotten).count();
        assert_eq!(self.orders.at_work(), waits_for > 0, "{log:?}: the work");
        if matches!(recorder, Recorder::Waits(_)) {
            assert!(waits_for > 0, "{log:?}: it waits for nothing");
        }
        for (nr, fate) in &self.fates {
            let is = match fate {
                Fate::Records => self.open == Some(*nr),
                Fate::AtWork => self.flows.iter().any(|flow| flow.nr == *nr),
                Fate::Worked | Fate::Dropped | Fate::BrokeOff => self.open != Some(*nr),
            };
            assert!(is, "{log:?}: {nr:?} is lost ({fate:?})");
        }
    }

    /// Every work ends, every text is in: nothing is left waiting.
    fn comes_to_an_end(&mut self) {
        while !self.flows.is_empty() {
            self.worked(0, false);
            self.check();
        }
        for paste in std::mem::take(&mut self.pastes) {
            self.orders.inserted(paste.nr);
        }
        let waits = matches!(self.orders.recorder(), Recorder::Waits(_));
        assert!(!waits, "{:?}: it waits for ever", self.log);
        let quiet = self.records().is_none();
        assert_eq!(self.orders.is_quiet(), quiet, "{:?}", self.log);
    }
}

fn runs(worlds: usize) {
    let drawn = drawn();
    let mut seed = 0xD1B5_4A32_D192_ED03_u64;
    let mut next = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 16) as usize % below
    };
    let mut reached = BTreeMap::new();
    for _ in 0..worlds {
        let mut world = World {
            drawn: &drawn,
            applies: next(drawn.len()),
            states: vec![REST; drawn.len()],
            origin: REST,
            orders: Orders::default(),
            open: None,
            fates: BTreeMap::new(),
            flows: Vec::new(),
            pastes: Vec::new(),
            log: Vec::new(),
        };
        for _ in 0..next(60) {
            world.happens(next(21), next(64), next(6) == 0);
            world.check();
            let recorder = world.orders.recorder();
            *reached.entry(format!("{recorder:?}")).or_insert(0) += 1;
        }
        world.comes_to_an_end();
    }
    assert_eq!(reached.len(), 7, "it gets everywhere: {reached:?}");
}

#[test]
fn nothing_spoken_is_lost_whatever_fails() {
    runs(20_000);
}

/// `cargo test -p danywhere-core --lib -- --ignored orders::tests::world`
#[test]
#[ignore = "a million random runs take minutes"]
fn nothing_spoken_is_lost_in_many_more_runs() {
    runs(1_000_000);
}
