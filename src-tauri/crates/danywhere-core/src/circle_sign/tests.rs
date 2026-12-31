use super::*;
use crate::tray_i18n::get_tray_translations;
use std::cell::{Cell, RefCell};

const SYSTEMS: [KeyPlatform; 3] = [KeyPlatform::Macos, KeyPlatform::Windows, KeyPlatform::Linux];

fn english() -> TrayStrings {
    get_tray_translations(Some("en".to_string()))
}

fn in_circle(layer: &str, circle: u32, name: Option<&str>) -> WorkflowCircleNow {
    WorkflowCircleNow {
        layer: layer.to_string(),
        circle,
        name: name.map(str::to_string),
    }
}

fn named(name: &str) -> CircleSign {
    CircleSign::Named {
        name: name.to_string(),
    }
}

fn tray_of(sign: &CircleSign, platform: KeyPlatform) -> TrayCircle {
    tray_circle(sign, platform, &english()).expect("the tray has it")
}

/// What a person sees and hears: the overlay's text, and the notifications.
pub(crate) struct Screen {
    on: Cell<bool>,
    tray: bool,
    pub(crate) taken: Cell<bool>,
    /// A short message has it, such as another profile's name.
    message: Cell<bool>,
    /// The overlay takes the keyboard while it shows.
    takes_the_keyboard: Cell<bool>,
    /// A state was taken off, so the overlay hid.
    hid: Cell<bool>,
    overlay: RefCell<Option<CircleSign>>,
    /// How often the overlay came up with a state.
    shown: Cell<usize>,
    notified: RefCell<Vec<CircleSign>>,
}

impl Screen {
    fn new(on: bool, tray: bool) -> Self {
        Self {
            on: Cell::new(on),
            tray,
            taken: Cell::new(false),
            message: Cell::new(false),
            takes_the_keyboard: Cell::new(false),
            hid: Cell::new(false),
            overlay: RefCell::default(),
            shown: Cell::new(0),
            notified: RefCell::default(),
        }
    }

    pub(crate) fn says(&self) -> Option<CircleSign> {
        self.overlay.borrow().clone()
    }

    /// How long `sign` shows, as `overlay::circle::show` asks it.
    fn shown_for(&self, sign: &CircleSign) -> Option<Duration> {
        sign.shown_for(self.takes_the_keyboard.get())
    }

    /// A recording begins: its own overlay takes the place of the text.
    pub(crate) fn recording_begins(&self) {
        self.taken.set(true);
        self.overlay.replace(None);
    }

    /// A short message takes the place of the text.
    fn message_shows(&self) {
        self.message.set(true);
        self.overlay.replace(None);
    }
}

impl CircleSurface for Screen {
    fn overlay_shows(&self) -> bool {
        self.on.get()
    }
    fn overlay_taken(&self) -> bool {
        self.taken.get()
    }
    fn overlay_gives_way(&self) -> bool {
        let stands = |sign: &CircleSign| self.shown_for(sign).is_none();
        !self.message.get() && self.overlay.borrow().as_ref().is_none_or(stands)
    }
    fn overlay_takes_the_keyboard(&self) -> bool {
        self.takes_the_keyboard.get()
    }
    fn say_on_overlay(&self, sign: &CircleSign) {
        assert!(self.on.get(), "the overlay is off");
        assert!(!self.taken.get(), "over a dictation's overlay");
        self.message.set(false);
        self.shown.set(self.shown.get() + 1);
        self.overlay.replace(Some(sign.clone()));
    }
    fn rename_on_overlay(&self, sign: &CircleSign) {
        let mut overlay = self.overlay.borrow_mut();
        if overlay.is_some() {
            overlay.replace(sign.clone());
        }
    }
    fn take_off_overlay(&self) {
        let hides = self.overlay.replace(None).is_some();
        self.hid.set(hides);
    }
    fn notify_without_tray(&self, sign: &CircleSign) {
        if !self.tray {
            self.notified.borrow_mut().push(sign.clone());
        }
    }
}

/// The app between the coordinator and the screen: the circle told last,
/// as `app_ports::workflow_circle` keeps it.
pub(crate) struct App {
    pub(crate) screen: Screen,
    teller: CircleTeller,
    numbers: CircleNumbers,
    told: RefCell<Option<Stand>>,
}

