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
}
use Does::{Takes, Types};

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
        };
        let from = Source {
            layer: None,
            exit: keys.to_string(),
            on: On::Press,
            keys: Some(keys.to_string()),
            start: None,
        };
        let at = Some(now);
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
