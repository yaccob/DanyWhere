//! What is typed during a recording reaches the application in the order it was
//! pressed, once each, as the lists of the exits say: from the exits taken
//! (`workflow::orders`) over the plan of the end to the application in front.

use super::*;
use crate::workflow::orders::{Actions, Order, Orders, Source};
use crate::workflow::On;

enum Does {
    Types(&'static str),
    /// The exit on this key, with these steps.
    Takes(&'static str, Vec<Step>),
    /// The recording is cancelled.
    Cancels,
}
use Does::{Cancels, Takes, Types};

/// The application in front, and what the keyboard library holds for it.
#[derive(Default)]
struct Front {
    typed: Vec<(Instant, &'static str)>,
    got: Vec<String>,
}

impl Front {
    fn keys(&mut self, part: &Part) {
        self.got
            .extend(part.keys.iter().map(|key| format!("{key:?}")));
    }
}

impl PartPorts for Front {
    fn goes_into_app(&self) -> bool {
        true
    }
    fn deliver(&mut self, part: &Part) -> Went {
        self.got.push("Text".to_string());
        self.keys(part);
        match part.text {
            Some(Goes::Clipboard) => Went::Elsewhere,
            _ => Went::IntoApp,
        }
    }
    fn append(&mut self, part: &Part) -> Result<(), crate::insertion::InsertError> {
        self.keys(part);
        Ok(())
    }
    fn let_out(&mut self, until: Instant) {
        let out = self.typed.extract_if(.., |(at, _)| *at <= until);
        self.got.extend(out.map(|(_, key)| key.to_string()));
    }
}

fn on(keys: &str) -> Source {
    Source {
        layer: None,
        exit: keys.to_string(),
        on: On::Press,
        keys: Some(keys.to_string()),
        pressed: None,
        start: None,
    }
}

/// What reaches the application, and in how many parts the last end's plan
/// brings it. Each does 10 ms after the one before; the texts go in once all
/// of it is done, and what still waits then comes after them.
fn played(all: Vec<Does>) -> (String, usize) {
    let (mut front, mut orders) = (Front::default(), Orders::default());
    let (mut now, mut ends, mut parts) = (Instant::now(), Vec::new(), 0);
    for does in all {
        now += Duration::from_millis(10);
        let (keys, steps) = match does {
            Types(key) => {
                front.typed.push((now, key));
                continue;
            }
            Takes(keys, steps) => (keys, steps),
            // All of it goes out at once (`typed_keys::Keeper::on_cancelled`).
            Cancels => {
                orders.cancel();
                front.let_out(now);
                continue;
            }
        };
        let (from, at) = (on(keys), Some(now));
        for order in orders.take(Actions { from, steps, at }) {
            let Order::End {
                nr, steps, kept, ..
            } = order
            else {
                continue;
            };
            if !steps.iter().any(|step| step.action == Action::AppendTyped) {
                let (since, until) = kept.unappended().expect("both were taken at a time");
                front.typed.retain(|(at, _)| *at <= since || *at > until);
            }
            orders.worked(nr);
            ends.push((keys, steps, kept));
        }
    }
    for (keys, steps, kept) in ends {
        let kept = if front.typed.is_empty() {
            kept.untimed()
        } else {
            kept
        };
        let plan = plan_after(&steps, key_of(keys), &kept).expect("a plan");
        parts = plan.parts.len();
        run(&plan, &mut front);
    }
    let rest = front.typed.iter().map(|(_, key)| key.to_string());
    let got: Vec<String> = front.got.into_iter().chain(rest).collect();
    (got.join(" "), parts)
}

fn starts() -> Does {
    Takes("space", vec![Step::of(Action::StartRecording)])
}
fn typed() -> Step {
    Step::of(Action::AppendTyped)
}
fn enter() -> Step {
    Step::with_key(Action::SendKey, "Enter")
}
fn its_key() -> Step {
    Step::with_key(Action::SendKey, crate::workflow::PRESSED_KEY)
}
/// The recording ends, its text goes in, then `last`.
fn ends(last: &[Step]) -> Does {
    let ends = [Action::StopRecording, Action::Insert].map(Step::of);
    Takes("Enter", [&ends, last].concat())
}

#[test]
fn what_an_exit_appended_goes_in_whatever_the_end_does_and_only_once() {
    let ending = |last: &[Step]| {
        played(vec![
            starts(),
            Types("a"),
            Takes("tab", vec![typed()]),
            Types("b"),
            ends(last),
        ])
        .0
    };
    assert_eq!(ending(&[]), "Text a");
    assert_eq!(ending(&[typed()]), "Text a b");
}

/// The actions happen in the order in which they were carried out: what an exit
/// appended stands before what the end presses, and what was typed since where
/// the end appends it, if it does.
#[test]
fn what_an_exit_appended_goes_in_before_the_keys_of_the_end() {
    let ending = |exit: &[Step], last: Does| {
        let all = [Types("a"), Takes("tab", exit.to_vec()), Types("b"), last];
        played([starts()].into_iter().chain(all).collect()).0
    };
    let appends = [typed()];
    assert_eq!(ending(&appends, ends(&[enter()])), "Text a Enter");
    let then_the_rest = ends(&[enter(), typed()]);
    assert_eq!(ending(&appends, then_the_rest), "Text a Enter b");
    let the_rest_first = ends(&[typed(), enter()]);
    assert_eq!(ending(&appends, the_rest_first), "Text a b Enter");
    let first = [typed(), its_key()];
    assert_eq!(ending(&first, ends(&[enter()])), "Text a Tab Enter");
    let then = [its_key(), typed()];
    assert_eq!(ending(&then, ends(&[enter()])), "Text Tab a Enter");
    let copies = [Action::StopRecording, Action::Clipboard].map(Step::of);
    let copies = Takes("Enter", [&copies[..], &[enter()]].concat());
    assert_eq!(ending(&appends, copies), "Text a Enter");
}

/// Two exits on the way that append it, before an end with ↩: each stands for
/// what was typed since the one before it, once, and ↩ comes after both.
#[test]
fn what_two_exits_appended_goes_in_before_the_enter_of_the_end() {
    let ending = |last: &[Step]| {
        let (first, second) = (vec![typed()], vec![typed(), its_key()]);
        played(vec![
            starts(),
            Types("a"),
            Takes("f9", first),
            Types("b"),
            Takes("tab", second),
            Types("c"),
            ends(last),
        ])
        .0
    };
    assert_eq!(ending(&[enter()]), "Text a b Tab Enter");
    assert_eq!(ending(&[enter(), typed()]), "Text a b Tab Enter c");
}

/// Cancelled after such an exit: what was typed goes where it was meant to go,
/// the key the exit pressed goes nowhere, and the next dictation takes neither
/// along.
#[test]
fn a_cancel_after_an_exit_that_appends_leaves_nothing_to_the_next_dictation() {
    let next = |last: &[Step]| {
        played(vec![
            starts(),
            Types("a"),
            Takes("tab", vec![typed(), its_key()]),
            Types("b"),
            Cancels,
            starts(),
            Types("c"),
            ends(last),
        ])
        .0
    };
    assert_eq!(next(&[enter()]), "a b Text Enter");
    assert_eq!(next(&[enter(), typed()]), "a b Text Enter c");
}

/// Without the action in the recording: each part of the plan with the
/// milliseconds until which it lets out what was typed, what it puts in and its
/// keys. The exits are taken 10 ms apart.
#[test]
fn a_dictation_that_appends_nothing_on_its_way_is_planned_as_ever() {
    let planned = |exits: Vec<Does>| {
        let (mut orders, began) = (Orders::default(), Instant::now());
        let (mut at, mut last) = (began, Vec::new());
        for exit in exits {
            let Takes(keys, steps) = exit else { continue };
            let from = on(keys);
            last = orders.take(Actions {
                from,
                steps,
                at: Some(at),
            });
            at += Duration::from_millis(10);
        }
        let [Order::End { steps, kept, .. }] = &last[..] else {
            panic!("it ends: {last:?}");
        };
        let plan = plan_after(steps, key_of("Enter"), kept).expect("a plan");
        let until = |part: &Part| part.lets_out.map(|at| (at - began).as_millis());
        let part = |part: &Part| (until(part), part.text.is_some(), part.append().keys.len());
        plan.parts.iter().map(part).collect::<Vec<_>>()
    };
    let tab = || Takes("tab", vec![its_key()]);
    for (last, alone, with_a_key) in [
        (
            vec![],
            vec![(None, true, 0)],
            vec![(None, true, 0), (Some(10), false, 1)],
        ),
        (
            vec![enter()],
            vec![(None, true, 1)],
            vec![(None, true, 0), (Some(10), false, 2)],
        ),
        (
            vec![enter(), typed()],
            vec![(None, true, 1)],
            vec![(None, true, 0), (Some(10), false, 2)],
        ),
        (
            vec![typed(), enter()],
            vec![(None, true, 0), (Some(10), false, 1)],
            vec![(None, true, 0), (Some(10), false, 1), (Some(20), false, 1)],
        ),
    ] {
        assert_eq!(planned(vec![starts(), ends(&last)]), alone, "{last:?}");
        let kept = planned(vec![starts(), tab(), ends(&last)]);
        assert_eq!(kept, with_a_key, "{last:?}");
    }
}

#[test]
fn an_appended_key_stands_where_it_was_pressed() {
    let ending = |last: &[Step]| {
        played(vec![
            starts(),
            Types("a"),
            Takes("tab", vec![its_key()]),
            Types("b"),
            ends(last),
        ])
        .0
    };
    assert_eq!(ending(&[typed()]), "Text a Tab b");
    assert_eq!(ending(&[]), "Text Tab");
}

#[test]
fn the_list_of_an_exit_is_the_order() {
    let at_the_end = |last: &[Step]| played(vec![starts(), Types("a"), ends(last), Types("b")]).0;
    assert_eq!(at_the_end(&[typed(), enter()]), "Text a Enter b");
    assert_eq!(at_the_end(&[enter(), typed()]), "Text Enter a b");
    let before = |steps| {
        played(vec![
            starts(),
            Types("a"),
            Takes("tab", steps),
            Types("b"),
            ends(&[typed()]),
        ])
        .0
    };
    assert_eq!(before(vec![typed(), its_key()]), "Text a Tab b");
    assert_eq!(before(vec![its_key(), typed()]), "Text Tab a b");
}

#[test]
fn the_same_after_an_end_that_inserts_nothing() {
    let copies = [
        Action::StopRecording,
        Action::Clipboard,
        Action::AppendTyped,
    ]
    .map(Step::of);
    let ends = Takes("Enter", [&copies[..], &[enter()]].concat());
    let all = vec![
        starts(),
        Types("a"),
        Takes("tab", vec![its_key()]),
        Types("b"),
        ends,
    ];
    assert_eq!(played(all).0, "Text a Tab b Enter");
}

/// What was typed for the first one, whose text isn't in yet, is not the
/// second one's to throw away.
#[test]
fn an_end_throws_away_only_what_was_typed_since_its_recording_began() {
    let first = [starts(), Types("a"), ends(&[typed()]), Types("b")];
    let second = [starts(), Types("c"), ends(&[])];
    assert_eq!(
        played(first.into_iter().chain(second).collect()).0,
        "Text Text a b"
    );
}

/// Nothing typed, or the action last, as every end has it out of the box: one
/// insertion, nothing between.
#[test]
fn an_ordinary_dictation_goes_in_as_one_part() {
    let one = |text: &str| (text.to_string(), 1);
    for last in [&[typed(), enter()], &[enter(), typed()]] {
        let kept = Takes("tab", vec![its_key()]);
        assert_eq!(
            played(vec![starts(), kept, ends(last)]),
            one("Text Tab Enter")
        );
    }
    let out_of_the_box = ends(&[enter(), typed()]);
    let all = vec![starts(), Types("a"), out_of_the_box];
    assert_eq!(played(all), one("Text Enter a"));
}