impl App {
    /// Started, with the default's workflow at rest told, as the first pass
    /// of the shortcuts does.
    pub(crate) fn new(on: bool, tray: bool) -> Self {
        let app = Self::starting(on, tray);
        app.goes_to(at_rest(), CircleChange::Switched);
        app
    }

    fn starting(on: bool, tray: bool) -> Self {
        Self {
            screen: Screen::new(on, tray),
            teller: CircleTeller::default(),
            numbers: CircleNumbers::default(),
            told: RefCell::default(),
        }
    }

    fn now(&self) -> CircleSign {
        self.told
            .borrow()
            .as_ref()
            .map_or(CircleSign::Rest, |stand| {
                CircleSign::of(&stand.now, &self.numbers)
            })
    }

    fn goes_to(&self, now: WorkflowCircleNow, why: CircleChange) {
        self.stands(now, false, Some(why));
    }

    pub(crate) fn stands(&self, now: WorkflowCircleNow, passes: bool, why: Option<CircleChange>) {
        let before = self.told.take();
        let (stand, why) = Stand::after(before.as_ref(), now, passes, why);
        self.told.replace(Some(stand.clone()));
        let passed = before.is_some_and(|before| before.passes);
        if why.is_some() || passed != stand.passes {
            self.teller.changed(&self.screen, &stand, &self.now(), why);
            // Each hide asks again.
            if self.screen.hid.take() {
                self.free();
            }
        }
    }

    /// A key leads to `now`, which is over once that key goes up.
    fn holds(&self, now: WorkflowCircleNow) {
        self.stands(now, true, Some(CircleChange::Switched));
    }

    /// Every time the overlay counts is up.
    pub(crate) fn time_passes(&self) {
        let says = self.screen.says();
        let is_over = says.is_some_and(|sign| self.screen.shown_for(&sign).is_some());
        if self.screen.message.replace(false) || is_over {
            self.screen.overlay.replace(None);
            self.free();
        }
    }

    /// The overlay is switched on or off in the settings.
    fn overlay_set(&self, on: bool) {
        self.screen.on.set(on);
        let stand = self.told.borrow().clone().expect("told at the start");
        self.teller.overlay_set(&self.screen, &stand, &self.now());
    }

    fn switches(&self, now: WorkflowCircleNow) {
        self.goes_to(now, CircleChange::Switched);
    }

    /// The window that draws tells the picture's number of `circle`.
    fn picture_says(&self, layer: &str, circle: u32, number: u32) {
        if self
            .numbers
            .tell(layer, vec![CircleNumber { circle, number }])
        {
            self.teller.numbered(&self.screen, &self.now());
        }
    }

    pub(crate) fn overlay_hidden(&self) {
        self.screen.taken.set(false);
        self.free();
    }

    fn free(&self) {
        if let Some(stand) = self.told.borrow().as_ref() {
            self.teller.overlay_free(&self.screen, stand, &self.now());
        }
    }

    fn tray(&self) -> Option<TrayCircle> {
        let told = self.told.borrow();
        let sign = CircleSign::of(&told.as_ref()?.settled, &self.numbers);
        tray_circle(&sign, KeyPlatform::Macos, &english())
    }

    pub(crate) fn tray_line(&self) -> Option<String> {
        self.tray().map(|tray| tray.line)
    }
}

fn english_state() -> WorkflowCircleNow {
    in_circle("default", 7, Some("English"))
}

fn at_rest() -> WorkflowCircleNow {
    WorkflowCircleNow::at_rest("default")
}

#[test]
fn switching_and_back_is_said_and_the_tray_has_it_meanwhile() {
    let app = App::new(true, true);
    app.switches(english_state());
    assert_eq!(app.screen.says(), Some(named("English")));
    assert_eq!(
        app.tray().map(|tray| tray.line),
        Some("State: English".into())
    );
    app.switches(at_rest());
    assert_eq!(app.screen.says(), Some(CircleSign::Rest));
    assert_eq!(app.tray(), None);
}

#[test]
fn the_next_press_changes_the_text_at_once() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.switches(in_circle("default", 8, Some("Letters")));
    assert_eq!(app.screen.says(), Some(named("Letters")));
}

