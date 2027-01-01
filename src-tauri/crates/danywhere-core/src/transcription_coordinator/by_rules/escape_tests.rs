//! Escape between two dictations that follow each other fast: who gets it, what
//! it breaks off, and in which order everything arrives in the application in
//! front. On the app's whole way with the rules deciding, with every keyboard
//! library by the rules of every system; what holds back the keys typed is
//! driven by `typed_keys` as in the app, and does what handy-keys does.

use super::super::workflow_proof::{library_name, system_name, LIBRARIES, SYSTEMS};
use super::told::Word;
use super::*;
use crate::typed_keys::{Keeper, KeeperAction};

const ESCAPE: &str = "escape";
const CANCEL: &str = "cancel";

/// When Escape is pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum When {
    /// Nothing records or waits; the first text is worked on.
    AtWork,
    /// The same, and the second dictation is asked for.
    SecondWaits,
    /// The first text is on its way in, and the second dictation records.
    SecondRecords,
    /// The only dictation records.
    OnlyOneRecords,
}
use When::*;

const MOMENTS: [When; 4] = [AtWork, SecondWaits, SecondRecords, OnlyOneRecords];

/// A person who dictates and types, and the application in front.
struct Front {
    desk: Desk,
    keeper: Keeper,
    /// Whether this system holds back what is typed.
    can_hold: bool,
    /// The keyboard library is closed: what is typed waits.
    closed: bool,
    held: Vec<(Instant, String)>,
    /// What the application got, in its order.
    window: Vec<String>,
    /// How many of the words the app was told are heard here.
    heard: usize,
    session: u64,
    /// Escape is the cancel shortcut, which Linux doesn't register
    /// (`shortcut::reconcile_cancel_shortcut`).
    cancels: bool,
}

impl Front {
    fn new(settings: &AppSettings, platform: KeyPlatform, library: KeyboardImplementation) -> Self {
        let mut desk = Desk::new(settings, platform, library);
        desk.busy = true;
        Self {
            desk,
            keeper: Keeper::default(),
            can_hold: crate::typed_keys::applies(true, settings, platform),
            closed: false,
            held: Vec::new(),
            window: Vec::new(),
            heard: 0,
            session: 0,
            cancels: platform != KeyPlatform::Linux
                && settings.bindings[CANCEL].current_binding == ESCAPE,
        }
    }

    fn does(&mut self, action: KeeperAction) {
        match action {
            KeeperAction::Nothing | KeeperAction::Refresh => {}
            KeeperAction::Close => self.closed = true,
            KeeperAction::ReleaseUntil(until) => self.lets_out(until),
            KeeperAction::ReleaseAll => self.opens(),
        }
    }

    fn lets_out(&mut self, until: Instant) {
        let out = self.held.extract_if(.., |(at, _)| *at <= until);
        self.window.extend(out.map(|(_, key)| key));
    }

    fn opens(&mut self) {
        self.lets_out(self.desk.at());
        self.closed = false;
    }

    /// The phases told since, as `shortcut::typed_keys` hears them.
    fn hears(&mut self) {
        let words = self.desk.shared.app().told.words[self.heard..].to_vec();
        self.heard += words.len();
        let now = self.desk.at();
        for (_, word) in words {
            let Word::Phase(phase) = word else { continue };
            let action = match phase {
                RecordingPhase::Started => {
                    self.session += 1;
                    let since = self.desk.shared.app().typed;
                    let Some(since) = since.filter(|_| self.can_hold) else {
                        continue;
                    };
                    self.keeper.on_started(since, self.session)
                }
                RecordingPhase::Cancelled => self.keeper.on_cancelled(now),
                _ => KeeperAction::Nothing,
            };
            self.does(action);
        }
    }

    fn did(&mut self) -> Vec<String> {
        self.desk.did()
    }

    fn command(&mut self, command: Command) {
        self.desk.command(command);
        self.hears();
    }

    /// `key`, which starts a recording and ends it.
    fn taps(&mut self, key: &str) {
        self.desk.tap(key);
        self.hears();
    }

    fn types(&mut self, key: &str) {
        self.desk.until(self.desk.now + 40);
        if self.desk.hears(key).is_some() {
            self.desk.tap(key);
            self.hears();
            return;
        }
        if !self.closed {
            self.window.push(key.to_string());
            return;
        }
        // Whatever the key: none opens the library by its name
        // (`danywhere_platform::own_keys_out` reads that in its source).
        self.held.push((self.desk.at(), key.to_string()));
    }

    /// Escape is pressed: the cancel shortcut while a recording shows.
    fn escape(&mut self) {
        if self.cancels && self.desk.phase().records_shown() {
            self.desk.until(self.desk.now + 40);
            self.command(Command::Cancel);
        } else {
            self.types(ESCAPE);
        }
    }

