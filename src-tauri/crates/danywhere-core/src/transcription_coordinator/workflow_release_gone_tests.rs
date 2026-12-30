//! A hold shortcut whose box for letting go of it a person took away on the
//! page "Workflow": the picture still starts with it, so it starts, and its
//! recording runs on once the key is up, until a key its circle has ends it.
//! Where none is left, "Insert" does (`offers`). On every system with
//! every keyboard library, whatever system the tests run on.
//!
//! [`Drawn`] is a second description of what a workflow's boxes say, worked
//! out from the boxes alone, without the run (`workflow::run`): random
//! orders of the keys are held against it.

use super::*;
use crate::workflow::tests::random_lists::Numbers;
use crate::workflow::{Action, Exit, Origin};

/// The lists `make` puts into the settings, as stored.
fn with_lists(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    make: impl FnOnce(&mut AppSettings),
) -> AppSettings {
    let mut settings = stored_on(platform, library);
    settings.instruction_keys = Vec::new();
    make(&mut settings);
    settled(settings, platform)
}

/// ⌃Space starts and ends, ⌃X holds, ↩ ends.
fn a_start_and_a_hold(platform: KeyPlatform, library: KeyboardImplementation) -> AppSettings {
    with_lists(platform, library, |settings| {
        settings.start_keys = vec![start("start", "ctrl+space")];
        settings.hold_keys = vec![end("x", "ctrl+x")];
        settings.end_keys = vec![end("press", "ctrl+space"), end("enter", "return")];
    })
}

fn exits_of(settings: &AppSettings, platform: KeyPlatform) -> Vec<Exit> {
    workflow_for(
        rules_decide(),
        settings,
        platform,
        settings.keyboard_implementation,
    )
    .made
    .workflow
    .exits
    .clone()
}

/// The box a release of `keys` takes where it does `action`.
fn release_that(exits: &[Exit], keys: &str, action: Action) -> String {
    let found = exits.iter().find(|exit| {
        exit.on == On::Release
            && exit.keys.as_deref() == Some(keys)
            && exit.steps.iter().any(|step| step.action == action)
    });
    found.expect("the box").id.clone()
}

/// `settings` with the boxes `gone` taken away on the page in one change, or
/// why it refuses.
fn without(
    settings: &AppSettings,
    gone: &[String],
    platform: KeyPlatform,
) -> Result<AppSettings, String> {
    let mut settings = settings.clone();
    let edits = gone
        .iter()
        .map(|exit| Edit::RemoveExit { exit: exit.clone() })
        .collect();
    let edit = Edit::Several { edits };
    stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform)
        .map_err(|refused| refused.code)?;
    stored::settle(&mut settings, platform, None);
    Ok(settings)
}

fn on_every_machine(look: impl Fn(KeyPlatform, KeyboardImplementation, &str)) {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let name = format!("{} with {}", system_name(platform), library_name(library));
            look(platform, library, &name);
        }
    }
}

fn press_end() -> String {
    format!(
        "stop_recording as {:?}",
        EndChoice::Key("press".to_string())
    )
}

/// The starts of a hold shortcut held past its hold time, as `did` names them.
fn started(platform: KeyPlatform, library: KeyboardImplementation) -> Vec<&'static str> {
    match (platform, library) {
        (KeyPlatform::Macos, KeyboardImplementation::HandyKeys) => {
            vec!["start_secret", "reveal_recording"]
        }
        _ => vec!["start_recording"],
    }
}

