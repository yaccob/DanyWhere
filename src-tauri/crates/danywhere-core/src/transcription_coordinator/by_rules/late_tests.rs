//! A release reported late counts from when the key went up: the run by the
//! rules against the coordinator, both told at the same moments of the same
//! keys, some of which went up long before anybody heard of it (macOS's own
//! shortcuts behind a busy main thread). At random, at rest, during a
//! recording and while a dictation is worked on; `DANYWHERE_LATE_ROUNDS` says
//! how many for each system and hold time.

use super::workflow_states::Desk;
use super::workflow_taken_down::{end, settled, start, stored_on};
use super::*;
use crate::append_text::KeyPlatform;
use crate::settings::{AppSettings, KeyboardImplementation, PostProcessMode};
use crate::workflow::tests::random_lists::Numbers;

const START: &str = "ctrl+space";
/// Starts and holds.
const BOTH: &str = "ctrl+alt+k";
const HOLD: &str = "ctrl+shift+j";
const END: &str = "ctrl+e";
const INSTRUCTION: &str = "ctrl+i";
const KEYS: [&str; 5] = [START, BOTH, HOLD, END, INSTRUCTION];

/// How long a key is down, and how much later its release is heard of.
const DOWN: [u64; 9] = [5, 40, 80, 140, 160, 290, 310, 600, 1200];
const LATE: [u64; 8] = [0, 20, 60, 120, 200, 400, 1000, 2000];
const HOLD_TIMES: [u64; 3] = [0, 150, 300];

#[derive(Debug, Clone, Copy)]
enum Move {
    /// A key goes down, stays down for so long, and its release is heard of
    /// so much later; another key is tapped after the first number of ms.
    Key(&'static str, u64, u64, Option<(u64, &'static str)>),
    /// The dictation at work is worked through.
    Done,
}

fn settings(hold_ms: u64, platform: KeyPlatform) -> AppSettings {
    let mut settings = stored_on(platform, KeyboardImplementation::Tauri);
    settings.start_keys = vec![start("start", START), start("both", BOTH)];
    settings.hold_keys = vec![end("both", BOTH), end("hold", HOLD)];
    settings.end_keys = vec![end("end", END)];
    settings.instruction_keys = vec![end("instruction", INSTRUCTION)];
    settings.post_process_mode = PostProcessMode::WithInstructionKey;
    settings.hold_threshold_ms = hold_ms;
    settled(settings, platform)
}

/// The coordinator's desk and the rules', at rest.
fn desks(hold_ms: u64, platform: KeyPlatform) -> [Desk; 2] {
    let settings = settings(hold_ms, platform);
    let desk = || {
        let mut desk = Desk::new(&settings, platform, KeyboardImplementation::Tauri);
        desk.busy = true;
        desk.may_be_taken_off = true;
        desk
    };
    [desk().by_the_older_way(), desk().by_rules()]
}

/// What `moves` come to at `desk`, move by move.
fn played(mut desk: Desk, moves: &[Move]) -> Vec<(Vec<String>, bool)> {
    let play = |one: &Move| {
        match *one {
            Move::Key(keys, down_ms, late_ms, between) => {
                desk.press_after(100, keys);
                let (pressed, up) = (desk.now, desk.now + down_ms);
                let heard = up + late_ms;
                let between = between.filter(|(_, other)| *other != keys);
                let mut is_up = false;
                let release = |desk: &mut Desk| {
                    desk.until(heard);
                    desk.release_heard_late(keys, desk.now - up);
                };
                if let Some((after, other)) = between {
                    // In time, the first key is up before the other comes.
                    if late_ms == 0 && after > down_ms {
                        release(&mut desk);
                        is_up = true;
                    }
                    desk.until(pressed + after);
                    desk.press_after(0, other);
                    desk.release_after(5, other);
                }
                if !is_up {
                    release(&mut desk);
                }
            }
            Move::Done => {
                desk.until(desk.now + 100);
                if matches!(desk.phase(), DictationPhase::Processing { .. }) {
                    desk.finish();
                }
            }
        }
        desk.until(desk.now + 100);
        (desk.did(), desk.records())
    };
    moves.iter().map(play).collect()
}

/// `moves` with every release heard of at once.
fn in_time(moves: &[Move]) -> Vec<Move> {
    let one = |one: &Move| match *one {
        Move::Key(keys, down_ms, _, between) => Move::Key(keys, down_ms, 0, between),
        Move::Done => Move::Done,
    };
    moves.iter().map(one).collect()
}

