//! What is typed while one dictation is worked on and the next one already
//! records: each key goes in with the dictation it was typed for, from the
//! exits taken (`workflow::orders`) over the plan of each end to what the
//! keyboard library lets out (`typed_keys::Keeper`).

use super::*;
use crate::transcription_coordinator::RecordingPhase;
use crate::typed_keys::Delivering;
use crate::workflow::orders::{Actions, DictationNr, KeptKeys, Order, Orders, Source};
use crate::workflow::On;
use std::time::Duration;

/// A dictation whose recording ended.
struct Ended {
    nr: DictationNr,
    session: u64,
    steps: Vec<Step>,
    kept: KeptKeys,
    /// Its paste thread, once its text is ready.
    delivering: Option<Delivering>,
}

/// A person who dictates, and the application in front. Each thing happens
/// 10 ms after the one before.
struct Desk {
    ports: Ports,
    sluice: Arc<Sluice>,
    orders: Orders,
    now: Instant,
    /// When the last start was asked for.
    asked: Instant,
    /// The recording session of the last recording.
    session: u64,
    ended: VecDeque<Ended>,
}

impl Desk {
    fn new() -> Self {
        let mut ports = Ports::new();
        let sluice = Arc::new(Sluice::new(Arc::clone(&ports.calls)));
        ports.typed = Some(Arc::clone(&sluice) as Arc<dyn TypedKeys>);
        let now = Instant::now();
        Self {
            ports,
            sluice,
            orders: Orders::default(),
            now,
            asked: now,
            session: 0,
            ended: VecDeque::new(),
        }
    }

    fn takes(&mut self, steps: Vec<Step>) {
        self.now += Duration::from_millis(10);
        let from = Source {
            layer: None,
            exit: "one".to_string(),
            on: On::Press,
            keys: Some("Enter".to_string()),
            pressed: None,
            start: None,
        };
        let at = Some(self.now);
        let orders = self.orders.take(Actions { from, steps, at });
        self.carries_out(orders);
    }

    fn carries_out(&mut self, orders: Vec<Order>) {
        for order in orders {
            match order {
                Order::Start { .. } => {
                    self.session += 1;
                    self.sluice
                        .phase_of(RecordingPhase::Started, self.session, self.asked);
                }
                Order::End {
                    nr, steps, kept, ..
                } => {
                    if !steps.iter().any(|step| step.action == Action::AppendTyped) {
                        let (since, until) = kept.unappended().expect("both were at a time");
                        let mut held = self.sluice.held.lock().unwrap();
                        held.retain(|(at, _)| *at <= since || *at > until);
                    }
                    self.ended.push_back(Ended {
                        nr,
                        session: self.session,
                        steps,
                        kept,
                        delivering: None,
                    });
                }
                _ => panic!("nothing else is done here: {order:?}"),
            }
        }
    }

    /// The key that starts a recording goes down; while a dictation is worked
    /// on, the recording begins once that is over.
    fn starts(&mut self) -> &mut Self {
        self.asked = self.now + Duration::from_millis(10);
        self.takes(vec![Step::of(Action::StartRecording)]);
        self
    }

    fn types(&mut self, key: &'static str) -> &mut Self {
        self.now += Duration::from_millis(10);
        self.sluice.type_key_at(key, self.now);
        self
    }

    /// The recording ends, its text goes in, then `last`.
    fn ends(&mut self, last: &[Step]) -> &mut Self {
        let ends = [Action::StopRecording, Action::Insert].map(Step::of);
        self.takes([&ends, last].concat());
        self
    }

    /// The work of the dictation ended last is over: its paste thread starts,
    /// and a start that waited begins. Recognizing takes longer than the keys let
    /// out before need to get there.
    fn is_ready(&mut self) -> &mut Self {
        self.sluice.wait_until_out(Duration::from_secs(2));
        let ended = self.ended.back_mut().expect("one ended");
        ended.delivering = Some(Delivering::begin(self.ports.typed.clone(), ended.session));
        self.sluice.finished_of(ended.session);
        let nr = ended.nr;
        let orders = self.orders.worked(nr);
        self.carries_out(orders);
        self
    }

    /// The text of the oldest one goes in, and its paste thread ends.
    fn arrives(&mut self) -> &mut Self {
        let ended = self.ended.pop_front().expect("one ended");
        let kept = match self.sluice.held.lock().unwrap().is_empty() {
            true => ended.kept.untimed(),
            false => ended.kept,
        };
        let enter = crate::end_run::key_of("Enter");
        let plan = crate::end_run::plan_after(&ended.steps, enter, &kept).expect("a plan");
        deliver_plan(&self.ports, &with_accessibility(), &plan, "");
        drop(ended.delivering);
        self
    }

