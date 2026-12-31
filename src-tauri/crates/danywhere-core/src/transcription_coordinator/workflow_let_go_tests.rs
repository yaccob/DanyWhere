//! A key let go of ends a recording where its box is drawn, and never
//! before: not by a repeat of a key still down. Of two keys that go up at once
//! the one that ends waits longer. Workflows made at random are played
//! against [`Picture`], a reading of the boxes of its own; with
//! `DANYWHERE_LET_GO_MORE` set, many more of them.

use super::*;

const A: &str = "ctrl+f8";
const FOUR: Target = Target::New(3);
/// Starts a dictation at rest and does nothing in the one of [`two_at_once`].
const NEXT: &str = "ctrl+f7";

impl Desk {
    /// `combo` goes up now, without the wait for its grace.
    fn up(&mut self, combo: &str) {
        let binding = self.binding_of(combo);
        self.down.retain(|down| down.combo != combo);
        if let Some(binding) = binding {
            self.edge(&binding, combo, false);
        }
    }

    /// X11 repeats `combo`, which is down, for a while.
    fn repeats(&mut self, combo: &str) {
        let Some(binding) = self.binding_of(combo) else {
            return;
        };
        for _ in 0..4 {
            self.edge(&binding, combo, false);
            self.now += 1;
            self.edge(&binding, combo, true);
            self.until(self.now + 35);
        }
    }

    fn settled(&mut self) {
        self.until(self.now + 60);
    }
}

fn start(from: Target, keys: &str, to: Target) -> Edit {
    doing(exit(from, On::Press, keys, to), &[Action::StartRecording])
}

/// The key that began the recording, pressed once more, ends it as it goes
/// up: held down, X11's repeats end nothing.
#[test]
fn the_same_key_pressed_again_ends_going_up_and_not_by_its_repeat() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = vec![
            start(REST_, A, THREE),
            exit(THREE, On::Press, A, FOUR),
            letting_go(FOUR, A, REST_, &known.end),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        desk.tap(A);
        desk.press(A);
        desk.until(desk.now + 500);
        desk.repeats(A);
        assert_eq!(desk.did(), [STARTS], "{name}: the key is still down");
        desk.release(A);
        let ended = [stopped(&known, &settings, platform)];
        assert_eq!(desk.did(), ended, "{name}: let go of, it ends");
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.differed(), 0, "{name}");
    });
}

/// A circle only while a key is held, and in it a dictation whose key locks
/// it going up: the first of two keys that go up at once counts first. A third
/// key starts one at rest.
fn two_at_once(platform: KeyPlatform, library: KeyboardImplementation) -> Desk {
    let settings = factory(platform, library);
    let known = known(&settings, platform);
    let edits = vec![
        exit(REST_, On::Press, SWITCH, TWO),
        exit(TWO, On::Release, SWITCH, REST_),
        start(TWO, A, THREE),
        letting_go(THREE, SWITCH, REST_, &known.end),
        exit(THREE, On::Release, A, FOUR),
        ending(FOUR, A, REST_, &known.end),
        start(REST_, NEXT, Target::New(4)),
        letting_go(Target::New(4), NEXT, REST_, &known.end),
    ];
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
    let mut desk = Desk::new(&settings, platform, library);
    desk.press(SWITCH);
    desk.press(A);
    desk.until(desk.now + 1_000);
    assert!(desk.records());
    desk
}

#[test]
fn the_key_that_locks_let_go_of_first_keeps_the_recording() {
    everywhere(|platform, library, name| {
        for apart in [0, 1, 20, 49] {
            let mut desk = two_at_once(platform, library);
            desk.up(A);
            desk.until(desk.now + apart);
            desk.up(SWITCH);
            desk.settled();
            assert!(desk.records(), "{name}, {apart} ms: it was locked");
            desk.tap(A);
            assert!(!desk.records(), "{name}, {apart} ms");
            assert_eq!(desk.circle(), REST, "{name}, {apart} ms");
        }
    });
}

/// A release that ends a recording waits 50 ms, every other one 15 ms, and
/// each counts in the state there is then (`bounce` in `workflow-rules.json`):
/// the key that locks, let go of up to 35 ms after the one that ends, counts
/// before it, and the recording runs on, locked, until its end key.
#[test]
fn the_key_that_ends_let_go_of_first_ends_the_recording_unless_the_other_locks_it_at_once() {
    everywhere(|platform, library, name| {
        for apart in [0, 1, 20, 34, 35, 36, 49] {
            let mut desk = two_at_once(platform, library);
            desk.up(SWITCH);
            desk.until(desk.now + apart);
            desk.up(A);
            desk.settled();
            assert_eq!(desk.records(), apart <= 35, "{name}, {apart} ms");
            if desk.records() {
                desk.tap(A);
            }
            assert!(!desk.records(), "{name}, {apart} ms: it ended");
            assert_eq!(desk.circle(), REST, "{name}, {apart} ms");
            // Nothing is left of either key.
            desk.press(SWITCH);
            assert_ne!(desk.circle(), REST, "{name}, {apart} ms");
            desk.press(A);
            assert!(desk.records(), "{name}, {apart} ms");
        }
    });
}

