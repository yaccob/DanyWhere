//! A workflow a person changed on one system, run on another: the picture
//! goes along as it is stored, so a hold shortcut's start is drawn secret
//! where it was changed on macOS with handy-keys, and open everywhere else.
//! Whichever it is, a hold shortcut that starts a recording in the picture
//! starts one on every system, and on macOS with handy-keys a key a person
//! types is the shortcut's only where its start is drawn open.

use super::*;
use crate::end_keys::EndKey;
use crate::start_keys::StartKey;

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
    desk.phase().records_shown()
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
            let is = desk.reached.is_empty() && desk.differed() == 0;
            expect(&format!("{key} is the shortcut's"), is, &mut desk)?;
            desk.did();
        }
        Ok(())
    });
}

/// Too short a press records nothing. Where its box begins the recording
/// secretly it is held back, and the key goes to the app in front with nothing
/// shown of it; a box drawn on a system that holds no key back begins it openly,
/// so there the key is the shortcut's from its press on.
#[test]
fn a_hold_key_tapped_is_dropped_and_typed_only_where_it_is_drawn_secret() {
    every_pair(|from, to| {
        let mut desk = Desk::new(&moved(from, to, unchanged), to.platform, to.library);
        for key in [HOLDS, HOLDS_TOO, TYPED, TYPED] {
            desk.tap(key);
            let is = !desk.records();
            expect(&format!("{key} tapped"), is, &mut desk)?;
            let expected: &[&str] = match (to.holds_back(), from.holds_back(), key) {
                (true, true, _) => &["start_secret", "discard_recording"],
                (false, _, TYPED) => &[],
                _ => &["start_recording", "discard_recording"],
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
        let expected: &[&str] = match (to.holds_back(), from.holds_back()) {
            (true, true) => &[HOLDS, HOLDS_TOO, TYPED, TYPED, TYPED, "a", TYPED],
            (true, false) => &["a"],
            (false, _) => &[TYPED, TYPED, TYPED, "a", TYPED],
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