#[test]
fn a_recording_begun_meanwhile_keeps_the_overlay_and_the_name_comes_back() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.screen.recording_begins();
    // It ends where it came from, so nothing changed.
    app.goes_to(english_state(), CircleChange::Dictation);
    assert_eq!(app.screen.says(), None, "its text is still worked on");
    app.overlay_hidden();
    assert_eq!(app.screen.says(), Some(named("English")));
    app.time_passes();
    assert_eq!(app.screen.says(), Some(named("English")));
    assert!(app.tray().is_some(), "the tray still has it");
}

#[test]
fn a_switch_while_a_dictation_is_at_work_is_said_once_the_overlay_is_free() {
    let app = App::new(true, true);
    app.screen.recording_begins();
    app.switches(english_state());
    assert_eq!(app.screen.says(), None);
    assert!(app.tray().is_some(), "the tray at once");
    app.overlay_hidden();
    assert_eq!(app.screen.says(), Some(named("English")));
}

#[test]
fn that_rest_applies_again_is_said_once_only() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.screen.recording_begins();
    app.goes_to(at_rest(), CircleChange::Dictation);
    app.overlay_hidden();
    assert_eq!(app.screen.says(), Some(CircleSign::Rest));
    app.time_passes();
    assert_eq!(app.screen.says(), None);
    app.overlay_hidden();
    assert_eq!(app.screen.says(), None);
}

#[test]
fn a_state_stands_until_another_applies() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.time_passes();
    assert_eq!(app.screen.says(), Some(named("English")));
    app.switches(in_circle("default", 8, None));
    app.time_passes();
    assert_eq!(app.screen.says(), Some(CircleSign::Unnumbered));
    app.switches(at_rest());
    assert_eq!(app.screen.says(), Some(CircleSign::Rest), "for its time");
    app.time_passes();
    assert_eq!(app.screen.says(), None);
}

#[test]
fn a_name_that_applies_no_more_leaves_the_overlay_of_a_dictation_that_shows_nothing() {
    let letters = in_circle("mail", 3, Some("Letters"));
    for now in [english_state(), at_rest(), letters] {
        let app = App::new(true, true);
        app.switches(in_circle("default", 8, Some("Before")));
        app.screen.taken.set(true);
        app.goes_to(now, CircleChange::Dictation);
        assert_eq!(app.screen.says(), None);
        app.overlay_hidden();
        assert_eq!(app.screen.says(), Some(app.now()));
    }
}

#[test]
fn a_short_message_takes_its_place_only_for_its_time() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.screen.message_shows();
    app.free();
    assert_eq!(app.screen.says(), None, "the message has its time");
    app.time_passes();
    assert_eq!(app.screen.says(), Some(named("English")));
}

#[test]
fn a_state_a_key_holds_is_not_said_itself() {
    let held = || in_circle("default", 9, Some("Held"));
    // Out of rest and back, which is said as any way to rest.
    let app = App::new(true, false);
    app.holds(held());
    assert_eq!(app.screen.says(), None);
    app.switches(at_rest());
    assert_eq!(app.screen.says(), Some(CircleSign::Rest));
    assert_eq!(app.screen.shown.get(), 1);
    // Out of a state and back: its name stays all the while.
    app.switches(english_state());
    app.holds(held());
    assert_eq!(app.screen.says(), Some(named("English")));
    app.switches(english_state());
    assert_eq!(app.screen.says(), Some(named("English")));
    // On to another, and to rest.
    app.holds(held());
    app.switches(in_circle("default", 8, Some("Letters")));
    assert_eq!(app.screen.says(), Some(named("Letters")));
    app.holds(held());
    app.switches(at_rest());
    assert_eq!(app.screen.says(), Some(CircleSign::Rest));
    // The notification says the same.
    let off = App::new(false, false);
    off.holds(held());
    assert!(off.screen.notified.borrow().is_empty());
    off.switches(at_rest());
    assert_eq!(*off.screen.notified.borrow(), [CircleSign::Rest]);
}

/// The key goes up while a short message shows, "On the clipboard" after a
/// dictation or the name of the profile come back to: the message has its
/// time, and rest is said after it.
#[test]
fn rest_after_a_state_a_key_held_waits_for_the_message_that_shows() {
    let held = || in_circle("default", 9, Some("Held"));
    for by_profile in [false, true] {
        let app = App::new(true, true);
        app.holds(held());
        if by_profile {
            app.switches(WorkflowCircleNow::at_rest("mail"));
        }
        app.screen.message_shows();
        if by_profile {
            app.stands(held(), true, None);
        }
        app.switches(at_rest());
        assert!(app.screen.message.get(), "by the profile: {by_profile}");
        app.time_passes();
        assert_eq!(app.screen.says(), Some(CircleSign::Rest));
        // Said anew while it shows, not once more after it.
        app.holds(held());
        app.switches(at_rest());
        assert_eq!(app.screen.says(), Some(CircleSign::Rest));
        app.time_passes();
        assert_eq!(app.screen.says(), None);
    }
}