/// A third key goes up between the two and does nothing: it holds up neither.
#[test]
fn a_third_key_let_go_of_between_the_two_changes_nothing() {
    everywhere(|platform, library, name| {
        for (third, locks, goes_on) in [
            (10, 34, true),
            (20, 35, true),
            (34, 36, false),
            (35, 36, false),
        ] {
            let mut desk = two_at_once(platform, library);
            desk.press(NEXT);
            desk.until(desk.now + 200);
            desk.up(SWITCH);
            desk.until(desk.now + third);
            desk.up(NEXT);
            desk.until(desk.now + locks - third);
            desk.up(A);
            desk.settled();
            let name = format!("{name}, {third} and {locks} ms");
            assert_eq!(desk.records(), goes_on, "{name}");
            if goes_on {
                desk.tap(A);
            }
            assert!(!desk.records(), "{name}: it ended");
            assert_eq!(desk.circle(), REST, "{name}");
        }
    });
}

/// The key that locks goes up 5 ms after the one that ends, and the next
/// dictation's key down so long after that: once 15 ms are over the recording
/// is locked, and that key does nothing in it; before that the order of the
/// fingers counts, and the next dictation begins.
#[test]
fn the_next_key_ends_no_recording_the_other_one_locked_before_it() {
    everywhere(|platform, library, name| {
        for (gap, goes_on) in [(14, false), (15, true), (24, true)] {
            let mut desk = two_at_once(platform, library);
            desk.did();
            desk.up(SWITCH);
            desk.until(desk.now + 5);
            desk.up(A);
            desk.press_after(gap, NEXT);
            desk.settled();
            let did = desk.did();
            let name = format!("{name}, {gap} ms: {did:?}");
            assert!(desk.records(), "{name}");
            match goes_on {
                true => assert!(did.is_empty(), "{name}"),
                false => assert!(did.len() == 2 && did[1] == STARTS, "{name}"),
            }
        }
    });
}

/// Escape right after the key that holds the circle went up: the recording
/// goes, and the circle with the key.
#[test]
fn escape_right_after_the_key_leaves_no_circle_behind() {
    everywhere(|platform, library, name| {
        let mut desk = two_at_once(platform, library);
        desk.up(SWITCH);
        desk.now += 10;
        desk.command(Command::Cancel);
        desk.up(A);
        desk.settled();
        assert!(!desk.records(), "{name}");
        assert_eq!(desk.circle(), REST, "{name}");
        desk.press(SWITCH);
        assert_ne!(desk.circle(), REST, "{name}: pressed anew");
    });
}

/// The keys of another profile hold no such box: there the release ends
/// nothing, whichever key began.
#[test]
fn a_release_after_a_change_of_the_profile_ends_nothing_that_isnt_drawn() {
    everywhere(|platform, library, name| {
        let mut desk = two_at_once(platform, library);
        desk.up(A);
        desk.settled();
        desk.profile(Some(WORK));
        desk.up(SWITCH);
        desk.settled();
        assert!(desk.records(), "{name}");
    });
}

/// A dictation that begins as a key goes up begins 15 ms after that, or 25 ms
/// where a report may come 10 ms late: until then the key may only bounce.
#[test]
fn a_dictation_that_begins_as_its_key_goes_up_waits_only_for_a_bounce() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let edits = vec![
            exit(REST_, On::Press, A, TWO),
            doing(exit(TWO, On::Release, A, THREE), &[Action::StartRecording]),
            ending(THREE, A, REST_, &known.end),
        ];
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        let mut desk = Desk::new(&settings, platform, library);
        let waits = match library {
            KeyboardImplementation::HandyKeys => 25,
            _ => 15,
        };
        desk.press(A);
        desk.until(desk.now + 200);
        desk.up(A);
        desk.until(desk.now + waits - 1);
        assert!(!desk.records(), "{name}: it may bounce");
        desk.until(desk.now + 1);
        assert_eq!(desk.did(), [STARTS], "{name}");
        assert!(desk.records(), "{name}");
    });
}

/// A key whose release begins the recording, as the page adds a "tap": the key
/// that ends it is heard from then on and not before, a bare one too, whether
/// its press ends or its release.
#[test]
fn the_key_that_ends_is_heard_once_a_key_let_go_of_began() {
    everywhere(|platform, library, name| {
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        for (end, by_its_press) in [("space", true), ("space", false), ("ctrl+f7", false)] {
            let mut edits = vec![
                exit(REST_, On::Press, A, TWO),
                doing(exit(TWO, On::Release, A, THREE), &[Action::StartRecording]),
            ];
            match by_its_press {
                true => edits.push(ending(THREE, end, REST_, &known.end)),
                false => edits.extend([
                    exit(THREE, On::Press, end, FOUR),
                    letting_go(FOUR, end, REST_, &known.end),
                ]),
            }
            let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
            let mut desk = Desk::new(&settings, platform, library);
            let way = format!("{name}, {end}, by its press {by_its_press}");
            desk.press(A);
            assert!(!desk.records() && desk.hears(end).is_none(), "{way}: down");
            desk.release(A);
            assert!(desk.records() && desk.hears(end).is_some(), "{way}: up");
            desk.tap(end);
            desk.settled();
            assert!(!desk.records(), "{way}: it ends");
            let ended = [STARTS.to_string(), stopped(&known, &settings, platform)];
            assert_eq!(desk.did(), ended, "{way}");
            assert_eq!(desk.reached(), Vec::<String>::new(), "{way}");
        }
    });
}
