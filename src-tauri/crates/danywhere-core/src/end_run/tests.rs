use super::*;
use crate::end_keys::EndKey;

const MAC: KeyPlatform = KeyPlatform::Macos;

/// What reached the ports, as words, and how each answers.
#[derive(Default)]
struct Recorder {
    calls: Vec<String>,
    /// Not into the application in front: clipboard, service, History.
    elsewhere: bool,
    /// The dictation's text fails.
    text_fails: bool,
    /// The part of this index without the text fails.
    append_fails: Option<usize>,
    appends: usize,
    /// Escape comes once this many calls reached the ports.
    cancel_after: Option<usize>,
    /// The text waits for the person's key as Escape comes.
    text_waits: bool,
}

impl PartPorts for Recorder {
    fn goes_into_app(&self) -> bool {
        !self.elsewhere
    }

    fn deliver(&mut self, part: &Part) -> Went {
        self.calls
            .push(format!("{:?} + {:?}", part.text.unwrap(), part.value(MAC)));
        if self.text_waits && self.cancelled() {
            Went::Cancelled
        } else if self.text_fails {
            Went::Failed
        } else if self.elsewhere || part.text == Some(Goes::Clipboard) {
            Went::Elsewhere
        } else {
            Went::IntoApp
        }
    }

    fn append(&mut self, part: &Part) -> Result<(), crate::insertion::InsertError> {
        self.calls.push(format!("append {:?}", part.value(MAC)));
        let index = self.appends;
        self.appends += 1;
        if self.append_fails == Some(index) {
            Err("the key wasn't sent".into())
        } else {
            Ok(())
        }
    }

    fn let_out(&mut self, _until: Instant) {
        self.calls.push("let out".to_string());
    }

    fn cancelled(&self) -> bool {
        self.cancel_after
            .is_some_and(|after| self.calls.len() >= after)
    }
}

fn insert() -> Step {
    Step::of(Action::Insert)
}

fn key(name: &str) -> Step {
    Step::with_key(Action::SendKey, name)
}

fn text(text: &str) -> Step {
    Step::type_text(text)
}

fn calls(steps: &[Step], recorder: Recorder) -> (Vec<String>, Ran) {
    let plan = plan(steps).expect("a plan");
    let mut recorder = recorder;
    let ran = run(&plan, &mut recorder);
    (recorder.calls, ran)
}

#[test]
fn todays_order_is_one_part_with_the_ends_value() {
    for value in ["", r"\s", "{Enter}", r"\s{Tab}{Enter}", r" ok\n{Enter}"] {
        let end = EndKey {
            append_text: value.to_string(),
            ..EndKey::default()
        };
        let steps = crate::end_steps::delivery_steps(&end, MAC);
        let plan = plan(&steps).expect("a plan");
        let part = plan.one_part().expect("one part");
        assert_eq!(part.text, Some(Goes::Insert), "{value}");
        assert_eq!(
            part.append(),
            crate::append_text::for_value(value),
            "{value}"
        );
        assert_eq!(
            plan.text_with("hello"),
            crate::append_text::text_to_paste("hello".to_string(), value),
            "{value}"
        );
    }
}

#[test]
fn a_key_before_the_text() {
    let (calls, ran) = calls(&[key("Tab"), insert()], Recorder::default());
    assert_eq!(calls, ["append \"{Tab}\"", "Insert + \"\""]);
    assert_eq!(ran.stopped, None);
}

#[test]
fn a_text_between_two_keys() {
    let (calls, ran) = calls(
        &[insert(), key("Tab"), text("Kind regards"), key("Enter")],
        Recorder::default(),
    );
    assert_eq!(
        calls,
        ["Insert + \"{Tab}\"", "append \"Kind regards{Enter}\""]
    );
    assert_eq!(ran.parts, [0, 1]);
}

#[test]
fn onto_the_clipboard_at_one_exit_and_not_at_another() {
    let (on_clipboard, ran) = calls(
        &[Step::of(Action::Clipboard), text(" (sent)")],
        Recorder::default(),
    );
    assert_eq!(on_clipboard, ["Clipboard + \" (sent)\""]);
    assert_eq!(ran.stopped, None);
    let (inserted, _) = calls(&[insert(), text(" (sent)")], Recorder::default());
    assert_eq!(inserted, ["Insert + \" (sent)\""]);
    // Its texts around the text, for the clipboard.
    let plan = plan(&[text("> "), Step::of(Action::Clipboard), text("!")]).unwrap();
    assert_eq!(plan.text_with("hello"), "> hello!");
}