#[test]
fn a_hold_key_whose_release_is_taken_away_starts_and_its_recording_runs_on() {
    on_every_machine(|platform, library, name| {
        let whole = a_start_and_a_hold(platform, library);
        let gone = release_that(&exits_of(&whole, platform), "ctrl+x", Action::StopRecording);
        let settings = without(&whole, &[gone], platform).expect("the page takes it");
        let mut keyboard = Keyboard::new(&settings, platform, library);
        keyboard.press("ctrl+x");
        keyboard.until(keyboard.now + HOLD_MS + 100);
        assert_eq!(keyboard.did, started(platform, library), "{name}: held");
        keyboard.release("ctrl+x");
        assert_eq!(keyboard.did, started(platform, library), "{name}: let go");
        assert_eq!(keyboard.phase(), (true, true), "{name}: it runs on");
        keyboard.did.clear();
        keyboard.press("ctrl+space");
        keyboard.release("ctrl+space");
        assert_eq!(keyboard.did, [press_end()], "{name}");
        assert_eq!(keyboard.phase(), (false, false), "{name}");
        // The box for the short press is still there.
        keyboard.did.clear();
        keyboard.press("ctrl+x");
        keyboard.release("ctrl+x");
        assert!(!keyboard.phase().0, "{name}: a tap is dropped");
        assert_eq!(keyboard.did[1], "discard_recording", "{name}");
        let differed = keyboard.last_difference();
        assert_eq!(keyboard.differed(), 0, "{name}: {differed:?}");
    });
}

/// Whichever box for letting go of a key or for its hold time a person takes
/// away of the factory's keys and beside a hold shortcut alone: that key held
/// past its hold time and let go of drops no recording that showed.
#[test]
fn whichever_box_is_gone_a_held_key_drops_no_recording_that_shows() {
    let (mut steps, mut wrong) = (0, Vec::new());
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let factory = settled(stored_on(platform, library), platform);
            let alone = with_lists(platform, library, |settings| {
                settings.start_keys = Vec::new();
                settings.hold_keys = vec![end("x", "ctrl+x")];
                settings.end_keys = Vec::new();
            });
            for (case, whole) in [("the factory", factory), ("a hold alone", alone)] {
                for exit in exits_of(&whole, platform) {
                    let (On::Release | On::Time, Some(key)) = (&exit.on, &exit.keys) else {
                        continue;
                    };
                    steps += 1;
                    let mut settings = whole.clone();
                    let edit = Edit::RemoveExit {
                        exit: exit.id.clone(),
                    };
                    stored::change_layer(&mut settings, DEFAULT_PROFILE_ID, &edit, platform)
                        .expect("the page takes it");
                    stored::settle(&mut settings, platform, None);
                    let mut keyboard = Keyboard::new(&settings, platform, library);
                    keyboard.press(key);
                    keyboard.until(keyboard.now + HOLD_MS + 100);
                    let shows = keyboard.phase() == (true, true);
                    keyboard.release(key);
                    if shows && keyboard.did.iter().any(|did| did == "discard_recording") {
                        wrong.push(format!(
                            "{platform:?} {library:?}, {case}, without {:?} {key} in {}",
                            exit.on, exit.from
                        ));
                    }
                }
            }
        }
    }
    none_wrong("held keys that drop a recording that showed", steps, &wrong);
}

/// Pressed while the dictation before it is at work, such a key starts once
/// that is done: held still, or let go of after its hold time.
#[test]
fn such_a_key_pressed_while_a_dictation_is_at_work_starts_after_it() {
    on_every_machine(|platform, library, name| {
        let whole = a_start_and_a_hold(platform, library);
        let gone = release_that(&exits_of(&whole, platform), "ctrl+x", Action::StopRecording);
        let settings = without(&whole, &[gone], platform).expect("the page takes it");
        for up_before in [true, false] {
            let name = format!("{name}, up before the end of it: {up_before}");
            let mut keyboard = Keyboard::new(&settings, platform, library);
            keyboard.works_on = true;
            keyboard.press("ctrl+space");
            keyboard.release("ctrl+space");
            keyboard.press("ctrl+space");
            keyboard.release("ctrl+space");
            keyboard.did.clear();
            keyboard.press("ctrl+x");
            keyboard.until(keyboard.now + HOLD_MS + 100);
            if up_before {
                keyboard.release("ctrl+x");
            }
            keyboard.finishes();
            if !up_before {
                keyboard.release("ctrl+x");
            }
            assert_eq!(keyboard.did, ["start_recording"], "{name}");
            assert_eq!(keyboard.phase(), (true, true), "{name}: it runs on");
            keyboard.did.clear();
            keyboard.press("ctrl+space");
            assert_eq!(keyboard.did, [press_end()], "{name}");
        }
    });
}