/// A key goes up at rest though its release leads out of there: it is over
/// unheard, and nothing led to rest.
#[test]
fn rest_that_was_there_all_the_while_is_not_said() {
    let app = App::new(true, true);
    app.stands(at_rest(), true, None);
    app.stands(at_rest(), false, None);
    assert_eq!(app.screen.shown.get(), 0);
}

#[test]
fn a_dictation_made_while_a_key_holds_a_state_brings_back_the_one_before() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.holds(in_circle("default", 9, Some("Held")));
    app.screen.recording_begins();
    app.overlay_hidden();
    assert_eq!(app.screen.says(), None, "the key is still down");
    app.switches(english_state());
    assert_eq!(app.screen.says(), Some(named("English")));
}

#[test]
fn a_word_on_rest_still_to_be_said_waits_for_the_key_to_go_up() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.screen.recording_begins();
    app.goes_to(at_rest(), CircleChange::Dictation);
    app.holds(in_circle("default", 9, None));
    app.overlay_hidden();
    assert_eq!(app.screen.says(), None);
    app.switches(at_rest());
    assert_eq!(app.screen.says(), Some(CircleSign::Rest));
}

#[test]
fn a_state_whose_key_went_up_unheard_is_said_after_all() {
    let app = App::new(true, true);
    app.holds(english_state());
    assert_eq!(app.screen.says(), None);
    assert_eq!(app.tray_line(), None);
    app.stands(english_state(), false, None);
    assert_eq!(app.screen.says(), Some(named("English")));
    assert_eq!(app.tray_line().as_deref(), Some("State: English"));
}

/// The tray and the overlay go by one rule: a state that a key which is down
/// ends is none for either, and what was before stays.
#[test]
fn the_tray_names_a_state_a_key_holds_no_more_than_the_overlay() {
    let held = || in_circle("default", 9, Some("Held"));
    let app = App::new(true, true);
    app.holds(held());
    assert_eq!((app.screen.says(), app.tray_line()), (None, None));
    app.switches(at_rest());
    app.switches(english_state());
    app.holds(held());
    assert_eq!(app.screen.says(), Some(named("English")));
    assert_eq!(app.tray_line().as_deref(), Some("State: English"));
    // From one held state on to another.
    app.holds(in_circle("default", 10, None));
    assert_eq!(app.tray_line().as_deref(), Some("State: English"));
    app.switches(in_circle("default", 8, Some("Letters")));
    assert_eq!(app.screen.says(), Some(named("Letters")));
    assert_eq!(app.tray_line().as_deref(), Some("State: Letters"));
    // Another profile's workflow, held where it is: nothing of the one before.
    app.holds(in_circle("mail", 3, Some("Held")));
    assert_eq!((app.screen.says(), app.tray_line()), (None, None));
}

/// Where the overlay takes the keyboard from the application in front while
/// it shows, no state stands there: it has its time, as rest has, and
/// nothing brings it back but another change.
#[test]
fn an_overlay_that_takes_the_keyboard_has_a_state_only_for_its_time() {
    let app = App::new(true, true);
    app.screen.takes_the_keyboard.set(true);
    app.switches(english_state());
    assert_eq!(app.screen.says(), Some(named("English")));
    app.time_passes();
    assert_eq!(app.screen.says(), None, "its time is up");
    assert_eq!(app.tray_line().as_deref(), Some("State: English"));
    let stays_away = |what: &str| assert_eq!(app.screen.says(), None, "{what}");
    app.free();
    stays_away("the overlay hid");
    app.screen.recording_begins();
    app.overlay_hidden();
    stays_away("a dictation is over");
    app.screen.message_shows();
    app.time_passes();
    stays_away("a message is over");
    app.holds(in_circle("default", 9, None));
    app.switches(english_state());
    stays_away("a key went up");
    app.overlay_set(false);
    app.overlay_set(true);
    stays_away("the overlay was switched on");
    app.switches(in_circle("mail", 3, Some("Letters")));
    stays_away("another profile applies");
    assert_eq!(app.screen.shown.get(), 1);
    // The next change is said, one during a dictation after it, once.
    app.switches(in_circle("mail", 4, Some("Lists")));
    assert_eq!(app.screen.says(), Some(named("Lists")));
    app.screen.recording_begins();
    app.goes_to(
        in_circle("mail", 3, Some("Letters")),
        CircleChange::Dictation,
    );
    app.overlay_hidden();
    assert_eq!(app.screen.says(), Some(named("Letters")));
    app.time_passes();
    assert_eq!(app.screen.says(), None);
    // One that applies no more goes before its time.
    app.switches(in_circle("mail", 4, Some("Lists")));
    app.switches(at_rest());
    assert_eq!(app.screen.says(), None);
}