#[test]
fn a_clipboard_exit_types_nothing_into_the_application() {
    // The settings would insert (`goes_into_app`), but the exit's own step
    // puts the text on the clipboard: the texts around it go there with it.
    let steps = [text("> "), Step::of(Action::Clipboard), text("!")];
    let (calls, ran) = calls(&steps, Recorder::default());
    assert_eq!(calls, ["Clipboard + \"!\""]);
    assert_eq!(ran.parts, [1]);
    assert_eq!(ran.stopped, None);
}

#[test]
fn an_exit_that_neither_inserts_nor_copies_has_no_parts() {
    // Only History: the text stays there, nothing is typed or pressed.
    let plan = plan(&[
        Step::of(Action::StopRecording),
        Step::of(Action::Recognize),
        Step::of(Action::History),
    ])
    .unwrap();
    assert_eq!(plan, Plan::default());
    assert_eq!(plan.text_part(), None);
    let mut recorder = Recorder::default();
    let ran = run(&plan, &mut recorder);
    assert!(recorder.calls.is_empty());
    assert_eq!(
        ran,
        Ran {
            parts: vec![],
            stopped: None
        }
    );
}

#[test]
fn post_processing_at_each_exit_is_left_to_the_flow() {
    let with = plan(&[
        Step::of(Action::StopRecording),
        Step::of(Action::Recognize),
        Step {
            prompt_id: Some("prompt_1797000000001".to_string()),
            ..Step::of(Action::PostProcess)
        },
        Step::of(Action::History),
        insert(),
        key("Enter"),
    ])
    .unwrap();
    let without = plan(&[Step::of(Action::History), insert(), key("Enter")]).unwrap();
    assert_eq!(with, without);
}

// ---- Table 2: a failure at each place in the order -----------------------

#[test]
fn no_key_after_a_text_that_failed() {
    let (calls, ran) = calls(
        &[insert(), key("Tab"), text("x"), key("Enter")],
        Recorder {
            text_fails: true,
            ..Recorder::default()
        },
    );
    assert_eq!(calls, ["Insert + \"{Tab}\""]);
    assert_eq!(ran.stopped, Some((0, Stop::TextFailed)));
    assert!(ran.parts.is_empty(), "a text that failed didn't happen");
}

#[test]
fn no_key_after_a_text_that_went_elsewhere() {
    // Without Accessibility, pasting off: the clipboard or the service.
    let (calls, ran) = calls(
        &[key("Tab"), insert(), key("Enter"), text("x"), key("Enter")],
        Recorder {
            elsewhere: true,
            ..Recorder::default()
        },
    );
    assert_eq!(calls, ["Insert + \"{Enter}\""], "the key before isn't sent");
    assert_eq!(ran.stopped, Some((1, Stop::TextElsewhere)));
}

#[test]
fn no_text_after_a_key_before_it_that_failed() {
    let (calls, ran) = calls(
        &[key("Tab"), insert(), key("Enter")],
        Recorder {
            append_fails: Some(0),
            ..Recorder::default()
        },
    );
    assert_eq!(calls, ["append \"{Tab}\""]);
    assert!(ran.parts.is_empty());
    assert_eq!(
        ran.stopped,
        Some((0, Stop::BeforeTextFailed("the key wasn't sent".into())))
    );
}

#[test]
fn nothing_after_a_key_after_the_text_that_failed() {
    let (calls, ran) = calls(
        &[
            insert(),
            key("Tab"),
            text("a"),
            key("Tab"),
            text("b"),
            key("Enter"),
        ],
        Recorder {
            append_fails: Some(0),
            ..Recorder::default()
        },
    );
    assert_eq!(calls, ["Insert + \"{Tab}\"", "append \"a{Tab}\""]);
    assert_eq!(
        ran.stopped,
        Some((1, Stop::AfterTextFailed("the key wasn't sent".into())))
    );
    assert_eq!(ran.parts, [0], "the part that failed didn't happen");
}

#[test]
fn escape_after_the_text_stops_what_follows_it() {
    let (calls, ran) = calls(
        &[key("Tab"), insert(), key("Tab"), text("a"), key("Enter")],
        Recorder {
            cancel_after: Some(1),
            ..Recorder::default()
        },
    );
    // Before the text Escape changes nothing, as during a paste.
    assert_eq!(calls, ["append \"{Tab}\"", "Insert + \"{Tab}\""]);
    assert_eq!(ran.stopped, Some((2, Stop::Cancelled)));
}

/// A part that waits for a key the person holds gives up at an Escape, and
/// nothing after it runs: the text itself, or a key before it.
#[test]
fn escape_while_a_part_waits_for_the_persons_key_ends_the_steps_there() {
    let steps = [key("Tab"), insert(), key("Tab")];
    let (text, ran) = calls(
        &steps,
        Recorder {
            cancel_after: Some(2),
            text_waits: true,
            ..Recorder::default()
        },
    );
    assert_eq!(text, ["append \"{Tab}\"", "Insert + \"{Tab}\""]);
    assert_eq!(ran.stopped, Some((1, Stop::Cancelled)));
    assert_eq!(ran.parts, [0]);
    let (before, ran) = calls(
        &steps,
        Recorder {
            cancel_after: Some(1),
            append_fails: Some(0),
            ..Recorder::default()
        },
    );
    assert_eq!(before, ["append \"{Tab}\""]);
    assert_eq!(ran.stopped, Some((0, Stop::Cancelled)));
}