    /// The flow is through with the dictation of `session`, whose paste thread
    /// runs from now on.
    fn worked(&mut self, session: u64) {
        self.desk.until(self.desk.now + 40);
        self.keeper.on_delivery_begins(session);
        self.command(Command::Inserting);
        let action = self.keeper.on_finished(self.desk.at(), session);
        self.does(action);
        self.command(Command::ProcessingFinished);
    }

    /// Its text goes in, and that thread ends.
    fn arrives(&mut self, session: u64) {
        self.desk.until(self.desk.now + 40);
        self.window.push("Text".to_string());
        self.command(Command::Inserted);
        let action = self.keeper.on_delivery_ends(self.desk.at(), session);
        self.does(action);
    }
}

/// What came of a play: what was carried out from the Escape on, without the
/// ends and starts by the start key, and what the application got.
struct Came {
    cancelled: bool,
    began: usize,
    window: String,
}

/// "a" is typed in the first recording and "b" after its end, where `types`,
/// then Escape at `when`; whatever goes on goes on to its text.
fn played(mut front: Front, key: &str, when: When, types: bool) -> Came {
    let typed = |front: &mut Front, key: &str| {
        if types {
            front.types(key);
        }
    };
    front.taps(key);
    assert!(front.desk.records());
    typed(&mut front, "a");
    if when != OnlyOneRecords {
        front.taps(key);
        assert!(front.desk.is_at_work());
    }
    typed(&mut front, "b");
    if matches!(when, SecondWaits | SecondRecords) {
        front.taps(key);
    }
    if when == SecondRecords {
        front.worked(1);
        assert!(front.desk.records());
    }
    front.did();
    front.escape();
    if matches!(when, AtWork | SecondWaits) {
        front.worked(1);
    }
    if when != OnlyOneRecords {
        front.arrives(1);
    }
    if front.desk.records() {
        let session = front.session;
        front.taps(key);
        front.worked(session);
        front.arrives(session);
    }
    let did = front.did();
    let drops = ["cancel the recording", "cancel", "discard_recording"];
    Came {
        cancelled: did.iter().any(|one| drops.contains(&one.as_str())),
        began: did.iter().filter(|one| *one == "start_recording").count(),
        window: front.window.join(" "),
    }
}

/// The factory's settings, where `keys` is the cancel shortcut of every layer.
fn cancelling_by(
    keys: &str,
    platform: KeyPlatform,
    library: KeyboardImplementation,
) -> AppSettings {
    let mut settings = factory(platform, library);
    let defaults = settings.default_values.iter_mut();
    let values = defaults.chain(settings.profiles.iter_mut().map(|one| &mut one.values));
    let layers = values.map(|values| &mut values.bindings);
    for bindings in layers.chain([&mut settings.bindings]) {
        let cancel = bindings.get_mut(CANCEL).expect("the cancel shortcut");
        cancel.current_binding = keys.to_string();
    }
    settings
}

/// Runs `check` by the rules of every system with every library.
fn on_each(check: impl Fn(KeyPlatform, KeyboardImplementation, &str)) {
    for platform in SYSTEMS {
        for library in LIBRARIES {
            let name = format!("{}, {}", system_name(platform), library_name(library));
            check(platform, library, &name);
        }
    }
}

/// Escape is DanyWhere's only where it cancels a recording that shows; else the
/// application gets it, and every dictation asked for comes to its text.
#[test]
fn escape_breaks_off_a_recording_that_shows_and_nothing_else() {
    on_each(|platform, library, name| {
        let settings = factory(platform, library);
        let key = known(&settings, platform).key;
        for when in MOMENTS {
            for types in [false, true] {
                let name = format!("{name}, {when:?}, typed: {types}");
                let front = Front::new(&settings, platform, library);
                let came = played(front, &key, when, types);
                let records = matches!(when, SecondRecords | OnlyOneRecords);
                let cancels = records && platform != KeyPlatform::Linux;
                assert_eq!(came.cancelled, cancels, "{name}");
                assert_eq!(came.window.contains(ESCAPE), !cancels, "{name}");
                assert_eq!(came.began, usize::from(when == SecondWaits), "{name}");
                let texts = came.window.matches("Text").count();
                let asked = match when {
                    AtWork | OnlyOneRecords => 1,
                    SecondWaits | SecondRecords => 2,
                };
                assert_eq!(texts, asked - usize::from(cancels), "{name}");
            }
        }
    });
}

