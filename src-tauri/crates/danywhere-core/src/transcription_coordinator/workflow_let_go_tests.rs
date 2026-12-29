//! A key let go of ends a recording where its box is drawn, and never
//! before: not by a repeat of a key still down. Of two keys that go up at once
//! the one that ends waits longer. Workflows made at random are played
//! against [`Picture`], a reading of the boxes of its own; with
//! `DANYWHERE_LET_GO_MORE` set, many more of them.

use super::*;

const A: &str = "ctrl+f8";
const B: &str = "ctrl+f7";
const ENDS: &str = "ctrl+f6";
const FOUR: Target = Target::New(3);
const FIVE: Target = Target::New(4);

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
/// it going up: the first of two keys that go up at once counts first.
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
/// the key that locks, let go of within 35 ms after the one that ends, counts
/// before it, and the recording runs on, locked, until its end key.
#[test]
fn the_key_that_ends_let_go_of_first_ends_the_recording_unless_the_other_locks_it_at_once() {
    everywhere(|platform, library, name| {
        for apart in [0, 1, 20, 34, 36, 49] {
            let mut desk = two_at_once(platform, library);
            desk.up(SWITCH);
            desk.until(desk.now + apart);
            desk.up(A);
            desk.settled();
            assert_eq!(desk.records(), apart < 35, "{name}, {apart} ms");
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

/// The boxes of a workflow read by hand: the circle, the keys down with
/// when they went down, and whether the hold time of each passed.
struct Picture<'a> {
    exits: &'a [Exit],
    circle: u32,
    down: Vec<(String, u64, bool)>,
}

impl Picture<'_> {
    /// The box taken for `on` with `keys`; whether it ends the recording.
    fn takes(&mut self, on: On, keys: &str) -> bool {
        let at = |one: &&Exit| {
            one.from == self.circle && one.on == on && one.keys.as_deref() == Some(keys)
        };
        let Some(one) = self.exits.iter().find(at) else {
            return false;
        };
        self.circle = one.to;
        let does = |action: Action| one.steps.iter().any(|step| step.action == action);
        does(Action::StopRecording)
    }

    fn time(&mut self, now: u64) {
        loop {
            let waits = |keys: &str| {
                let of = |one: &&Exit| {
                    one.from == self.circle
                        && one.on == On::Time
                        && one.keys.as_deref() == Some(keys)
                };
                self.exits.iter().any(|one| of(&one))
            };
            let due = self.down.iter().enumerate();
            let due = due.filter(|(_, (keys, since, passed))| {
                !passed && since + HOLD_MS <= now && waits(keys)
            });
            let Some(index) = due.min_by_key(|(_, one)| one.1).map(|(index, _)| index) else {
                return;
            };
            self.down[index].2 = true;
            let keys = self.down[index].0.clone();
            self.takes(On::Time, &keys);
        }
    }

    fn press(&mut self, keys: &str, now: u64) -> bool {
        self.time(now);
        self.down.push((keys.to_string(), now, false));
        self.takes(On::Press, keys)
    }

    fn release(&mut self, keys: &str, now: u64) -> bool {
        self.time(now);
        self.down.retain(|one| one.0 != keys);
        self.takes(On::Release, keys)
    }
}

/// Boxes at random: a dictation of up to three circles, out of rest or of a
/// circle beside it, in which the four keys, pressed, let go of or held,
/// lead on or end it.
fn at_random(random: &mut impl FnMut(usize) -> usize, end: &Exit) -> Vec<Edit> {
    let (home, mut edits) = match random(3) {
        0 => (REST_, Vec::new()),
        more => {
            let back = [On::Press, On::Release][more - 1].clone();
            let there = exit(REST_, On::Press, SWITCH, TWO);
            (TWO, vec![there, exit(TWO, back, SWITCH, REST_)])
        }
    };
    let circles = [THREE, FOUR, FIVE];
    edits.push(start(home, A, THREE));
    // Without a circle beside rest an end shortcut's own key goes up with
    // its press (`Follow::entry_key`): only the keys of rest are let go of.
    let mut let_go = vec![A];
    if random(2) == 0 {
        edits.push(start(home, B, circles[random(3)]));
        let_go.push(B);
    }
    if home != REST_ {
        let_go = vec![A, B, SWITCH];
    }
    for circle in circles {
        edits.push(ending(circle, ENDS, home, end));
        for keys in [A, B, SWITCH] {
            for on in [On::Press, On::Release, On::Time] {
                if on != On::Press && !let_go.contains(&keys) {
                    continue;
                }
                let to = circles[random(3)];
                match (random(5), &on) {
                    (0, _) | (1, On::Release) => edits.push(exit(circle, on, keys, to)),
                    (2, On::Press) => edits.push(ending(circle, keys, home, end)),
                    (2 | 3, On::Release) => edits.push(letting_go(circle, keys, home, end)),
                    _ => {}
                }
            }
        }
    }
    edits
}

#[test]
fn workflows_at_random_end_where_they_are_drawn_and_nowhere_else() {
    let more = std::env::var("DANYWHERE_LET_GO_MORE").is_ok();
    let (workflows, sequences) = if more { (40, 25) } else { (6, 12) };
    let played = std::cell::Cell::new([0usize; 5]);
    let wrong = std::cell::RefCell::new(Vec::new());
    everywhere(|platform, library, name| {
        let mut seed = 0x655_2026_1224_u64;
        let mut random = move |below: usize| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((seed >> 33) as usize) % below
        };
        let settings = factory(platform, library);
        let known = known(&settings, platform);
        let mut taken = 0;
        for _ in 0..4_000 {
            if taken == workflows {
                break;
            }
            let edits = at_random(&mut random, &known.end);
            let mut changed = settings.clone();
            let several = Edit::Several { edits };
            if stored::edit_layer(&mut changed, DEFAULT_PROFILE_ID, &several, platform).is_err() {
                continue;
            }
            stored::settle(&mut changed, platform, None);
            taken += 1;
            let boxes = exits(&changed, platform);
            // Only a release that ends waits out the grace: X11's repeats of
            // a key without such a box are releases and presses to the run.
            let waits = |circle: u32, keys: &str| {
                let here = || boxes.iter().filter(|one| one.from == circle);
                let stops = |one: &Exit| {
                    let mut steps = one.steps.iter();
                    steps.any(|step| step.action == Action::StopRecording)
                };
                here().all(|one| one.on != On::Time)
                    && here().any(|one| {
                        one.on == On::Release && one.keys.as_deref() == Some(keys) && stops(one)
                    })
            };
            for _ in 0..sequences {
                let mut desk = Desk::new(&changed, platform, library);
                let mut picture = Picture {
                    exits: &boxes,
                    circle: REST,
                    down: Vec::new(),
                };
                let mut line = Vec::new();
                for _ in 0..14 {
                    let keys = [A, B, SWITCH, ENDS][random(4)];
                    let mut counts = played.get();
                    picture.time(desk.now);
                    let is_down = desk.down.iter().any(|down| down.combo == keys);
                    let heard = |desk: &Desk| desk.binding_of(keys).is_some();
                    let mut ends = false;
                    let mut both = Vec::new();
                    if !is_down {
                        desk.press(keys);
                        line.push(format!("{keys} down at {}", desk.now));
                        if heard(&desk) {
                            ends = picture.press(keys, desk.now);
                        }
                    } else if platform == KeyPlatform::Linux
                        && random(3) == 0
                        && waits(picture.circle, keys)
                    {
                        line.push(format!("{keys} repeats at {}", desk.now));
                        desk.repeats(keys);
                        counts[2] += 1;
                    } else {
                        // At times the other keys down go up with it.
                        both.push(keys.to_string());
                        if random(2) == 0 {
                            let others = desk.down.iter().map(|down| down.combo.clone());
                            both.extend(others.filter(|other| other != keys));
                        }
                        for keys in &both {
                            if desk.binding_of(keys).is_some() {
                                ends |= picture.release(keys, desk.now);
                            }
                            line.push(format!("{keys} up at {}", desk.now));
                            desk.up(keys);
                            // Sooner than one that ends has waited, the next
                            // one may count first (the test of two at once).
                            desk.until(desk.now + 50 + random(20) as u64);
                        }
                        counts[3] += usize::from(both.len() > 1);
                        counts[4] += usize::from(ends);
                    }
                    desk.settled();
                    let did = desk
                        .did()
                        .iter()
                        .any(|did| did.starts_with("stop_recording"));
                    let runs = |circle: u32| {
                        !desk.shared.app().kept().idle.contains(&circle) && circle != REST
                    };
                    if did != ends || desk.records() != runs(picture.circle) {
                        let what = format!(
                            "{name}: drawn {ends}, circle {}, did {did}, records {}: {line:?}",
                            picture.circle,
                            desk.records()
                        );
                        wrong.borrow_mut().push(what);
                        break;
                    }
                    counts[1] += 1;
                    played.set(counts);
                    desk.until(desk.now + [10, 400][random(2)]);
                }
            }
            let mut counts = played.get();
            counts[0] += 1;
            played.set(counts);
        }
    });
    let (wrong, played) = (wrong.into_inner(), played.get());
    println!("workflows, steps, repeats, several at once, ends by a release: {played:?}");
    let shown: Vec<&String> = wrong.iter().take(6).collect();
    assert!(
        wrong.is_empty(),
        "{} of {played:?}: {shown:#?}",
        wrong.len()
    );
    assert!(played[1..].iter().all(|count| *count > 5), "{played:?}");
}