/// Another profile comes to the front while a short message shows, such as
/// that profile's name or "On the clipboard": the message has its time, and
/// the profile's state comes after it.
#[test]
fn another_profiles_state_waits_for_the_message_that_shows() {
    let letters = || in_circle("mail", 3, Some("Letters"));
    for before in [at_rest(), english_state()] {
        let app = App::new(true, true);
        app.switches(before);
        app.time_passes();
        app.screen.message_shows();
        app.switches(letters());
        assert!(app.screen.message.get(), "the message still shows");
        assert_eq!(app.screen.says(), None);
        app.time_passes();
        assert_eq!(app.screen.says(), Some(named("Letters")));
    }
    // One at rest says nothing after it either.
    let app = App::new(true, true);
    app.switches(english_state());
    app.screen.message_shows();
    app.switches(WorkflowCircleNow::at_rest("mail"));
    app.time_passes();
    assert_eq!(app.screen.says(), None);
    // The word on rest is about the profile before: it doesn't hold it up.
    app.switches(english_state());
    app.switches(at_rest());
    assert_eq!(app.screen.says(), Some(CircleSign::Rest));
    app.switches(letters());
    assert_eq!(app.screen.says(), Some(named("Letters")));
}

#[test]
fn the_overlay_switched_off_and_on_goes_and_comes_back() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.overlay_set(false);
    assert_eq!(app.screen.says(), None);
    app.overlay_hidden();
    assert_eq!(app.screen.says(), None, "it stays off");
    app.overlay_set(true);
    assert_eq!(app.screen.says(), Some(named("English")));
    // At rest it brings nothing, nor over a dictation.
    app.switches(at_rest());
    app.time_passes();
    app.overlay_set(false);
    app.overlay_set(true);
    assert_eq!(app.screen.says(), None);
    app.switches(english_state());
    app.screen.recording_begins();
    app.overlay_set(true);
    assert_eq!(app.screen.says(), None);
}

#[test]
fn a_dictation_that_ends_in_another_state_says_so_after_it() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.screen.recording_begins();
    app.goes_to(at_rest(), CircleChange::Dictation);
    assert_eq!(app.screen.says(), None);
    app.overlay_hidden();
    assert_eq!(app.screen.says(), Some(CircleSign::Rest));
}

#[test]
fn an_overlay_hidden_while_the_next_recording_runs_still_owes_it() {
    let app = App::new(true, true);
    app.screen.recording_begins();
    app.switches(english_state());
    app.free();
    assert_eq!(app.screen.says(), None);
    app.overlay_hidden();
    assert_eq!(app.screen.says(), Some(named("English")));
}

#[test]
fn what_is_said_late_is_what_applies_by_then() {
    let app = App::new(true, true);
    app.screen.recording_begins();
    app.switches(english_state());
    app.switches(in_circle("default", 8, Some("Letters")));
    app.overlay_hidden();
    assert_eq!(app.screen.says(), Some(named("Letters")));
    assert_eq!(app.screen.shown.get(), 1);
}

