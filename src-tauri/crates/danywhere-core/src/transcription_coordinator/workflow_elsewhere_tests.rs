//! A workflow a person changed on one system, run on another: the picture
//! goes along as it is stored, so a hold shortcut's start is drawn secret
//! where it was changed on macOS with handy-keys, and open everywhere else.
//! Whichever it is, a hold shortcut that starts a recording in the picture
//! starts one on every system, and on macOS with handy-keys no key a person
//! types is lost to it.

use super::*;
use crate::end_keys::EndKey;
use crate::start_keys::StartKey;
use crate::workflow::tests::random_lists::Numbers;

/// A system with the keyboard library the shortcuts come through there. On
/// Wayland only a library that reads the keyboard itself hears a key
/// (`key_test`), on X11 the system's shortcuts are the factory's.
#[derive(Clone, Copy)]
struct Place {
    platform: KeyPlatform,
    library: KeyboardImplementation,
    name: &'static str,
}

impl Place {
    /// Whether a hold shortcut's press is held back until it is a hold.
    fn holds_back(self) -> bool {
        self.platform == KeyPlatform::Macos && self.library == KeyboardImplementation::HandyKeys
    }
}

const fn place(
    platform: KeyPlatform,
    library: KeyboardImplementation,
    name: &'static str,
) -> Place {
    Place {
        platform,
        library,
        name,
    }
}

const PLACES: [Place; 6] = [
    place(
        KeyPlatform::Macos,
        KeyboardImplementation::HandyKeys,
        "macOS with handy-keys",
    ),
    place(
        KeyPlatform::Macos,
        KeyboardImplementation::Tauri,
        "macOS with Tauri",
    ),
    place(
        KeyPlatform::Windows,
        KeyboardImplementation::HandyKeys,
        "Windows with handy-keys",
    ),
    place(
        KeyPlatform::Windows,
        KeyboardImplementation::Tauri,
        "Windows with Tauri",
    ),
    place(
        KeyPlatform::Linux,
        KeyboardImplementation::Tauri,
        "Linux on X11",
    ),
    place(
        KeyPlatform::Linux,
        KeyboardImplementation::HandyKeys,
        "Linux on Wayland",
    ),
];

/// Starts and ends a dictation.
const TAPS: &str = "ctrl+space";
/// Holds one, and is no start shortcut.
const HOLDS: &str = "ctrl+shift+f3";
/// Another one.
const HOLDS_TOO: &str = "ctrl+f8";
/// A key a person types, which holds a dictation too: only macOS with
/// handy-keys registers it, since only there its tap can be handed back.
const TYPED: &str = "k";
/// A start and a hold shortcut in one.
const BOTH: &str = "ctrl+f7";

fn listed(id: &str, shortcut: &str) -> EndKey {
    EndKey {
        id: id.to_string(),
        name: String::new(),
        shortcut: shortcut.to_string(),
        append_text: String::new(),
        send_context: false,
        post_processes: false,
        prompt_id: String::new(),
        send_collected_context: false,
    }
}

/// The settings at `place`, their workflow the one the lists make there.
fn lists_at(place: Place) -> AppSettings {
    let mut settings = crate::settings::get_default_settings_for(&facts(place.platform));
    settings.keyboard_implementation = place.library;
    settings.hold_threshold_ms = HOLD_MS;
    let starts = |id: &str, shortcut: &str| StartKey {
        id: id.to_string(),
        shortcut: shortcut.to_string(),
    };
    settings.start_keys = vec![starts("start", TAPS), starts("both", BOTH)];
    settings.hold_keys = vec![
        listed("holds", HOLDS),
        listed("holds_too", HOLDS_TOO),
        listed("typed", TYPED),
        listed("both", BOTH),
    ];
    settings.end_keys = vec![listed("press", TAPS), listed("both", BOTH)];
    settings.instruction_keys = Vec::new();
    settings.default_values = Some(ProfileValues::from_settings(&settings));
    crate::profiles::ensure_profiles(&mut settings);
    stored::settle(&mut settings, place.platform, None);
    settings
}