    fn cancels(&mut self) -> &mut Self {
        self.orders.cancel();
        self.sluice
            .phase_of(RecordingPhase::Cancelled, self.session, self.now);
        self
    }

    /// What the application got so far.
    fn got(&self) -> String {
        self.sluice.wait_until_out(Duration::from_secs(2));
        let calls = self.ports.calls();
        let mut got = Vec::new();
        for call in &calls {
            if let Some(key) = call.strip_prefix("typed ") {
                got.push(key);
            }
            if call.starts_with("paste \"Hello\"") {
                got.push("Text");
            }
            if call.contains("{Enter}") {
                got.push("Enter");
            }
        }
        got.join(" ")
    }
}

fn typed() -> Step {
    Step::of(Action::AppendTyped)
}

/// Two dictations that end through `last`: "a" typed in the first one, "b"
/// while it is worked on, "c" in the second, asked for before the first text
/// is there and begun before that is in.
fn two_in_a_row(last: &[Step]) -> String {
    let mut desk = Desk::new();
    desk.starts().types("a").ends(last).types("b").starts();
    desk.is_ready().types("c").arrives().ends(last);
    desk.is_ready().arrives().got()
}

#[test]
fn what_was_typed_for_one_dictation_comes_before_the_text_of_the_next() {
    for (last, got) in [
        (vec![typed(), key("Enter")], "Text a Enter b Text c Enter"),
        (vec![key("Enter"), typed()], "Text Enter a b Text Enter c"),
        // The end throws away what was typed in its recording.
        (vec![key("Enter")], "Text Enter b Text Enter"),
    ] {
        assert_eq!(two_in_a_row(&last), got, "{last:?}");
    }
}

/// At once, not with the next text.
#[test]
fn what_was_typed_for_one_dictation_comes_while_the_next_one_records() {
    let last = [typed(), key("Enter")];
    let mut desk = Desk::new();
    desk.starts().types("a").ends(&last).types("b").starts();
    desk.is_ready().types("c").arrives();
    assert_eq!(desk.got(), "Text a Enter b");
    assert_eq!(desk.cancels().got(), "Text a Enter b c");
}

/// What is typed while the recording is asked for and not yet begun is typed
/// for it, and so is what is typed while the keys before it go out.
#[test]
fn what_is_typed_for_the_next_dictation_waits_from_its_start_on() {
    let last = [key("Enter"), typed()];
    let mut desk = Desk::new();
    desk.starts().types("a").ends(&last).types("b").starts();
    desk.types("c").is_ready().arrives().types("d");
    assert_eq!(desk.got(), "Text Enter a b");
    desk.types("e").ends(&last).is_ready().arrives();
    assert_eq!(desk.got(), "Text Enter a b Text Enter c d e");
}

#[test]
fn a_next_dictation_cancelled_before_the_first_text_is_in_changes_nothing() {
    let last = [typed(), key("Enter")];
    let mut desk = Desk::new();
    desk.starts().types("a").ends(&last).types("b").starts();
    desk.is_ready().types("c").cancels();
    assert_eq!(desk.got(), "", "the first text is still to come");
    assert_eq!(desk.arrives().got(), "Text a Enter b c");
}

#[test]
fn of_three_dictations_in_a_row_each_has_its_own_keys() {
    for (last, got) in [
        (
            vec![typed(), key("Enter")],
            "Text a Enter b Text c Enter d Text e Enter f",
        ),
        (
            vec![key("Enter"), typed()],
            "Text Enter a b Text Enter c d Text Enter e f",
        ),
    ] {
        let mut desk = Desk::new();
        desk.starts().types("a").ends(&last).types("b").starts();
        desk.is_ready().types("c").arrives();
        desk.ends(&last).types("d").starts();
        desk.is_ready().types("e").arrives();
        desk.ends(&last).types("f").is_ready().arrives();
        assert_eq!(desk.got(), got, "{last:?}");
    }
}

/// The next text may go in at that very moment, which no key may split.
#[test]
fn nothing_typed_goes_out_while_the_next_text_is_on_its_way() {
    let last = [key("Enter"), typed()];
    let mut desk = Desk::new();
    desk.starts().types("a").ends(&last).types("b").starts();
    desk.is_ready().types("c").ends(&last).is_ready();
    assert_eq!(desk.arrives().got(), "Text Enter");
    assert_eq!(desk.arrives().got(), "Text Enter Text Enter a b c");
}