#[test]
fn another_profiles_workflow_shows_the_state_it_is_in() {
    let app = App::new(true, false);
    app.switches(english_state());
    let mail = in_circle("mail", 3, Some("Letters"));
    for _ in 0..3 {
        app.goes_to(mail.clone(), CircleChange::Switched);
        assert_eq!(
            app.tray().map(|tray| tray.line),
            Some("State: Letters".into())
        );
        app.time_passes();
        assert_eq!(app.screen.says(), Some(named("Letters")));
        app.goes_to(english_state(), CircleChange::Switched);
        assert_eq!(
            app.tray().map(|tray| tray.line),
            Some("State: English".into())
        );
        app.time_passes();
        assert_eq!(app.screen.says(), Some(named("English")));
    }
    assert_eq!(app.screen.notified.borrow().len(), 0);
    // One at rest says nothing, and one a key holds neither.
    for passes in [false, true] {
        app.switches(english_state());
        let now = match passes {
            true => mail.clone(),
            false => WorkflowCircleNow::at_rest("mail"),
        };
        app.stands(now, passes, None);
        assert_eq!(app.screen.says(), None, "held: {passes}");
    }
    app.switches(WorkflowCircleNow::at_rest("mail"));
    assert_eq!(app.screen.says(), Some(CircleSign::Rest), "the key went up");
}

#[test]
fn a_profile_that_comes_to_the_front_during_a_dictation_says_its_state_after_it() {
    let app = App::new(true, true);
    app.screen.recording_begins();
    app.switches(in_circle("mail", 3, Some("Letters")));
    assert_eq!(app.screen.says(), None);
    app.overlay_hidden();
    assert_eq!(app.screen.says(), Some(named("Letters")));
}

#[test]
fn with_the_overlay_off_another_profiles_state_is_not_notified() {
    let app = App::new(false, false);
    app.switches(in_circle("mail", 3, Some("Letters")));
    assert_eq!(app.screen.says(), None);
    assert!(app.screen.notified.borrow().is_empty());
}

#[test]
fn a_name_that_no_longer_applies_leaves_the_overlay() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.goes_to(WorkflowCircleNow::at_rest("mail"), CircleChange::Switched);
    assert_eq!(app.screen.says(), None);
    // Nor is one that was to be said still said.
    app.goes_to(at_rest(), CircleChange::Workflow);
    app.screen.recording_begins();
    app.switches(english_state());
    app.goes_to(WorkflowCircleNow::at_rest("mail"), CircleChange::Switched);
    app.overlay_hidden();
    assert_eq!(app.screen.says(), None);
}

#[test]
fn the_way_back_from_the_menu_is_said_too() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.goes_to(at_rest(), CircleChange::ToRest);
    assert_eq!(app.screen.says(), Some(CircleSign::Rest));
    assert_eq!(app.tray(), None);
}

#[test]
fn a_start_at_rest_says_nothing() {
    let app = App::starting(true, false);
    app.goes_to(at_rest(), CircleChange::Switched);
    assert_eq!(app.screen.says(), None);
    assert_eq!(app.tray(), None);
    let off = App::starting(false, false);
    off.goes_to(at_rest(), CircleChange::Switched);
    assert!(off.screen.notified.borrow().is_empty());
}

#[test]
fn the_overlay_off_stays_off_and_only_without_a_tray_a_notification_comes() {
    let with_tray = App::new(false, true);
    with_tray.switches(english_state());
    assert_eq!(with_tray.screen.says(), None);
    assert!(with_tray.screen.notified.borrow().is_empty());
    assert!(with_tray.tray().is_some());

    let neither = App::new(false, false);
    neither.switches(english_state());
    neither.switches(at_rest());
    assert_eq!(
        *neither.screen.notified.borrow(),
        [named("English"), CircleSign::Rest]
    );

    let overlay_only = App::new(true, false);
    overlay_only.switches(english_state());
    assert_eq!(overlay_only.screen.says(), Some(named("English")));
    assert!(overlay_only.screen.notified.borrow().is_empty());
}

#[test]
fn a_circle_without_a_name_has_the_pictures_number() {
    let numbers = CircleNumbers::default();
    let unnamed = in_circle("default", 14, None);
    assert_eq!(CircleSign::of(&unnamed, &numbers), CircleSign::Unnumbered);
    let two = vec![CircleNumber {
        circle: 14,
        number: 2,
    }];
    assert!(numbers.tell("default", two.clone()));
    assert!(!numbers.tell("default", two), "nothing new");
    let sign = CircleSign::of(&unnamed, &numbers);
    assert_eq!(sign, CircleSign::Numbered { number: 2 });
    assert_eq!(tray_of(&sign, KeyPlatform::Macos).line, "State 2");
    // Another layer's circle of that number is another circle.
    assert_eq!(
        CircleSign::of(&in_circle("mail", 14, None), &numbers),
        CircleSign::Unnumbered
    );
    // A name of blanks is none.
    assert_eq!(
        CircleSign::of(&in_circle("default", 14, Some(" \n ")), &numbers),
        CircleSign::Numbered { number: 2 }
    );
    assert_eq!(
        CircleSign::of(&in_circle("default", 0, Some("x")), &numbers),
        CircleSign::Rest
    );
}

