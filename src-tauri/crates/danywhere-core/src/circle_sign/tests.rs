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
    tray_circle(sign, false, platform, &english()).expect("the tray has it")
}

/// What a person sees and hears: the overlay's text, and the notifications.
/// Whoever has the overlay is `taken_by`.
struct Screen {
    on: bool,
    tray: bool,
    taken: Cell<bool>,
    overlay: RefCell<Option<CircleSign>>,
    /// How often the overlay came up with a state.
    shown: Cell<usize>,
    notified: RefCell<Vec<CircleSign>>,
}

impl Screen {
    fn new(on: bool, tray: bool) -> Self {
        Self {
            on,
            tray,
            taken: Cell::new(false),
            overlay: RefCell::default(),
            shown: Cell::new(0),
            notified: RefCell::default(),
        }
    }

    fn says(&self) -> Option<CircleSign> {
        self.overlay.borrow().clone()
    }

    /// A recording begins: its own overlay takes the place of the text.
    fn recording_begins(&self) {
        self.taken.set(true);
        self.overlay.replace(None);
    }
}

impl CircleSurface for Screen {
    fn overlay_shows(&self) -> bool {
        self.on
    }
    fn overlay_taken(&self) -> bool {
        self.taken.get()
    }
    fn say_on_overlay(&self, sign: &CircleSign) {
        assert!(self.on, "the overlay is off");
        assert!(!self.taken.get(), "over a dictation's overlay");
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
        self.overlay.replace(None);
    }
    fn notify_without_tray(&self, sign: &CircleSign) {
        if !self.tray {
            self.notified.borrow_mut().push(sign.clone());
        }
    }
}

/// The app between the coordinator and the screen: the circle told last,
/// as `app_ports::workflow_circle` keeps it.
struct App {
    screen: Screen,
    teller: CircleTeller,
    numbers: CircleNumbers,
    told: RefCell<Option<WorkflowCircleNow>>,
}

impl App {
    /// Started, with the default's workflow at rest told, as the first pass
    /// of the shortcuts does.
    fn new(on: bool, tray: bool) -> Self {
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
            .map_or(CircleSign::Rest, |now| CircleSign::of(now, &self.numbers))
    }

    fn goes_to(&self, now: WorkflowCircleNow, why: CircleChange) {
        let before = self.told.replace(Some(now.clone()));
        if let Some(why) = CircleChange::between(before.as_ref(), &now, Some(why)) {
            self.teller.changed(&self.screen, &self.now(), why);
        }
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

    fn overlay_hidden(&self) {
        self.screen.taken.set(false);
        self.teller.overlay_free(&self.screen, &self.now());
    }

    fn tray(&self) -> Option<TrayCircle> {
        tray_circle(&self.now(), false, KeyPlatform::Macos, &english())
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
fn a_recording_begun_meanwhile_keeps_the_overlay_and_nothing_comes_back() {
    let app = App::new(true, true);
    app.switches(english_state());
    app.screen.recording_begins();
    // It ends where it came from, so nothing changed.
    app.goes_to(english_state(), CircleChange::Dictation);
    app.overlay_hidden();
    assert_eq!(app.screen.says(), None);
    assert_eq!(app.screen.shown.get(), 1);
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
    // Said once only.
    app.screen.overlay.replace(None);
    app.overlay_hidden();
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
    app.teller.overlay_free(&app.screen, &app.now());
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
fn another_profiles_workflow_shows_in_the_tray_and_never_on_the_overlay() {
    let app = App::new(true, false);
    app.switches(english_state());
    let mail = in_circle("mail", 3, Some("Letters"));
    app.screen.overlay.replace(None);
    for _ in 0..3 {
        app.goes_to(mail.clone(), CircleChange::Switched);
        assert_eq!(
            app.tray().map(|tray| tray.line),
            Some("State: Letters".into())
        );
        assert_eq!(app.screen.says(), None);
        app.goes_to(english_state(), CircleChange::Switched);
        assert_eq!(
            app.tray().map(|tray| tray.line),
            Some("State: English".into())
        );
        assert_eq!(app.screen.says(), None);
    }
    assert_eq!(app.screen.shown.get(), 1);
    assert_eq!(app.screen.notified.borrow().len(), 0);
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
        assert!(tray_circle(&CircleSign::Rest, false, platform, &english()).is_none());
    }
}

#[test]
fn while_a_recording_runs_the_way_back_cannot_be_chosen() {
    let of = |recording| {
        tray_circle(&named("English"), recording, KeyPlatform::Macos, &english())
            .map(|tray| tray.can_leave)
    };
    assert_eq!(of(true), Some(false));
    assert_eq!(of(false), Some(true));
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
