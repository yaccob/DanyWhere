//! A run of a complete workflow over the queue, no more than the tests need:
//! the exit of an event in a state, left out where the queue says so. The
//! workflow's own evaluator is another module's; the state here is a number.

use serde_json::Value;

use super::super::*;
use crate::workflow::{Exit, REST};

pub(super) const CASES: &str = include_str!("../../tests/rules_cases.json");
pub(crate) const FACTORY: &str = include_str!("../../factory-macos.json");

fn exits_of(workflow: &Value) -> Vec<Exit> {
    serde_json::from_value(workflow["exits"].clone()).unwrap()
}

/// The exits of the factory's workflow on macOS.
pub(crate) fn factory() -> Vec<Exit> {
    exits_of(&serde_json::from_str(FACTORY).unwrap())
}

/// The ways that begin while a dictation is worked on: the name, the exits
/// of the workflow, and the way. Without the one on which a key no exit
/// names drops a secret recording: that is the evaluator's word, and
/// `side_by_side` plays all of them with it.
pub(crate) fn ways_at_work() -> Vec<(String, Vec<Exit>, Vec<Value>)> {
    let cases: Value = serde_json::from_str(CASES).unwrap();
    let cases = cases["cases"].as_array().unwrap();
    let mut ways = Vec::new();
    for case in cases.iter().filter(|case| case["at_work"] == true) {
        let name = case["workflow"].as_str().unwrap();
        let drawn = cases
            .iter()
            .find(|one| one["workflow"] == name && one["exits"].is_array());
        let exits = drawn.map_or_else(factory, exits_of);
        let names = case["names"].as_array().unwrap();
        for (way_name, way) in names.iter().zip(case["ways"].as_array().unwrap()) {
            let way = way.as_array().unwrap().clone();
            if way.iter().any(|step| step["keys"] == "other") {
                continue;
            }
            ways.push((format!("{name}: {way_name}"), exits.clone(), way));
        }
    }
    ways
}

/// `ctrl+space` is down until `space` goes up.
fn main_key(keys: &str) -> &str {
    keys.rsplit('+').next().unwrap_or(keys)
}

pub(crate) struct Player {
    exits: Vec<Exit>,
    pub state: u32,
    pub orders: Orders,
    /// Every order, in its order.
    pub did: Vec<Order>,
    /// How many texts came out.
    pub texts: u32,
    /// The dictation being worked on.
    works: Option<DictationNr>,
    /// Whether a cancel cut it short.
    cancelled: bool,
    /// The next cut of a recording fails.
    pub cut_fails: bool,
}

impl Player {
    /// At rest while the last dictation is worked on.
    pub(crate) fn at_work(exits: &[Exit]) -> Self {
        let mut orders = Orders::default();
        let nr = orders.at_work_from_outside();
        Self {
            exits: exits.to_vec(),
            state: REST,
            orders,
            did: Vec::new(),
            texts: 0,
            works: Some(nr),
            cancelled: false,
            cut_fails: false,
        }
    }

    /// `on` as the files name it, and `worked`: the dictation is worked
    /// through.
    pub(crate) fn does(&mut self, on: &str, keys: &str) {
        match on {
            "worked" => {
                let nr = self.works.take().expect("one is worked on");
                self.texts += u32::from(!self.cancelled);
                self.cancelled = false;
                let orders = self.orders.worked(nr);
                self.carry_out(orders);
            }
            "cancel" => {
                let orders = self.orders.cancel();
                // Every way here leaves from rest.
                self.state = REST;
                self.carry_out(orders);
            }
            _ => self.key(&On::from(on.to_string()), keys),
        }
    }

    fn key(&mut self, on: &On, keys: &str) {
        let here = |exit: &&Exit| exit.from == self.state && exit.on == *on;
        let named = |exit: &Exit| exit.keys.clone().unwrap_or_default();
        let mut here = self.exits.iter().filter(here);
        // The ways of the rules name only the main key.
        let exit = here
            .clone()
            .find(|exit| same_press(&named(exit), keys))
            .or_else(|| here.find(|exit| main_key(&named(exit)) == main_key(keys)));
        let Some(exit) = exit.cloned() else {
            return;
        };
        let starts = |step: &Step| STARTS.iter().any(|(start, _)| *start == step.action);
        // The first start at rest is the one a command asks for too.
        let at_rest = |start: &&Exit| start.from == REST && start.steps.iter().any(starts);
        let mut asked = self.exits.iter().filter(at_rest);
        let asked = asked.find(|start| {
            main_key(&named(start)) == main_key(&named(&exit)) && start.on == exit.on
        });
        let mut keys = self.exits.iter().filter(at_rest);
        let first = keys.find(|start| start.on == On::Press).map(named);
        let start = asked.map(|start| match (&start.on, first) {
            (On::Press, Some(first)) if main_key(&first) != main_key(&named(start)) => named(start),
            _ => "start".to_string(),
        });
        let before = self.state;
        let actions = Actions {
            from: Source {
                layer: None,
                exit: exit.id,
                on: exit.on,
                keys: exit.keys,
                pressed: None,
                start,
            },
            steps: exit.steps,
            at: None,
        };
        match self.orders.meets(&actions) {
            Meets::LeftOut => {}
            Meets::BreaksOff => {
                self.orders.give_up_waiting();
                self.state = REST;
            }
            Meets::Taken => {
                self.state = exit.to;
                let orders = self.orders.take(actions);
                let cut = orders.iter().find_map(|order| match order {
                    Order::Cut { nr, .. } => Some(*nr),
                    _ => None,
                });
                self.carry_out(orders);
                if let Some(nr) = cut.filter(|_| std::mem::take(&mut self.cut_fails)) {
                    self.orders.not_cut(nr);
                    self.state = before;
                }
            }
        }
    }

    fn carry_out(&mut self, orders: Vec<Order>) {
        for order in &orders {
            match order {
                Order::End { nr, .. } => self.works = Some(*nr),
                Order::Cancel(found) => self.cancelled |= found.processing,
                _ => {}
            }
        }
        self.did.extend(orders);
    }

    /// As `tells.shown` of the rules says it.
    pub(crate) fn shown(&self) -> &'static str {
        match self.orders.recorder() {
            Recorder::Records(_) => "records",
            Recorder::Waits(_) => "waits",
            Recorder::Nothing => "nothing",
        }
    }
}