#[test]
fn a_long_name_is_cut_beside_the_icon_and_whole_in_the_menu() {
    let long = "Englisch für die Kundschaft in Übersee";
    let tray = tray_of(&named(long), KeyPlatform::Linux);
    assert_eq!(tray.line, format!("State: {long}"));
    let title = tray.title.expect("a title");
    assert_eq!(title, "Englisch für di…");
    assert_eq!(title.chars().count(), BESIDE_ICON_CHARS);
    // One that just fits stays, and no blank stands before the "…".
    let fits = "a".repeat(BESIDE_ICON_CHARS);
    let title = |name: &str| tray_of(&named(name), KeyPlatform::Macos).title;
    assert_eq!(title(&fits), Some(fits.clone()));
    assert_eq!(
        title("Englisch, sehr schnell"),
        Some("Englisch, sehr…".into())
    );
}

#[test]
fn beside_the_icon_on_macos_and_linux_in_the_tooltip_on_windows() {
    for platform in SYSTEMS {
        let tray = tray_of(&named("English"), platform);
        let (title, tooltip) = match platform {
            KeyPlatform::Windows => (None, Some("State: English".to_string())),
            _ => (Some("English".to_string()), None),
        };
        assert_eq!((tray.title, tray.tooltip), (title, tooltip), "{platform:?}");
        assert!(tray_circle(&CircleSign::Rest, platform, &english()).is_none());
    }
}

#[test]
fn the_pieces_numbers_stand_after_the_state() {
    let tray = tray_of(&named("English"), KeyPlatform::Macos);
    assert_eq!(beside_icon(None, None), None);
    assert_eq!(beside_icon(None, Some("2 · 3")).as_deref(), Some("2 · 3"));
    assert_eq!(beside_icon(Some(&tray), None).as_deref(), Some("English"));
    // The name is set apart, so one written from right to left doesn't turn
    // the numbers after it round.
    assert_eq!(
        beside_icon(Some(&tray), Some("2 · 3")).as_deref(),
        Some("\u{2068}English\u{2069}  2 · 3")
    );
}

#[test]
fn every_language_has_the_texts_with_their_placeholders() {
    for (locale, strings) in crate::tray_i18n::TRANSLATIONS.iter() {
        assert!(named("Äö").sentence(strings).contains("Äö"), "{locale}");
        let numbered = CircleSign::Numbered { number: 42 };
        assert!(numbered.name(strings).contains("42"), "{locale}");
        for text in [
            CircleSign::Rest.name(strings),
            CircleSign::Unnumbered.name(strings),
            strings.circle_to_rest.clone(),
        ] {
            assert!(!text.is_empty() && !text.contains("{{"), "{locale}: {text}");
        }
    }
}

#[test]
fn a_number_that_comes_later_takes_the_place_of_the_one_shown() {
    let app = App::new(true, true);
    app.switches(in_circle("default", 14, None));
    assert_eq!(app.screen.says(), Some(CircleSign::Unnumbered));
    app.picture_says("default", 14, 2);
    assert_eq!(app.screen.says(), Some(CircleSign::Numbered { number: 2 }));
    // Another circle was put in before it.
    app.picture_says("default", 14, 3);
    assert_eq!(app.screen.says(), Some(CircleSign::Numbered { number: 3 }));
    assert_eq!(app.screen.shown.get(), 1, "it doesn't come up again for it");
}

#[test]
fn a_number_that_comes_later_brings_nothing_onto_the_overlay() {
    let app = App::new(true, true);
    app.switches(in_circle("default", 14, None));
    app.screen.recording_begins();
    app.picture_says("default", 14, 2);
    assert_eq!(app.screen.says(), None, "the recording has it");
    // Nor over a name, or the word that rest applies again.
    for (now, says) in [
        (english_state(), named("English")),
        (at_rest(), CircleSign::Rest),
    ] {
        let app = App::new(true, true);
        app.switches(english_state());
        app.switches(now);
        app.picture_says("default", 14, 5);
        app.picture_says("mail", 7, 6);
        assert_eq!(app.screen.says(), Some(says));
    }
}