/// Where the keys typed are held back and Escape is the application's, "a", "b"
/// and Escape come as `expected`, with Escape the cancel shortcut or not.
fn comes_in_the_order_typed(when: When, expected: &str) {
    let mut played_on = 0;
    let mut apart = Vec::new();
    for platform in SYSTEMS {
        for cancel in [ESCAPE, "f13"] {
            let library = KeyboardImplementation::HandyKeys;
            let settings = cancelling_by(cancel, platform, library);
            let front = Front::new(&settings, platform, library);
            let records = matches!(when, SecondRecords | OnlyOneRecords);
            if !front.can_hold || (records && front.cancels) {
                continue;
            }
            played_on += 1;
            let key = known(&settings, platform).key;
            let got = played(front, &key, when, true).window;
            if got != expected {
                let system = system_name(platform);
                apart.push(format!("{system}, {cancel} cancels: {got}"));
            }
        }
    }
    assert!(played_on > 0);
    assert!(apart.is_empty(), "not \"{expected}\": {apart:#?}");
}

#[test]
fn escape_while_the_only_dictation_is_worked_on_comes_after_its_text() {
    comes_in_the_order_typed(AtWork, "Text a b escape");
}

/// Pressed after the key that asks for the next dictation, it is typed for that
/// one, as every key is from then on.
#[test]
fn escape_while_the_next_dictation_waits_comes_after_both_texts() {
    comes_in_the_order_typed(SecondWaits, "Text a b Text escape");
}

#[test]
fn escape_in_the_next_recording_which_it_does_not_cancel_comes_after_both_texts() {
    comes_in_the_order_typed(SecondRecords, "Text a b Text escape");
}

#[test]
fn escape_in_the_only_recording_which_it_does_not_cancel_comes_after_its_text() {
    comes_in_the_order_typed(OnlyOneRecords, "Text a b escape");
}

// ---- A transition drawn at Escape --------------------------------------------

/// None can be drawn as long as Escape is the cancel shortcut, in no state and
/// on no system.
#[test]
fn no_transition_can_be_drawn_at_escape_while_it_is_the_cancel_shortcut() {
    on_each(|platform, library, name| {
        let settings = factory(platform, library);
        let free = Target::Circle(known(&settings, platform).free);
        for from in [REST_, free] {
            let mut settings = settings.clone();
            let edit = exit(from, On::Press, ESCAPE, TWO);
            let edits = Edit::Several { edits: vec![edit] };
            let refused = stored::edit_layer(&mut settings, DEFAULT_PROFILE_ID, &edits, platform);
            let refused = refused.expect_err(name).to_string();
            assert!(
                refused.starts_with("key-of-shortcut:cancel:"),
                "{name}: {refused}"
            );
        }
    });
}

/// With another cancel shortcut it can, here by the rules of macOS. While the
/// second dictation waits, the workflow is in the state of its recording
/// already, but only the keys of the state before are registered: the
/// transition of the recording's state is left out, and that of the state
/// before is taken from the application and does nothing.
#[test]
fn a_transition_drawn_at_escape_runs_except_while_a_dictation_waits() {
    let (platform, library) = (KeyPlatform::Macos, KeyboardImplementation::HandyKeys);
    let settings = cancelling_by("f13", platform, library);
    let known = known(&settings, platform);
    let free = Target::Circle(known.free);
    let discards = doing(
        exit(free, On::Press, ESCAPE, REST_),
        &[Action::DiscardRecording],
    );
    let switches = vec![
        exit(REST_, On::Press, ESCAPE, TWO),
        exit(TWO, On::Press, ESCAPE, REST_),
    ];
    // Where Escape is pressed, whether the application gets it, and whether the
    // transition ran: a recording dropped, or another state.
    let of_the_recording = [
        (AtWork, true, false),
        (SecondWaits, true, false),
        (SecondRecords, false, true),
        (OnlyOneRecords, false, true),
    ];
    let of_rest = [(AtWork, false, true), (SecondWaits, false, false)];
    for (edits, moments) in [
        (vec![discards], &of_the_recording[..]),
        (switches, &of_rest[..]),
    ] {
        let settings = edited(&settings, DEFAULT_PROFILE_ID, edits, platform);
        for &(when, to_app, runs) in moments {
            let mut front = Front::new(&settings, platform, library);
            front.taps(&known.key);
            if when != OnlyOneRecords {
                front.taps(&known.key);
            }
            if matches!(when, SecondWaits | SecondRecords) {
                front.taps(&known.key);
            }
            if when == SecondRecords {
                front.worked(1);
            }
            let before = front.desk.in_circle();
            let waits = when == SecondWaits;
            assert!(!waits || before == Some(known.free), "{when:?}: {before:?}");
            front.did();
            front.escape();
            let held = front.held.iter().map(|(_, key)| key);
            let mut typed = front.window.iter().chain(held);
            assert_eq!(typed.any(|key| key == ESCAPE), to_app, "{when:?}");
            let ran = front.desk.in_circle() != before;
            assert_eq!(ran, runs, "{when:?}");
            let dropped = front.did().contains(&"discard_recording".to_string());
            let records = matches!(when, SecondRecords | OnlyOneRecords);
            assert_eq!(dropped, records, "{when:?}");
        }
    }
}