// ---- The keys kept during the recording ----------------------------------

#[test]
fn kept_keys_follow_the_text_before_what_the_end_types_and_presses() {
    let kept = |keys: &[&str]| KeptKeys {
        keys: keys
            .iter()
            .map(|key| (Some(key.to_string()), None))
            .collect(),
        ..KeptKeys::default()
    };
    let after = |steps: &[Step], keys: &[&str]| plan_after(steps, None, &kept(keys));
    let ends = [insert(), text("x"), key("Enter")];
    let own = [insert(), key("tab"), key("space"), text("x"), key("Enter")];
    assert_eq!(after(&ends, &["tab", "space"]), plan(&own));
    // Where no text goes in, all of them follow the end's work.
    let all = "append \"{Tab}{Enter}\"";
    let copies = [key("Enter"), Step::of(Action::Clipboard), text("x")];
    let keeps = [Step::of(Action::History), key("Enter")];
    for (steps, calls) in [
        (&copies[..], &["Clipboard + \"x\"", all][..]),
        (&keeps, &[all]),
    ] {
        let mut recorder = Recorder::default();
        run(&after(steps, &["tab"]).unwrap(), &mut recorder);
        assert_eq!(recorder.calls, calls);
    }
}

// ---- What the delivery refuses itself ------------------------------------

#[test]
fn a_plan_the_checks_refuse_is_refused_here_too() {
    let cases: Vec<(Vec<Step>, Refused)> = vec![
        (vec![text("x")], Refused::TextWithoutDelivery),
        (
            vec![insert(), Step::of(Action::Clipboard)],
            Refused::TwoDeliveries,
        ),
        (vec![insert(), insert()], Refused::TwoDeliveries),
        (
            vec![insert(), Step::of(Action::Unknown("dance".to_string()))],
            Refused::UnknownStep("dance".to_string()),
        ),
        (
            vec![insert(), key("Hyper+Q")],
            Refused::UnknownKey("Hyper+Q".to_string()),
        ),
    ];
    for (steps, refused) in cases {
        assert_eq!(plan(&steps), Err(refused), "{steps:?}");
    }
}

#[test]
fn every_platforms_key_names_read() {
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        let end = EndKey {
            append_text: "{Cmd+Enter}{Ctrl+Enter}{Shift+Enter}{Tab}{Enter}".to_string(),
            ..EndKey::default()
        };
        let plan = plan(&crate::end_steps::delivery_steps(&end, platform)).unwrap();
        assert_eq!(
            plan.one_part().unwrap().keys,
            [
                AppendKey::CmdEnter,
                AppendKey::CtrlEnter,
                AppendKey::ShiftEnter,
                AppendKey::Tab,
                AppendKey::Enter
            ],
            "{platform:?}"
        );
    }
}

#[test]
fn history_keeps_what_follows_the_text() {
    let plan = plan(&[key("Tab"), insert(), text("a"), key("Enter"), text("b")]).unwrap();
    let after: Vec<String> = plan
        .after_text()
        .iter()
        .map(|part| part.value(MAC))
        .collect();
    assert_eq!(after, ["a{Enter}", "b"]);
}

// ---- Two dictations ------------------------------------------------------