fn random_moves(numbers: &mut Numbers) -> Vec<Move> {
    let any = |numbers: &mut Numbers| {
        let between = (numbers.below(3) == 0).then(|| {
            // Sooner than the coordinator's debounce, which drops the press of
            // any key then, the two differ on purpose (`bounce`).
            let after = [40, 100, 350, 700][numbers.below(4)];
            (after, KEYS[numbers.below(5)])
        });
        let (down, late) = (DOWN[numbers.below(9)], LATE[numbers.below(8)]);
        Move::Key(KEYS[numbers.below(5)], down, late, between)
    };
    let mut moves = Vec::new();
    // Rest, a recording, or a dictation at work.
    let before = numbers.below(3);
    if before > 0 {
        moves.push(Move::Key(START, 40, 0, None));
    }
    if before > 1 {
        moves.push(Move::Key(END, 40, 0, None));
    }
    for _ in 0..3 {
        moves.push(any(numbers));
        if numbers.below(3) == 0 {
            moves.push(Move::Done);
        }
    }
    moves
}

#[test]
fn a_release_heard_of_late_does_what_it_does_today() {
    let rounds = std::env::var("DANYWHERE_LATE_ROUNDS").ok();
    let rounds = rounds.and_then(|rounds| rounds.parse().ok()).unwrap_or(40);
    let mut numbers = Numbers(0x1a7e_2026_1228);
    let mut wrong = Vec::new();
    let (mut played_some, mut others) = (0, 0);
    for platform in [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux] {
        for hold_ms in HOLD_TIMES {
            let desks = desks(hold_ms, platform);
            for _ in 0..rounds {
                let moves = random_moves(&mut numbers);
                let [today, new] = desks.clone().map(|desk| played(desk, &moves));
                played_some += 1;
                if today == new {
                    continue;
                }
                // Nothing of the late releases: the two differ without.
                let [today_then, new_then] =
                    desks.clone().map(|desk| played(desk, &in_time(&moves)));
                if today_then != new_then {
                    others += 1;
                    eprintln!("{platform:?}, hold time {hold_ms}, in time too: {moves:?}\n  today {today_then:?}\n  new   {new_then:?}");
                    continue;
                }
                wrong.push((moves.len(), format!(
                    "{platform:?}, hold time {hold_ms}: {moves:?}\n  today {today:?}\n  new   {new:?}"
                )));
            }
        }
    }
    wrong.sort_by_key(|(moves, _)| *moves);
    let first: Vec<&String> = wrong.iter().map(|(_, one)| one).take(12).collect();
    for one in &first {
        eprintln!("{one}");
    }
    eprintln!("{others} of {played_some} differ with every release in time too");
    assert!(wrong.is_empty(), "{} of {played_some} differ", wrong.len());
}

/// ⌃⌥K tapped, its release heard of long after its hold time: the recording
/// runs on, and the end shortcut ends it.
#[test]
fn a_tapped_key_whose_release_comes_late_records_on() {
    for late_ms in [0, 200, 330, 2000, 8000] {
        let [today, new] = desks(300, KeyPlatform::Macos);
        for mut desk in [today, new] {
            desk.press(BOTH);
            desk.until(desk.now + 80 + late_ms);
            desk.release_heard_late(BOTH, late_ms);
            assert_eq!(desk.did(), ["start_recording"], "{late_ms} ms late");
            assert!(desk.records(), "{late_ms} ms late");
            desk.tap(END);
            let did = desk.did();
            assert_eq!(did.len(), 1, "{late_ms} ms late: {did:?}");
            assert!(!desk.records(), "{late_ms} ms late");
        }
    }
}

/// While a dictation is worked on, ⌃⌥K is tapped, another key pressed after its
/// hold time, and only then its release is heard of: the start waits on, and
/// the recording begins and runs on.
#[test]
fn a_start_that_waits_is_a_tap_whatever_was_pressed_since() {
    let [today, new] = desks(300, KeyPlatform::Macos);
    for mut desk in [today, new] {
        desk.tap(START);
        desk.tap(END);
        desk.did();
        desk.press(BOTH);
        desk.until(desk.now + 400);
        desk.tap(START);
        desk.release_heard_late(BOTH, 380);
        desk.finish();
        assert_eq!(desk.did(), ["start_recording"]);
        desk.until(desk.now + 1000);
        assert!(desk.records());
    }
}

/// The instruction shortcut tapped the same way: the instruction is spoken on.
#[test]
fn a_tapped_instruction_key_whose_release_comes_late_instructs_on() {
    for late_ms in [0, 200, 330, 2000, 8000] {
        let [today, new] = desks(300, KeyPlatform::Macos);
        for mut desk in [today, new] {
            desk.tap(START);
            desk.press(INSTRUCTION);
            desk.until(desk.now + 80 + late_ms);
            desk.release_heard_late(INSTRUCTION, late_ms);
            let did = desk.did();
            assert_eq!(did, ["start_recording", "start_instruction"], "{late_ms}");
            assert!(desk.records(), "{late_ms} ms late");
        }
    }
}