/// What a person adds on the page: one more start with an end of its own.
fn one_more_start(settings: &AppSettings, at: Place) -> Vec<Edit> {
    let known = known(settings, at.platform);
    vec![
        doing(
            exit(REST_, On::Press, "ctrl+f5", THREE),
            &[Action::StartRecording],
        ),
        ending(THREE, "ctrl+f5", REST_, &known.end),
    ]
}

/// The settings as a person changed them at `from`, with `more` besides, on
/// the computer at `to`: the stored workflow is not touched.
fn moved(from: Place, to: Place, more: impl Fn(&[Exit]) -> Vec<Edit>) -> AppSettings {
    let settings = lists_at(from);
    let mut edits = one_more_start(&settings, from);
    edits.extend(more(&exits(&settings, from.platform)));
    let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, from.platform);
    let drawn = exits(&settings, from.platform);
    let mut there = settings;
    there.keyboard_implementation = to.library;
    stored::settle(&mut there, to.platform, None);
    assert!(
        exits(&there, to.platform) == drawn,
        "from {} to {}: the picture changed",
        from.name,
        to.name
    );
    there
}

fn unchanged(_: &[Exit]) -> Vec<Edit> {
    Vec::new()
}

/// The box that drops the recording of `keys` once they go up too soon leads
/// on to the recording that runs on instead, as a start shortcut's tap does.
fn runs_on(exits: &[Exit], keys: &str) -> Vec<Edit> {
    let of = |on: On, keys: &str, does: Option<Action>| {
        let is = |exit: &&Exit| {
            let mut steps = exit.steps.iter();
            exit.on == on
                && exit.keys.as_deref() == Some(keys)
                && match &does {
                    Some(does) => steps.any(|step| step.action == *does),
                    None => steps.next().is_none(),
                }
        };
        exits.iter().find(is).expect("the box")
    };
    let drops = of(On::Release, keys, Some(Action::DiscardRecording));
    let locked = of(On::Release, BOTH, None).to;
    vec![
        Edit::SetSteps {
            exit: drops.id.clone(),
            steps: Vec::new(),
        },
        Edit::SetTarget {
            exit: drops.id.clone(),
            to: Target::Circle(locked),
        },
    ]
}

/// The hold time of `keys` leads to the recording that runs on, whatever goes
/// up, as after a start shortcut's tap.
fn outlives(exits: &[Exit], keys: &str) -> Vec<Edit> {
    let of = |on: On, keys: &str| {
        let is = |exit: &&Exit| exit.on == on && exit.keys.as_deref() == Some(keys);
        exits.iter().find(is).expect("the box")
    };
    vec![Edit::SetTarget {
        exit: of(On::Time, keys).id.clone(),
        to: Target::Circle(of(On::Release, BOTH).to),
    }]
}