#[test]
fn a_second_dictation_waits_for_the_firsts_steps() {
    use std::sync::{Arc, Mutex as StdMutex};
    let log = Arc::new(StdMutex::new(Vec::<String>::new()));
    let step = |who: &'static str, log: Arc<StdMutex<Vec<String>>>| {
        move || {
            for part in 0..3 {
                log.lock().unwrap().push(format!("{who}{part}"));
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    };
    let turn = Arc::new(DeliveryTurn::default());
    let first = std::thread::spawn({
        let (deliver, turn) = (step("a", Arc::clone(&log)), Arc::clone(&turn));
        move || turn.take(deliver)
    });
    std::thread::sleep(Duration::from_millis(5));
    let second = std::thread::spawn({
        let (deliver, turn) = (step("b", Arc::clone(&log)), Arc::clone(&turn));
        move || turn.take(deliver)
    });
    first.join().unwrap();
    second.join().unwrap();
    let log = log.lock().unwrap().clone();
    assert!(
        log == ["a0", "a1", "a2", "b0", "b1", "b2"] || log == ["b0", "b1", "b2", "a0", "a1", "a2"],
        "{log:?}"
    );
}

#[test]
fn a_delivery_that_hangs_holds_the_next_only_so_long() {
    let (hold, held) = std::sync::mpsc::channel::<()>();
    let (started, start) = std::sync::mpsc::channel::<()>();
    let turn = std::sync::Arc::new(DeliveryTurn::default());
    let hanging_turn = std::sync::Arc::clone(&turn);
    let hanging = std::thread::spawn(move || {
        hanging_turn.take(|| {
            started.send(()).unwrap();
            let _ = held.recv_timeout(Duration::from_secs(5));
        })
    });
    start.recv().unwrap();
    let began = Instant::now();
    let ran = turn.take_within(Duration::from_millis(100), || true);
    assert!(ran);
    assert!(began.elapsed() >= Duration::from_millis(100));
    assert!(began.elapsed() < Duration::from_secs(2));
    hold.send(()).unwrap();
    hanging.join().unwrap();
}

/// The delivery under way waits for a key the person holds, three times as
/// long as the next one waits for its turn: that one still comes after it.
#[test]
fn a_delivery_that_waits_for_the_persons_key_keeps_its_turn() {
    use std::sync::{mpsc, Arc};
    let turn = Arc::new(DeliveryTurn::default());
    let (went, order) = mpsc::channel();
    let (holds, held) = mpsc::channel();
    let first = std::thread::spawn({
        let (turn, went) = (Arc::clone(&turn), went.clone());
        move || {
            turn.take(|| {
                turn.while_a_key_is_held(|| {
                    holds.send(()).unwrap();
                    std::thread::sleep(Duration::from_millis(600));
                });
                std::thread::sleep(Duration::from_millis(50));
                went.send("first").unwrap();
            })
        }
    });
    held.recv().unwrap();
    turn.take_within(Duration::from_millis(200), || went.send("second").unwrap());
    first.join().unwrap();
    assert_eq!(order.try_iter().collect::<Vec<_>>(), ["first", "second"]);
}

// --- Probe of the reading after the fifth round ---

// `paste_turn` says "the texts go in in the order their pastes began to
// wait". Before a dictation's paste reaches the pastes' turn it waits for
// the deliveries' turn: of two dictations that wait behind a third, the one
// that began to wait later is not to deliver first. Each waiter starts only
// once the one before it is in the queue, by the queue's own count, never
// after a pause: a pause let a busy machine start the later one first.
#[test]
fn probe_the_delivery_that_waited_first_takes_the_turn_first() {
    use std::sync::{mpsc, Arc};
    fn queued(turn: &DeliveryTurn, count: usize) {
        let until = Instant::now() + Duration::from_secs(10);
        while turn.waiting() < count {
            assert!(Instant::now() < until, "{count} deliveries never waited");
            std::thread::yield_now();
        }
    }
    let mut later_first = 0;
    for _ in 0..60u32 {
        let turn = Arc::new(DeliveryTurn::default());
        let (taken, is_taken) = mpsc::channel();
        let (release, released) = mpsc::channel::<()>();
        let holder = {
            let turn = Arc::clone(&turn);
            std::thread::spawn(move || {
                turn.take(|| {
                    taken.send(()).unwrap();
                    released.recv().unwrap();
                })
            })
        };
        is_taken.recv().unwrap();
        let (took, order) = mpsc::channel();
        let waiter = |name: &'static str| {
            let (turn, took) = (Arc::clone(&turn), took.clone());
            std::thread::spawn(move || turn.take(|| took.send(name).unwrap()))
        };
        let first = waiter("first");
        queued(&turn, 1);
        let second = waiter("second");
        queued(&turn, 2);
        release.send(()).unwrap();
        holder.join().unwrap();
        first.join().unwrap();
        second.join().unwrap();
        if order.recv().unwrap() == "second" {
            later_first += 1;
        }
    }
    assert_eq!(
        later_first, 0,
        "of 60 times, the delivery that began to wait later took the turn first"
    );
}

// ---- Any key ----------------------------------------------------------------

#[test]
fn any_key_follows_the_text() {
    for name in ["space", "shift+f9"] {
        let plan = plan(&[insert(), key(name)]).expect(name);
        let part = plan.one_part().expect("one part");
        assert_eq!(part.keys.len(), 1, "{name}");
        // The platform reads the very key out of the value it gets.
        let read = crate::append_text::for_value(&part.value(MAC));
        assert_eq!(read, part.append(), "{name}");
        assert_eq!(part.recorded().keys, [], "{name}");
    }
}

#[test]
fn what_the_log_says_of_a_plan_refused_names_no_key() {
    let refused = plan(&[key("Hyper+Q"), insert()]).unwrap_err();
    assert_eq!(refused, Refused::UnknownKey("Hyper+Q".to_string()));
    assert_eq!(refused.to_string(), "a key that can't be sent here");
}
