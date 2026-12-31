//! What a key does while the dictation before it is worked on: the same
//! keys through the coordinator as it is and through the queue of a
//! workflow's actions (`workflow::orders`). Where the two differ, both are
//! written out.

use super::*;
use crate::workflow::orders::tests::player::Player;
use crate::workflow::orders::Order;

/// What moves.
#[derive(Debug, Clone, Copy)]
enum Moves {
    Down(&'static str),
    Up(&'static str),
    /// The hold time of the key passes.
    Holds(&'static str),
    Cancels,
    /// The dictation is worked through.
    Done,
}
use Moves::*;

/// The factory's start and hold key, whatever it is on the system.
const KEY: &str = "KEY";
const SECOND: &str = "ctrl+f8";
const LET_GO: &str = "ctrl+f7";
const TAB: &str = "tab";

/// What came of it, one word for each thing done.
type Came = Vec<&'static str>;

fn by_the_coordinator(
    settings: &AppSettings,
    platform: KeyPlatform,
    library: KeyboardImplementation,
    moves: &[Moves],
) -> Came {
    let known = known(settings, platform);
    let named = |key: &'static str| {
        if key == KEY {
            known.key.clone()
        } else {
            key.to_string()
        }
    };
    let mut desk = Desk::new(settings, platform, library);
    desk.busy = true;
    desk.may_be_taken_off = true;
    desk.tap(&known.key);
    desk.tap(&known.key);
    assert!(!desk.records(), "one is worked on");
    desk.did();
    for one in moves {
        match one {
            Down(key) => desk.press(&named(key)),
            Up(key) => desk.release(&named(key)),
            Holds(_) => desk.until(desk.now + 2 * HOLD_MS),
            Cancels => desk.command(Command::Cancel),
            Done => desk.finish(),
        }
    }
    let word = |did: String| match did.as_str() {
        "start_recording" => "start",
        "start_secret" => "secret",
        "start_instruction" => "instruction",
        "cancel" => "cancel",
        "cancel the recording" => "drop",
        did if did.starts_with("stop_recording") => "end",
        did => panic!("{did}"),
    };
    let mut came: Came = desk.did().into_iter().map(word).collect();
    if desk.records() {
        came.push("records");
    }
    came
}

fn by_the_queue(settings: &AppSettings, platform: KeyPlatform, moves: &[Moves]) -> Came {
    let known = known(settings, platform);
    let named = |key: &'static str| {
        if key == KEY {
            known.key.clone()
        } else {
            key.to_string()
        }
    };
    let mut player = Player::at_work(&exits(settings, platform));
    for one in moves {
        match one {
            Down(key) => player.does("press", &named(key)),
            Up(key) => player.does("release", &named(key)),
            Holds(key) => player.does("time", &named(key)),
            Cancels => player.does("cancel", ""),
            Done => player.does("worked", ""),
        }
    }
    let word = |did: &Order| match did {
        Order::Start { recording, .. } => match recording {
            crate::workflow::orders::Recording::Secret => "secret",
            crate::workflow::orders::Recording::Text => "start",
            crate::workflow::orders::Recording::Instruction => "instruction",
        },
        Order::Cut { .. } => "instruction",
        Order::End { .. } => "end",
        Order::Cancel(found) if found.recording => "drop",
        Order::Cancel(_) => "cancel",
        Order::Reveal { .. }
        | Order::Discard { .. }
        | Order::PassKey { .. }
        | Order::Press { .. } => {
            panic!("{did:?}")
        }
    };
    let mut came: Came = player.did.iter().map(word).collect();
    if player.shown() == "records" {
        came.push("records");
    }
    came
}

/// The factory's workflow with a second key that starts a dictation, and one
/// that starts it when it is let go of.
fn with_more_keys(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    let factory = factory(platform, library);
    let known = known(&factory, platform);
    let free = Target::Circle(known.free);
    let down = Target::New(5);
    let start = [Action::StartRecording];
    let edits = vec![
        doing(exit(REST_, On::Press, SECOND, free), &start),
        exit(REST_, On::Press, LET_GO, down),
        doing(exit(down, On::Release, LET_GO, free), &start),
    ];
    edited(&factory, DEFAULT_PROFILE_ID, edits, platform)
}

#[test]
fn a_key_while_a_dictation_is_worked_on_does_what_it_does_today() {
    let cases: [(&str, &[Moves], &[&str]); 14] = [
        ("tapped", &[Down(KEY), Up(KEY), Done], &["start", "records"]),
        (
            "tapped, and ended after it began",
            &[Down(KEY), Up(KEY), Done, Down(KEY), Up(KEY)],
            &["start", "end"],
        ),
        (
            "tapped twice",
            &[Down(KEY), Up(KEY), Down(KEY), Up(KEY), Done],
            &[],
        ),
        (
            "tapped three times",
            &[
                Down(KEY),
                Up(KEY),
                Down(KEY),
                Up(KEY),
                Down(KEY),
                Up(KEY),
                Done,
            ],
            &["start", "records"],
        ),
        (
            "held and let go of too early",
            &[Down(KEY), Holds(KEY), Up(KEY), Done],
            &[],
        ),
        (
            "held until it is done",
            &[Down(KEY), Holds(KEY), Done],
            &["start", "records"],
        ),
        (
            "held beyond it",
            &[Down(KEY), Holds(KEY), Done, Up(KEY)],
            &["start", "end"],
        ),
        (
            "held only from before it on",
            &[Down(KEY), Done, Holds(KEY), Up(KEY)],
            &["start", "end"],
        ),
        (
            "a second start key after the first",
            &[Down(KEY), Up(KEY), Down(SECOND), Up(SECOND), Done],
            &["start", "records"],
        ),
        (
            "the second one first",
            &[Down(SECOND), Up(SECOND), Down(KEY), Up(KEY), Done],
            &["start", "records"],
        ),
        (
            "the instruction's key while the start waits",
            &[Down(KEY), Up(KEY), Down(TAB), Up(TAB), Done],
            &["start", "records"],
        ),
        (
            "the instruction's key beside the held one",
            &[Down(KEY), Holds(KEY), Down(TAB), Up(TAB), Done, Up(KEY)],
            &["start", "end"],
        ),
        (
            "cancelled",
            &[Down(KEY), Up(KEY), Cancels, Done],
            &["cancel"],
        ),
        (
            "cancelled and started anew",
            &[Down(KEY), Up(KEY), Cancels, Down(KEY), Up(KEY), Done],
            &["cancel", "start", "records"],
        ),
    ];
    everywhere(|platform, library, name| {
        for more in [false, true] {
            let settings = if more {
                with_more_keys(platform, library)
            } else {
                factory(platform, library)
            };
            for (case, moves, expected) in cases {
                if !more && case.contains("second") {
                    continue;
                }
                let today = by_the_coordinator(&settings, platform, library, moves);
                assert_eq!(today, expected, "today, {name}, more: {more}, {case}");
                let queue = by_the_queue(&settings, platform, moves);
                assert_eq!(queue, expected, "the queue, {name}, more: {more}, {case}");
            }
        }
    });
}

/// A start at a release waits as one at a press does while a dictation is
/// worked on.
#[test]
fn a_start_at_a_release_waits_for_the_dictation_at_work() {
    everywhere(|platform, library, name| {
        let settings = with_more_keys(platform, library);
        let moves = [Down(LET_GO), Up(LET_GO), Done];
        let played = by_the_coordinator(&settings, platform, library, &moves);
        assert_eq!(played, ["start", "records"], "{name}");
        let queue = by_the_queue(&settings, platform, &moves);
        assert_eq!(queue, played, "{name}");
    });
}

/// A key whose short press goes to the app in front (macOS alone holds one
/// back): typed while a dictation is worked on it gets there at once, today
/// too; held, its recording begins open once the work is done.
#[test]
fn a_key_that_may_be_typed_goes_on_at_once_today_too() {
    everywhere(|platform, library, name| {
        let mut settings = factory(platform, library);
        let mut hold = settings.hold_keys[0].clone();
        hold.id = "hold_f5".to_string();
        hold.shortcut = "f5".to_string();
        settings.hold_keys.push(hold);
        settings.default_values = Some(ProfileValues::from_settings(&settings));
        stored::settle(&mut settings, platform, None);
        let how = key_registration("hold_key:hold_f5", "f5", platform, library);
        if how != KeyRegistration::TapThrough {
            return;
        }
        let known = known(&settings, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.busy = true;
        desk.tap(&known.key);
        desk.tap(&known.key);
        desk.did();
        desk.reached();
        desk.tap("f5");
        assert_eq!(desk.reached(), ["f5"], "{name}: before the work is done");
        desk.press("f5");
        desk.until(desk.now + 2 * HOLD_MS);
        assert_eq!(desk.did(), Vec::<String>::new(), "{name}");
        desk.finish();
        assert_eq!(desk.did(), [STARTS], "{name}: open");
        assert_eq!(desk.reached(), Vec::<String>::new(), "{name}");
        // The queue has the same in the ways of the rules
        // (`workflow::orders::tests`).
    });
}

/// What a cancel finds: random orders of starts, ends, work done and texts
/// put in, through both.
#[test]
fn a_cancel_finds_what_it_finds_today() {
    use crate::workflow::orders::{Actions, DictationNr, Orders, Source};
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut next = |below: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % below
    };
    let did = |does: &[Action]| Actions {
        from: Source {
            layer: None,
            exit: "x".to_string(),
            on: On::Press,
            keys: Some(KEY.to_string()),
            pressed: None,
            start: None,
        },
        steps: does.iter().cloned().map(WorkflowStep::of).collect(),
        at: None,
    };
    let mut found = std::collections::BTreeSet::new();
    for _ in 0..5_000 {
        let mut state = CoordinatorState::new();
        let mut orders = Orders::default();
        let mut works: Option<DictationNr> = None;
        let mut puts_in: Vec<DictationNr> = Vec::new();
        let mut log = Vec::new();
        for _ in 0..30 {
            let idle = state.stage == Stage::Idle;
            let one = next(9);
            log.push(one);
            match one {
                0 if idle => {
                    state.on_start_locked(BINDING.to_string(), Instant::now());
                    orders.take(did(&[Action::StartRecording]));
                }
                1 if idle => {
                    let press = Press::tap();
                    let binding = BINDING.to_string();
                    state.begin_secretly(binding, KEY.to_string(), Instant::now(), press);
                    orders.take(did(&[Action::StartSecret]));
                }
                2 | 3 if state.recording_binding().is_some() => {
                    state.on_finish();
                    let ended = orders.take(did(&[Action::StopRecording, Action::Recognize]));
                    let [Order::End { nr, .. }] = ended[..] else {
                        panic!("{log:?}: {ended:?}");
                    };
                    works = Some(nr);
                }
                4 if works.is_some_and(|nr| !puts_in.contains(&nr)) => {
                    state.on_inserting();
                    puts_in.extend(works);
                    orders.inserting(works.unwrap());
                }
                5 if works.is_some() => {
                    state.on_processing_finished();
                    orders.worked(works.take().unwrap());
                }
                6 if !puts_in.is_empty() => {
                    state.on_inserted();
                    orders.inserted(puts_in.remove(0));
                }
                7 => {
                    let Effect::Cancel(today) = state.on_cancel() else {
                        panic!("a cancel");
                    };
                    assert_eq!(orders.cancel(), [Order::Cancel(today)], "{log:?}");
                    found.insert(format!("{today:?}"));
                }
                // One of no workflow: the queue hears of its end alone.
                8 if idle => {
                    state.on_start_locked(BINDING.to_string(), Instant::now());
                    state.on_finish();
                    works = Some(orders.at_work_from_outside());
                }
                _ => {}
            }
        }
    }
    assert_eq!(found.len(), 7, "every kind there is: {found:?}");
}