/// The box for the hold time of a key that reaches the app in front when it
/// is tapped (macOS with handy-keys) taken away: nothing shows its recording
/// then, and the box for letting go of it drops it, however long it was down.
#[test]
fn a_secret_recording_without_its_hold_time_is_dropped() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let whole = a_start_and_a_hold(platform, library);
    let exits = exits_of(&whole, platform);
    let time = exits
        .iter()
        .find(|exit| exit.on == On::Time && exit.keys.as_deref() == Some("ctrl+x"))
        .expect("its hold time");
    let settings =
        without(&whole, std::slice::from_ref(&time.id), platform).expect("the page takes it");
    let mut keyboard = Keyboard::new(&settings, platform, library);
    keyboard.press("ctrl+x");
    keyboard.until(keyboard.now + HOLD_MS + 100);
    assert_eq!(keyboard.did, ["start_secret"]);
    keyboard.release("ctrl+x");
    assert_eq!(keyboard.did, ["start_secret", "discard_recording"]);
    assert_eq!(keyboard.phase(), (false, false));
}

/// Nor does one run on unseen where the box that drops it at its key's
/// release is gone: a tap is the application's in front, and only a hold
/// shows the recording.
#[test]
fn a_secret_recording_is_dropped_by_a_tap_also_without_its_release() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let whole = a_start_and_a_hold(platform, library);
    let exits = exits_of(&whole, platform);
    let secret = exits
        .iter()
        .find(|exit| {
            let mut steps = exit.steps.iter();
            steps.any(|step| step.action == Action::StartSecret)
        })
        .expect("it starts secretly");
    let release = exits
        .iter()
        .find(|exit| exit.from == secret.to && exit.on == On::Release)
        .expect("its release");
    let settings =
        without(&whole, std::slice::from_ref(&release.id), platform).expect("the page takes it");
    let mut keyboard = Keyboard::new(&settings, platform, library);
    keyboard.press("ctrl+x");
    keyboard.release("ctrl+x");
    assert_eq!(keyboard.phase(), (false, false));
    assert_eq!(keyboard.did[..2], ["start_secret", "discard_recording"]);
    keyboard.did.clear();
    // Held, it shows and ends as ever.
    keyboard.press("ctrl+x");
    keyboard.until(keyboard.now + HOLD_MS + 100);
    assert_eq!(keyboard.phase(), (true, true));
    keyboard.release("ctrl+x");
    assert_eq!(keyboard.phase(), (false, false));
}

/// No microphone stays open unseen: a key let go of before its hold time drops
/// what it recorded in secret, whichever of its boxes in the recording is gone.
#[test]
fn a_short_tap_leaves_no_secret_recording_whatever_box_of_it_is_gone() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let whole = a_start_and_a_hold(platform, library);
    let boxes: Vec<String> = exits_of(&whole, platform)
        .iter()
        .filter(|exit| matches!(exit.on, On::Time | On::Release))
        .filter(|exit| exit.keys.as_deref() == Some("ctrl+x"))
        .map(|exit| exit.id.clone())
        .collect();
    assert!(boxes.len() > 1, "{boxes:?}");
    let mut taken = 0;
    for picked in 1..1usize << boxes.len() {
        let gone: Vec<String> = (0..boxes.len())
            .filter(|at| picked >> at & 1 == 1)
            .map(|at| boxes[at].clone())
            .collect();
        let Ok(settings) = without(&whole, &gone, platform) else {
            continue;
        };
        let mut keyboard = Keyboard::new(&settings, platform, library);
        keyboard.press("ctrl+x");
        keyboard.until(keyboard.now + 40);
        keyboard.release("ctrl+x");
        keyboard.until(keyboard.now + 3 * HOLD_MS);
        assert_eq!(
            keyboard.phase(),
            (false, false),
            "{gone:?}: {:?}",
            keyboard.did
        );
        taken += 1;
    }
    assert!(taken > 0);
}