/// Runs `check` for every pair of the system a workflow was changed on and
/// the one it runs on, and says every pair it finds something wrong in.
fn every_pair(check: impl Fn(Place, Place) -> Result<(), String>) {
    let mut wrong = Vec::new();
    for from in PLACES {
        for to in PLACES {
            if let Err(what) = check(from, to) {
                wrong.push(format!("from {} to {}: {what}", from.name, to.name));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {} pairs: {wrong:#?}",
        wrong.len(),
        PLACES.len() * PLACES.len()
    );
}

fn expect(what: &str, is: bool, desk: &mut Desk) -> Result<(), String> {
    if is {
        return Ok(());
    }
    Err(format!("{what}: {:?}, {:?}", desk.did(), desk.reached()))
}

fn held(id: &str) -> String {
    let end = EndChoice::Held(id.to_string());
    format!("stop_recording as {end:?}")
}

/// Whether a recording runs and shows.
fn shows(desk: &Desk) -> bool {
    desk.state.phase().records_shown()
}

#[test]
fn a_hold_key_that_starts_a_recording_in_the_picture_starts_one_on_every_system() {
    every_pair(|from, to| {
        let mut desk = Desk::new(&moved(from, to, unchanged), to.platform, to.library);
        let typed = to.holds_back().then_some((TYPED, "typed"));
        let keys = [(HOLDS, "holds"), (HOLDS_TOO, "holds_too"), (BOTH, "both")];
        for (key, id) in keys.into_iter().chain(typed) {
            desk.press(key);
            desk.until(desk.now + HOLD_MS + 100);
            let is = shows(&desk);
            expect(&format!("{key} held"), is, &mut desk)?;
            desk.release(key);
            let is = !desk.records() && desk.shared.app().did.last() == Some(&held(id));
            expect(&format!("{key} let go of"), is, &mut desk)?;
            let is = desk.reached.is_empty() && desk.state.follow.differed == 0;
            expect(&format!("{key} is the shortcut's"), is, &mut desk)?;
            desk.did();
        }
        Ok(())
    });
}

/// Too short a press records nothing, and where it is held back the key
/// goes to the app in front, with nothing shown of it.
#[test]
fn a_hold_key_tapped_is_dropped_and_no_key_typed_is_lost() {
    every_pair(|from, to| {
        let mut desk = Desk::new(&moved(from, to, unchanged), to.platform, to.library);
        for key in [HOLDS, HOLDS_TOO, TYPED, TYPED] {
            desk.tap(key);
            let is = !desk.records();
            expect(&format!("{key} tapped"), is, &mut desk)?;
            let expected: &[&str] = match (to.holds_back(), key) {
                (true, _) => &["start_secret", "discard_recording"],
                (false, TYPED) => &[],
                (false, _) => &["start_recording", "discard_recording"],
            };
            let did = desk.did();
            if did != expected {
                return Err(format!("{key} tapped: {did:?}"));
            }
        }
        // Typed fast, the next key goes down before the last one is up.
        desk.press(TYPED);
        desk.press("a");
        desk.release(TYPED);
        desk.press(TYPED);
        desk.release("a");
        desk.release(TYPED);
        let expected: &[&str] = if to.holds_back() {
            &[HOLDS, HOLDS_TOO, TYPED, TYPED, TYPED, "a", TYPED]
        } else {
            &[TYPED, TYPED, TYPED, "a", TYPED]
        };
        let reached = desk.reached();
        if reached != expected || desk.records() {
            return Err(format!("the app in front got {reached:?}"));
        }
        Ok(())
    });
}

/// Pressed while the dictation before it is at work: it starts after that,
/// held still, and nothing is left of a tap.
#[test]
fn a_hold_key_pressed_while_a_dictation_is_at_work_starts_after_it() {
    every_pair(|from, to| {
        let settings = moved(from, to, unchanged);
        // Its hold time is over before the dictation at work is, or not.
        for held_for in [HOLD_MS + 100, 50] {
            let mut desk = Desk::new(&settings, to.platform, to.library);
            desk.busy = true;
            desk.tap(TAPS);
            desk.tap(TAPS);
            desk.did();
            desk.press(HOLDS);
            desk.until(desk.now + held_for);
            desk.finish();
            desk.until(desk.now + HOLD_MS + 100);
            let is = shows(&desk);
            expect(&format!("held for {held_for}"), is, &mut desk)?;
            desk.release(HOLDS);
            let is = !desk.records() && desk.shared.app().did.last() == Some(&held("holds"));
            expect(&format!("held for {held_for}, let go of"), is, &mut desk)?;
            desk.finish();
            // Tapped: nothing starts after it.
            desk.tap(TAPS);
            desk.tap(TAPS);
            desk.did();
            desk.tap(HOLDS);
            desk.finish();
            desk.until(desk.now + 1_000);
            let is = !desk.records() && desk.shared.app().did.is_empty();
            expect("tapped", is, &mut desk)?;
        }
        Ok(())
    });
}

/// Where the box of a short press leads on instead of dropping the recording,
/// a tap starts one that runs on. A key a person types starts none by being
/// typed.
#[test]
fn a_tapped_hold_key_whose_picture_runs_on_starts_a_recording() {
    every_pair(|from, to| {
        // Drawn secret, nothing would show what runs on.
        if from.holds_back() {
            return Ok(());
        }
        let settings = moved(from, to, |exits| {
            [runs_on(exits, HOLDS), runs_on(exits, TYPED)].concat()
        });
        let mut desk = Desk::new(&settings, to.platform, to.library);
        desk.tap(HOLDS);
        let is = shows(&desk) && desk.state.is_recording_locked();
        expect("it runs on", is, &mut desk)?;
        desk.tap(TAPS);
        let is = !desk.records();
        expect("its end ends it", is, &mut desk)?;
        let is = desk.state.follow.differed == 0;
        expect("the run follows it", is, &mut desk)?;
        desk.did();
        desk.reached();
        for _ in 0..3 {
            desk.tap(TYPED);
        }
        let is = !desk.records() && desk.reached == [TYPED; 3];
        expect("typed", is, &mut desk)
    });
}

/// Where the hold time's box leads on to a recording that no longer waits for
/// the key, no hold shortcut's end is drawn for letting go of it: held past
/// its hold time it starts all the same, and the recording runs on.
#[test]
fn a_hold_key_whose_recording_outlives_it_in_the_picture_starts_on_every_system() {
    every_pair(|from, to| {
        let settings = moved(from, to, |exits| outlives(exits, HOLDS));
        let mut desk = Desk::new(&settings, to.platform, to.library);
        for _ in 0..2 {
            desk.press(HOLDS);
            desk.until(desk.now + HOLD_MS + 100);
            let is = shows(&desk);
            expect("held", is, &mut desk)?;
            desk.release(HOLDS);
            let is = shows(&desk) && desk.state.is_recording_locked();
            expect("let go of, it runs on", is, &mut desk)?;
            desk.tap(TAPS);
            let is = !desk.records();
            expect("its end ends it", is, &mut desk)?;
            desk.tap(HOLDS);
            let is = !desk.records() && desk.state.follow.differed == 0;
            expect("tapped", is, &mut desk)?;
            let expected: &[&str] = if to.holds_back() { &[HOLDS] } else { &[] };
            let reached = desk.reached();
            if reached != expected {
                return Err(format!("the app in front got {reached:?}"));
            }
        }
        Ok(())
    });
}

/// The same key pressed while the dictation before it is at work: it isn't
/// forgotten, whether the hold time is over before that one is or not, and a
/// tap leaves nothing, also where the picture runs on however short the press
/// is and the key is one a person types.
#[test]
fn a_hold_key_that_outlives_its_press_waits_for_the_dictation_at_work() {
    every_pair(|from, to| {
        let settings = moved(from, to, |exits| outlives(exits, HOLDS));
        for held_for in [HOLD_MS + 100, 50] {
            let mut desk = at_work(&settings, to);
            desk.press(HOLDS);
            desk.until(desk.now + held_for);
            desk.finish();
            desk.until(desk.now + HOLD_MS + 100);
            let is = shows(&desk);
            expect(&format!("held for {held_for}"), is, &mut desk)?;
            desk.release(HOLDS);
            desk.escape();
            let is = !desk.records();
            expect("cancelled", is, &mut desk)?;
        }
        if !to.holds_back() || from.holds_back() {
            return Ok(());
        }
        let settings = moved(from, to, |exits| {
            [runs_on(exits, TYPED), outlives(exits, TYPED)].concat()
        });
        // Typed until after the dictation at work is done, and before.
        for ends_between in [true, false] {
            let mut desk = at_work(&settings, to);
            desk.press(TYPED);
            if ends_between {
                desk.finish();
            }
            desk.release(TYPED);
            desk.finish();
            desk.until(desk.now + HOLD_MS + 100);
            let is = !desk.records() && desk.reached == [TYPED];
            expect(&format!("typed, {ends_between}"), is, &mut desk)?;
        }
        Ok(())
    });
}

/// A desk with a dictation at work.
fn at_work(settings: &AppSettings, place: Place) -> Desk {
    let mut desk = Desk::new(settings, place.platform, place.library);
    desk.busy = true;
    desk.tap(TAPS);
    desk.tap(TAPS);
    desk.did();
    desk
}

// ---- Against the picture -----------------------------------------------------

/// A key down: since when, whether its hold time passed, and whether its
/// edges still come to DanyWhere.
struct Finger {
    keys: String,
    since: u64,
    passed: bool,
    heard: bool,
}

/// The press held back.
enum Back {
    /// It starts a recording: whether that is drawn open.
    Starts(String, bool),
    /// One is running that shows: nothing showed yet as this key went down,
    /// and the tap of the last one held back, which it made one, left that
    /// recording running.
    Beside(String),
}

impl Back {
    fn keys(&self) -> &str {
        let (Self::Starts(keys, _) | Self::Beside(keys)) = self;
        keys
    }
}

/// What the boxes say, read off them one by one without the run or the
/// coordinator, on a system that may hold a hold shortcut's press back: then
/// nothing shows before the hold time, and a key let go of or pressed beside
/// it sooner makes it a tap, which is the app's in front. Where a start drawn
/// secret isn't held back, it shows from the press on, and its circle's boxes
/// for another key, which say that the first one is typed, mean nothing.
struct Drawn<'a> {
    exits: &'a [Exit],
    circle: u32,
    records: bool,
    shows: bool,
    down: Vec<Finger>,
    back: Option<Back>,
    /// The circle now is one of a secret start.
    secret: bool,
    ended: usize,
    reached: Vec<String>,
}

impl<'a> Drawn<'a> {
    fn of(exits: &'a [Exit]) -> Self {
        Self {
            exits,
            circle: REST,
            records: false,
            shows: false,
            down: Vec::new(),
            back: None,
            secret: false,
            ended: 0,
            reached: Vec::new(),
        }
    }

    fn at(&self, on: On, keys: &str) -> Option<&'a Exit> {
        let is = |exit: &&Exit| {
            exit.from == self.circle && exit.on == on && exit.keys.as_deref() == Some(keys)
        };
        self.exits.iter().find(is)
    }

    fn take(&mut self, exit: &Exit) {
        for step in &exit.steps {
            match step.action {
                Action::StartRecording | Action::StartSecret | Action::RevealRecording => {
                    (self.records, self.shows) = (true, true);
                }
                Action::DiscardRecording => (self.records, self.shows) = (false, false),
                Action::StopRecording => {
                    self.ended += 1;
                    (self.records, self.shows) = (false, false);
                }
                _ => {}
            }
        }
        self.circle = exit.to;
        let mut steps = exit.steps.iter();
        self.secret = steps.any(|step| step.action == Action::StartSecret);
    }

    fn time(&mut self, now: u64) {
        loop {
            let waits = |one: &&mut Finger| one.heard && !one.passed && one.since + HOLD_MS <= now;
            let due = self
                .down
                .iter_mut()
                .filter(waits)
                .min_by_key(|one| one.since);
            let Some(one) = due else { return };
            one.passed = true;
            let keys = one.keys.clone();
            if let Some(exit) = self.at(On::Time, &keys) {
                self.take(exit);
            }
            if self.back.take_if(|back| back.keys() == keys).is_some() {
                self.shows = true;
            }
        }
    }

    /// The press held back is a tap: the key goes to the app in front.
    fn tapped(&mut self) {
        let Some(back) = self.back.take() else {
            return;
        };
        for one in self.down.iter_mut() {
            one.heard &= one.keys != back.keys();
        }
        let (keys, open) = match back {
            Back::Starts(keys, open) => (keys, open),
            Back::Beside(keys) => return self.reached.push(keys),
        };
        if let Some(exit) = self.at(On::Release, &keys) {
            self.take(exit);
        }
        // Drawn open with no box that drops it, it runs on; a key that is
        // typed never does.
        self.records &= open && keys != TYPED;
        self.shows = self.records;
        if !self.records {
            (self.circle, self.secret) = (REST, false);
        }
        self.reached.push(keys);
    }

    fn press(&mut self, keys: &str, now: u64, heard: bool, held_back: bool) {
        self.time(now);
        self.tapped();
        let one = Finger {
            keys: keys.to_string(),
            since: now,
            passed: false,
            heard,
        };
        self.down.push(one);
        if !heard {
            self.reached.push(keys.to_string());
            return;
        }
        let Some(exit) = self.at(On::Press, keys).filter(|_| !self.secret) else {
            return;
        };
        let showed = self.shows;
        self.take(exit);
        if held_back && showed {
            self.back = Some(Back::Beside(keys.to_string()));
        } else if held_back {
            let mut steps = exit.steps.iter();
            let open = steps.any(|step| step.action == Action::StartRecording);
            self.back = Some(Back::Starts(keys.to_string(), open));
            self.shows = false;
        }
    }

    fn release(&mut self, keys: &str, now: u64) {
        self.time(now);
        if self.back.as_ref().is_some_and(|back| back.keys() == keys) {
            self.tapped();
        }
        let at = self.down.iter().position(|one| one.keys == keys);
        if self.down.remove(at.expect("down")).heard {
            if let Some(exit) = self.at(On::Release, keys) {
                self.take(exit);
            }
        }
    }
}

/// What a person changed besides, at random: a short press that runs on, a
/// hold whose recording outlives it, a key given another combination.
fn changed_at_random(random: &mut Numbers, exits: &[Exit], from: Place) -> Vec<Edit> {
    let mut edits = Vec::new();
    for keys in [HOLDS, HOLDS_TOO, TYPED] {
        if !from.holds_back() && random.below(3) == 0 {
            edits.extend(runs_on(exits, keys));
        }
        if random.below(4) == 0 {
            edits.extend(outlives(exits, keys));
        }
    }
    if random.below(3) == 0 {
        edits.push(Edit::RenameKey {
            from: HOLDS_TOO.to_string(),
            to: "ctrl+shift+f4".to_string(),
        });
    }
    edits
}

#[test]
fn keys_at_random_do_what_the_picture_shows_on_every_system() {
    let more = std::env::var("DANYWHERE_ELSEWHERE_MORE").is_ok();
    let (workflows, sequences) = if more { (6, 40) } else { (2, 8) };
    let random = std::cell::RefCell::new(Numbers(0x0711_2026_1226));
    // Workflows, events, holds that started, taps held back, ends.
    let played = std::cell::Cell::new([0usize; 5]);
    every_pair(|from, to| {
        let below = |many| random.borrow_mut().below(many);
        let mut wrong = Vec::new();
        for _ in 0..workflows {
            let changed = |boxes: &[Exit]| changed_at_random(&mut random.borrow_mut(), boxes, from);
            let settings = moved(from, to, changed);
            let boxes = exits(&settings, to.platform);
            let fresh = Desk::new(&settings, to.platform, to.library);
            let mut counts = played.get();
            counts[0] += 1;
            for _ in 0..sequences {
                let mut desk = fresh.clone();
                let mut drawn = Drawn::of(&boxes);
                let mut line = Vec::new();
                for _ in 0..16 {
                    let all = [
                        HOLDS,
                        HOLDS,
                        HOLDS_TOO,
                        "ctrl+shift+f4",
                        TYPED,
                        BOTH,
                        TAPS,
                        "a",
                    ];
                    let keys = all[below(all.len())];
                    let was_back = drawn.back.is_some();
                    let ended = drawn.ended;
                    if desk.down.iter().any(|down| down.combo == keys) {
                        line.push(format!("{keys} up at {}", desk.now + 5));
                        let at = desk.now + 5;
                        desk.release(keys);
                        drawn.release(keys, at);
                    } else {
                        desk.press(keys);
                        line.push(format!("{keys} down at {}", desk.now));
                        let heard = desk.binding_of(keys).is_some();
                        let mut down = desk.down.iter();
                        let held_back =
                            down.any(|one| one.combo == keys && one.press == KeyPress::Back);
                        drawn.press(keys, desk.now, heard, held_back);
                    }
                    counts[1] += 1;
                    counts[3] += usize::from(was_back && drawn.back.is_none());
                    let hold = below(2) == 0;
                    let shown = drawn.shows;
                    desk.until(desk.now + if hold { HOLD_MS + 50 } else { 10 });
                    drawn.time(desk.now);
                    counts[2] += usize::from(!shown && drawn.shows);
                    counts[4] += usize::from(drawn.ended > ended);
                    let did = desk.shared.app().did.clone();
                    let stops = did.iter().filter(|did| did.starts_with("stop")).count();
                    let is = (desk.records(), shows(&desk), stops, desk.reached.clone());
                    let should = (
                        drawn.records,
                        drawn.shows,
                        drawn.ended,
                        drawn.reached.clone(),
                    );
                    if is != should {
                        wrong.push(format!("is {is:?}, drawn {should:?}, {line:?}, {did:?}"));
                        break;
                    }
                }
            }
            played.set(counts);
        }
        let many = workflows * sequences;
        match wrong.iter().min_by_key(|what| what.len()) {
            Some(what) => Err(format!("{} of {many}: {what}", wrong.len())),
            None => Ok(()),
        }
    });
    let played = played.get();
    println!("workflows, events, holds shown, taps held back, ends: {played:?}");
    assert!(played.iter().all(|count| *count > 50), "{played:?}");
}