// ---- The second description --------------------------------------------------

/// A key down: its combination, since when, and whether its hold time passed.
struct Finger {
    combo: String,
    since: u64,
    passed: bool,
}

/// What the boxes of a workflow say, read off them one by one.
struct Drawn<'a> {
    exits: &'a [Exit],
    origins: &'a std::collections::HashMap<String, Origin>,
    /// The boxes drawn grey: their press isn't heard here.
    grey: BTreeSet<String>,
    circle: u32,
    down: Vec<Finger>,
    did: Vec<String>,
    /// Whether a recording runs, and whether it shows.
    phase: (bool, bool),
}

impl<'a> Drawn<'a> {
    fn of(shown: &'a Shown) -> Self {
        Self {
            exits: &shown.start.kept.made.workflow.exits,
            origins: &shown.start.kept.made.origins,
            grey: shown.view.unregistered.iter().cloned().collect(),
            circle: REST,
            down: Vec::new(),
            did: Vec::new(),
            phase: (false, false),
        }
    }

    fn take(&mut self, exit: &'a Exit) {
        let does = |action: Action| exit.steps.iter().any(|step| step.action == action);
        for step in &exit.steps {
            let (says, phase) = match step.action {
                Action::StartRecording => ("start_recording", (true, true)),
                Action::StartSecret => ("start_secret", (true, false)),
                Action::RevealRecording => ("reveal_recording", (true, true)),
                Action::DiscardRecording => ("discard_recording", (false, false)),
                Action::StartInstruction => ("start_instruction", (true, true)),
                Action::PassKey if step.key.as_deref() != Some(OTHER_KEY) => {
                    ("pass_key", self.phase)
                }
                Action::StopRecording if !does(Action::StartInstruction) => {
                    let Some(Origin::Ends(end)) = self.origins.get(&exit.id) else {
                        panic!("{} ends as nothing", exit.id);
                    };
                    self.did.push(format!("stop_recording as {end:?}"));
                    self.phase = (false, false);
                    continue;
                }
                _ => continue,
            };
            self.did.push(says.to_string());
            self.phase = phase;
        }
        self.circle = exit.to;
    }

    /// The box out of the circle now on `on` for the key `combo`.
    fn on(&self, on: On, combo: &str) -> Option<&'a Exit> {
        self.exits.iter().find(|exit| {
            let keys = exit.keys.as_deref().unwrap_or_default();
            exit.from == self.circle
                && exit.on == on
                && match on {
                    On::Press => keys == combo && !self.grey.contains(&exit.id),
                    _ => main_key(keys) == main_key(combo),
                }
        })
    }

    /// Time goes on until `now`: the hold times that pass, one by one.
    fn until(&mut self, now: u64) {
        loop {
            let due = (0..self.down.len())
                .filter(|&at| !self.down[at].passed && self.down[at].since + HOLD_MS <= now)
                .filter(|&at| self.on(On::Time, &self.down[at].combo).is_some())
                .min_by_key(|&at| self.down[at].since);
            let Some(at) = due else { return };
            self.down[at].passed = true;
            let exit = self.on(On::Time, &self.down[at].combo).expect("it waits");
            self.take(exit);
        }
    }

    fn press(&mut self, combo: &str, now: u64) {
        self.until(now);
        // A secret recording's key goes to the app in front with whatever
        // is pressed beside it, and is that app's from then on.
        let secret = self.phase == (true, false);
        let exit = self.on(On::Press, combo).or_else(|| {
            let other = |exit: &&Exit| {
                exit.from == self.circle
                    && exit.on == On::Press
                    && exit.keys.as_deref() == Some(OTHER_KEY)
            };
            self.exits.iter().find(other).filter(|_| secret)
        });
        if secret {
            self.down.clear();
        }
        self.down.push(Finger {
            combo: combo.to_string(),
            since: now,
            passed: false,
        });
        if let Some(exit) = exit {
            self.take(exit);
        }
    }

    fn release(&mut self, combo: &str, now: u64) {
        self.until(now);
        let before = self.down.len();
        self.down.retain(|finger| finger.combo != combo);
        if self.down.len() < before {
            if let Some(exit) = self.on(On::Release, combo) {
                self.take(exit);
            }
        }
    }
}

fn one<T: Clone>(numbers: &mut Numbers, of: &[T]) -> T {
    of[numbers.below(of.len())].clone()
}

/// Lists at random out of a few keys, always with a hold shortcut.
fn random_lists(
    numbers: &mut Numbers,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> AppSettings {
    let mut starting = vec!["ctrl+space", "ctrl+shift+space", "ctrl+x", "ctrl+alt+m"];
    let hold_keys: Vec<EndKey> = (0..1 + numbers.below(2))
        .map(|at| {
            let keys = starting.remove(numbers.below(starting.len()));
            end(&format!("hold{at}"), keys)
        })
        .collect();
    let mut start_keys = Vec::new();
    if numbers.below(3) > 0 {
        let both = numbers.below(2) == 0;
        let keys = if both {
            hold_keys[0].shortcut.clone()
        } else {
            one(numbers, &starting).to_string()
        };
        start_keys.push(start("start", &keys));
    }
    let mut ends = vec!["return", "f8", "ctrl+space", "ctrl+x", "ctrl+alt+m"];
    // Linux hears no other key during a recording than those of rest: a
    // start shortcut the lists give no end there has none before any change.
    let heard_everywhere = start_keys
        .first()
        .filter(|_| platform == KeyPlatform::Linux)
        .map(|start| end("press", &start.shortcut));
    ends.retain(|keys| {
        heard_everywhere
            .as_ref()
            .is_none_or(|end| end.shortcut != *keys)
    });
    let end_keys = (0..1 + numbers.below(3))
        .map(|at| end(&format!("end{at}"), ends.remove(numbers.below(ends.len()))))
        .chain(heard_everywhere)
        .collect();
    let instructs = platform != KeyPlatform::Linux && numbers.below(2) == 0;
    with_lists(platform, library, |settings| {
        settings.hold_keys = hold_keys;
        settings.start_keys = start_keys;
        settings.end_keys = end_keys;
        if instructs {
            settings.instruction_keys = vec![end("instruction", "tab")];
        }
    })
}

/// Workflows of random lists with boxes for letting go of a key, and other
/// ones, taken away at random, as far as the page takes that: whatever is
/// pressed in whatever order, the keys do what the boxes say, so every start
/// drawn starts; at every moment "Insert" is offered exactly where the boxes
/// have no way to the text, and the picture warns there; and once all keys
/// are up, a key or "Insert" ends every recording that still runs.
#[test]
fn whatever_boxes_are_gone_every_start_starts_and_every_recording_ends() {
    as_drawn_on_every_machine(12, 25, random_lists);
}

/// The same for many more workflows and orders.
#[test]
#[ignore = "long: run on purpose, with --ignored"]
fn whatever_boxes_are_gone_at_length() {
    as_drawn_on_every_machine(150, 60, random_lists);
}

/// What makes a round's lists.
type Lists = fn(&mut Numbers, KeyPlatform, KeyboardImplementation) -> AppSettings;

fn as_drawn_on_every_machine(rounds: usize, orders: usize, lists: Lists) {
    let sums: Vec<[usize; 5]> = std::thread::scope(|scope| {
        let machines = SYSTEMS
            .into_iter()
            .flat_map(|system| LIBRARIES.map(|library| (system, library)));
        let running: Vec<_> = machines
            .map(|(platform, library)| {
                scope.spawn(move || random_orders(platform, library, rounds, orders, lists))
            })
            .collect();
        running
            .into_iter()
            .map(|one| one.join().expect("as drawn"))
            .collect()
    });
    let [changed, pressed, starts, ended, offered] =
        std::array::from_fn(|at| sums.iter().map(|one| one[at]).sum::<usize>());
    eprintln!(
        "{changed} boxes taken away, {pressed} edges, {starts} starts, \
         {ended} recordings ended after the last key was up, {offered} moments with \"Insert\""
    );
    assert!(changed > 0 && starts > 0 && ended > 0 && offered > 0);
}

fn random_orders(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    rounds: usize,
    orders: usize,
    lists: Lists,
) -> [usize; 5] {
    let mut numbers = Numbers(0x654_2026_1224);
    let [mut changed, mut pressed, mut starts, mut ended, mut offered] = [0; 5];
    for round in 0..rounds {
        let mut settings = lists(&mut numbers, platform, library);
        let mut gone = Vec::new();
        for _ in 0..1 + numbers.below(3) {
            let exits = exits_of(&settings, platform);
            let any = numbers.below(4) == 0;
            let secret: BTreeSet<u32> = exits
                .iter()
                .filter(|exit| {
                    let mut steps = exit.steps.iter();
                    steps.any(|step| step.action == Action::StartSecret)
                })
                .map(|exit| exit.to)
                .collect();
            let boxes: Vec<&Exit> = exits
                .iter()
                .filter(|exit| match exit.on {
                    On::Release => true,
                    // Another key beside a held-back one drops the secret
                    // recording first, by the keyboard library's own rule.
                    On::Press if secret.contains(&exit.from) => false,
                    On::Press => any && exit.from != REST && !exit.steps.is_empty(),
                    // Without its hold time a secret recording never shows:
                    // `a_secret_recording_without_its_hold_time_is_dropped`.
                    On::Time => any && !secret.contains(&exit.from),
                    _ => false,
                })
                .collect();
            if boxes.is_empty() {
                break;
            }
            let exit = one(&mut numbers, &boxes);
            // Without its release a circle keeps its hold time, which then
            // passes at a further press too. A tap of a held-back key drops
            // its secret recording all the same
            // (`a_secret_recording_is_dropped_by_a_tap_also_without_its_release`),
            // and an instruction key held once more ends nothing, though it
            // is drawn to.
            let its_time = |other: &Exit| {
                other.on == On::Time && other.from == exit.from && other.keys == exit.keys
            };
            if exit.on == On::Release && exits.iter().any(its_time) {
                continue;
            }
            match without(&settings, std::slice::from_ref(&exit.id), platform) {
                Ok(next) => {
                    gone.push(format!("{:?} {:?} in {}", exit.on, exit.keys, exit.from));
                    settings = next;
                    changed += 1;
                }
                Err(refused) => panic!("{exit:?}: {refused}"),
            }
        }
        let shown = Shown::of(&settings, platform, library);
        let keys: Vec<String> = keys_of_the_lists(&settings, platform).into_iter().collect();
        for order in 0..orders {
            let mut keyboard = shown.start.clone();
            let mut drawn = Drawn::of(&shown);
            let mut before: Vec<String> = Vec::new();
            let mut told = |keyboard: &Keyboard, drawn: &Drawn, what: String| {
                before.push(what);
                let offers = offers::offered(keyboard).is_some();
                offered += usize::from(offers);
                assert_eq!(
                    offers,
                    drawn.phase == (true, true) && !drawn.leads_to_text(),
                    "{platform:?} {library:?}, lists {round}, order {order}, without {gone:?}: \
                     \"Insert\" after {before:?}",
                );
                assert!(
                    keyboard.did == drawn.did && keyboard.phase() == drawn.phase,
                    "{platform:?} {library:?}, lists {round}, order {order}, without {gone:?}: \
                     after {before:?} drawn {:?} {:?}, but did {:?} {:?} ({:?})",
                    drawn.did,
                    drawn.phase,
                    keyboard.did,
                    keyboard.phase(),
                    keyboard.last_difference(),
                );
            };
            let settle = |keyboard: &mut Keyboard, drawn: &mut Drawn, combo: &str, up: bool| {
                if up {
                    drawn.release(combo, keyboard.now + LET_GO_AFTER);
                    keyboard.release(combo);
                } else {
                    drawn.press(combo, keyboard.now + APART);
                    keyboard.press(combo);
                }
                drawn.until(keyboard.now);
            };
            for _ in 0..8 {
                if numbers.below(3) == 0 {
                    keyboard.until(keyboard.now + HOLD_MS + 50);
                    drawn.until(keyboard.now);
                    told(&keyboard, &drawn, "the hold time".to_string());
                }
                let combo = one(&mut numbers, &keys);
                let same = |down: &Down| main_key(&down.combo) == main_key(&combo);
                let is_down = keyboard.down.iter().find(|down| same(down));
                let (combo, up) = match is_down {
                    Some(down) => (down.combo.clone(), true),
                    None => (combo, false),
                };
                // A key drawn nowhere in this circle, beside another one on the
                // same main key: a circle that didn't hear that one go up
                // would take this one's release for it, and an end shortcut's
                // release isn't told.
                let beside =
                    |other: &String| *other != combo && main_key(other) == main_key(&combo);
                if !up && keys.iter().any(beside) && drawn.on(On::Press, &combo).is_none() {
                    continue;
                }
                pressed += 1;
                settle(&mut keyboard, &mut drawn, &combo, up);
                starts += drawn
                    .did
                    .iter()
                    .filter(|did| did.starts_with("start_"))
                    .count();
                told(
                    &keyboard,
                    &drawn,
                    format!("{combo}{}", if up { " up" } else { "" }),
                );
                keyboard.did.clear();
                drawn.did.clear();
            }
            for down in keyboard.down.clone() {
                settle(&mut keyboard, &mut drawn, &down.combo, true);
                told(&keyboard, &drawn, format!("{} up", down.combo));
            }
            if keyboard.phase().0 {
                ended += 1;
                let pressed = |keyboard: &Keyboard, combo: &str| {
                    let mut keyboard = keyboard.clone();
                    keyboard.did.clear();
                    keyboard.press(combo);
                    let ends = keyboard.did.iter().any(|did| did.starts_with("stop_"));
                    keyboard.release(combo);
                    (ends, keyboard)
                };
                // At once, or once another key went on to the instruction.
                let ends = keys.iter().any(|combo| {
                    let (ends, after) = pressed(&keyboard, combo);
                    ends || after.phase().0 && keys.iter().any(|then| pressed(&after, then).0)
                });
                let mut last = keyboard.clone();
                let inserts = last.offer().is_some_and(|offer| {
                    last.did.clear();
                    last.inserts(offer);
                    last.did == ["stop_recording as AsSpoken"] && last.phase() == (false, false)
                });
                assert!(
                    ends != inserts,
                    "{platform:?} {library:?}, lists {round}, without {gone:?}: a key ends the \
                     recording left after {before:?}: {ends}, \"Insert\" does: {inserts}"
                );
            }
        }
    }
    [changed, pressed, starts, ended, offered]
}

#[path = "workflow_release_gone_offers_tests.rs"]
mod offers;

#[path = "workflow_release_gone_cases_tests.rs"]
mod cases;
