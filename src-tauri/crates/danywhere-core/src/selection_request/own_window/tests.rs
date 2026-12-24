use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use super::*;
use crate::own_app::testing::{FixedOwnApp, ID};

/// DanyWhere's windows, with what they were asked.
struct Fake {
    front: RefCell<Option<&'static str>>,
    says: Option<WindowSelection>,
    title: Option<&'static str>,
    /// Which window is in front once the asked one has answered.
    front_after: Option<Option<&'static str>>,
    asked: Cell<usize>,
}

impl Fake {
    fn saying(says: WindowSelection) -> Self {
        Self {
            front: RefCell::new(Some("settings")),
            says: Some(says),
            title: Some("Trip (2026)"),
            front_after: None,
            asked: Cell::new(0),
        }
    }

    fn selecting(text: &str) -> Self {
        Self::saying(WindowSelection::Selected { text: text.into() })
    }
}

impl OwnWindows for Fake {
    fn in_front(&self) -> Option<String> {
        self.front.borrow().map(str::to_string)
    }

    fn selection(&self, window: &str) -> Option<WindowSelection> {
        assert_eq!(Some(window.to_string()), self.in_front());
        self.asked.set(self.asked.get() + 1);
        if let Some(after) = self.front_after {
            *self.front.borrow_mut() = after;
        }
        self.says.clone()
    }

    fn title(&self, _: &str) -> Option<String> {
        self.title.map(str::to_string)
    }
}

/// The system's reader, with how often it was asked and told of a piece.
struct System {
    answer: SelectionAnswer,
    old: bool,
    read: Mutex<usize>,
    taken: Mutex<usize>,
}

impl System {
    fn answering(answer: SelectionAnswer) -> Self {
        Self {
            answer,
            old: false,
            read: Mutex::new(0),
            taken: Mutex::new(0),
        }
    }

    /// macOS and Windows with DanyWhere in front.
    fn refusing() -> Self {
        Self::answering(none(NoSelection::OwnApp))
    }

    /// Linux, whose primary selection comes to `answer`.
    fn primary(answer: SelectionAnswer) -> Self {
        Self {
            old: true,
            ..Self::answering(answer)
        }
    }

    fn reads(&self) -> usize {
        *self.read.lock().unwrap()
    }
}

impl SelectionOnRequest for System {
    fn read_now(&self, _: &[String], _: bool, _: &dyn Fn()) -> SelectionAnswer {
        *self.read.lock().unwrap() += 1;
        self.answer.clone()
    }

    fn keeps_old_selections(&self) -> bool {
        self.old
    }

    fn piece_taken(&self) {
        *self.taken.lock().unwrap() += 1;
    }
}

fn none(reason: NoSelection) -> SelectionAnswer {
    SelectionAnswer::None(reason)
}

fn terminal_text() -> SelectionAnswer {
    SelectionAnswer::Text(NewPiece {
        text: "from the terminal".into(),
        app_name: Some("kitty".into()),
        ..NewPiece::default()
    })
}

fn read_with(windows: &Fake, system: &System, excluded: &[&str], granted: bool) -> SelectionAnswer {
    let excluded: Vec<String> = excluded.iter().map(|app| app.to_string()).collect();
    read_now(
        &FixedOwnApp::in_front("Trip (2026)"),
        windows,
        windows.in_front().as_deref(),
        system,
        &excluded,
        granted,
        &|| {},
    )
}

fn read(windows: &Fake, system: &System) -> SelectionAnswer {
    read_with(windows, system, &[], true)
}

#[test]
fn the_text_selected_in_a_field_of_ours_is_taken_whole_with_app_and_title() {
    let text = "  Lindenweg 4,\nstimmt die noch?  ";
    for system in [
        System::refusing(),
        System::primary(none(NoSelection::OwnApp)),
    ] {
        assert_eq!(
            read(&Fake::selecting(text), &system),
            SelectionAnswer::Text(NewPiece {
                text: text.into(),
                app_name: Some("DanyWhere".into()),
                app_id: Some(ID.into()),
                window_title: Some("Trip (2026)".into()),
            })
        );
        assert_eq!(system.reads(), 0, "the system isn't asked for it");
    }
}

#[test]
fn a_title_that_only_names_the_app_or_does_not_come_is_none() {
    for title in [Some("DanyWhere"), None] {
        let windows = Fake {
            title,
            ..Fake::selecting("words")
        };
        let SelectionAnswer::Text(piece) = read(&windows, &System::refusing()) else {
            panic!("a text");
        };
        assert_eq!(piece.window_title, None);
    }
}

#[test]
fn our_own_window_needs_no_accessibility() {
    let system = System::answering(none(NoSelection::NoAccessibility));
    assert!(matches!(
        read_with(&Fake::selecting("words"), &system, &[], false),
        SelectionAnswer::Text(_)
    ));
}

#[test]
fn a_field_for_a_key_gives_nothing_and_nothing_else_is_asked_for() {
    // Linux too: another application's selection doesn't stand in for it.
    for system in [System::refusing(), System::primary(terminal_text())] {
        assert_eq!(
            read(&Fake::saying(WindowSelection::Secret), &system),
            none(NoSelection::SecretField)
        );
        assert_eq!(system.reads(), 0);
    }
}

#[test]
fn nothing_selected_no_field_and_no_answer_each_say_so() {
    for (says, reason) in [
        (Some(WindowSelection::Nothing), NoSelection::NothingSelected),
        (
            Some(WindowSelection::Selected { text: " \n".into() }),
            NoSelection::NothingSelected,
        ),
        (Some(WindowSelection::NoField), NoSelection::OwnApp),
        (None, NoSelection::NotGivenAway),
    ] {
        for system in [
            System::answering(terminal_text()),
            System::primary(none(NoSelection::OwnApp)),
            System::primary(none(NoSelection::NothingSelected)),
        ] {
            let windows = Fake {
                says: says.clone(),
                ..Fake::saying(WindowSelection::Nothing)
            };
            assert_eq!(read(&windows, &system), none(reason), "{says:?}");
        }
    }
}

// Linux: what was highlighted in another application stays there after a
// click into DanyWhere's window, and is taken as before.
#[test]
fn a_primary_selection_of_another_application_is_still_taken() {
    for says in [
        Some(WindowSelection::Nothing),
        Some(WindowSelection::NoField),
        None,
    ] {
        let windows = Fake {
            says,
            ..Fake::saying(WindowSelection::Nothing)
        };
        assert_eq!(
            read(&windows, &System::primary(terminal_text())),
            terminal_text()
        );
        // A password a password manager marked keeps its own reason.
        assert_eq!(
            read(&windows, &System::primary(none(NoSelection::MarkedSecret))),
            none(NoSelection::MarkedSecret)
        );
    }
}

#[test]
fn another_application_in_front_is_read_as_ever() {
    let windows = Fake {
        front: RefCell::new(None),
        ..Fake::selecting("in a window behind")
    };
    let system = System::answering(terminal_text());
    assert_eq!(read(&windows, &system), terminal_text());
    assert_eq!((windows.asked.get(), system.reads()), (0, 1));
}

#[test]
fn an_excluded_danywhere_is_not_asked() {
    for excluded in ["DanyWhere", ID] {
        let windows = Fake::selecting("words");
        assert_eq!(
            read_with(&windows, &System::refusing(), &[excluded], true),
            none(NoSelection::ExcludedApp)
        );
        assert_eq!(windows.asked.get(), 0);
    }
}

#[test]
fn a_window_left_while_it_answers_gives_nothing() {
    for after in [None, Some("main")] {
        let windows = Fake {
            front_after: Some(after),
            ..Fake::selecting("words")
        };
        assert_eq!(
            read(&windows, &System::refusing()),
            none(NoSelection::AppChanged)
        );
    }
}

// A press that waited for the read before it: the person has gone to another
// window since, into one of DanyWhere's or out of it.
#[test]
fn a_window_in_front_only_since_the_press_gives_nothing() {
    for (pressed_in, now) in [
        (None, Some("settings")),
        (Some("main"), Some("settings")),
        (Some("settings"), None),
    ] {
        let windows = Fake {
            front: RefCell::new(now),
            ..Fake::selecting("words")
        };
        let system = System::answering(terminal_text());
        let answer = read_now(
            &FixedOwnApp::in_front("Trip (2026)"),
            &windows,
            pressed_in,
            &system,
            &[],
            true,
            &|| {},
        );
        assert_eq!(
            answer,
            none(NoSelection::AppChanged),
            "{pressed_in:?} {now:?}"
        );
        assert_eq!((windows.asked.get(), system.reads()), (0, 0));
    }
}

/// DanyWhere while the input method's activation round may hold the front:
/// a window of its own has the focus, but nobody went there.
struct Round {
    /// How often it is asked before the round begins.
    begins_after: usize,
    asked: AtomicUsize,
}

impl OwnApp for Round {
    fn id(&self) -> String {
        ID.into()
    }

    fn name(&self) -> String {
        "DanyWhere".into()
    }

    fn in_front(&self) -> bool {
        self.asked.fetch_add(1, Ordering::SeqCst) < self.begins_after
    }

    fn window_title(&self) -> Option<String> {
        None
    }
}

#[test]
fn a_window_that_got_the_focus_without_the_person_is_not_asked() {
    let round = Round {
        begins_after: 0,
        asked: AtomicUsize::new(0),
    };
    let windows = Fake::selecting("in a window behind");
    let system = System::answering(terminal_text());
    let answer = read_now(&round, &windows, None, &system, &[], true, &|| {});
    assert_eq!(answer, terminal_text());
    assert_eq!((windows.asked.get(), system.reads()), (0, 1));

    // It begins while the window answers.
    let round = Round {
        begins_after: 1,
        asked: AtomicUsize::new(0),
    };
    let answer = read_now(
        &round,
        &windows,
        Some("settings"),
        &system,
        &[],
        true,
        &|| {},
    );
    assert_eq!(answer, none(NoSelection::AppChanged));
}

#[test]
fn the_system_hears_of_a_piece_taken_from_our_window_only() {
    let system = System::refusing();
    read(&Fake::selecting("words"), &system);
    assert_eq!(*system.taken.lock().unwrap(), 1);
    for says in [
        WindowSelection::Nothing,
        WindowSelection::Secret,
        WindowSelection::NoField,
    ] {
        read(&Fake::saying(says), &system);
    }
    assert_eq!(*system.taken.lock().unwrap(), 1);
}

const LONG: Duration = Duration::from_secs(20);

#[test]
fn the_window_answers_while_the_request_waits() {
    let asked = Arc::new(AskedSelections::default());
    let window = asked.clone();
    let text = "words".to_string();
    let says = WindowSelection::Selected { text };
    let expected = says.clone();
    let got = asked.ask(
        move |number| {
            // The window's own thread, as its command runs.
            std::thread::spawn(move || window.answer(number, says));
            Ok(())
        },
        LONG,
    );
    assert_eq!(got, Some(expected));
}

// An answer that comes before the wait begins, on the asking thread: nothing
// is locked while the window is told.
#[test]
fn an_answer_within_the_telling_counts() {
    let asked = AskedSelections::default();
    let got = asked.ask(
        |number| {
            asked.answer(number, WindowSelection::Nothing);
            Ok(())
        },
        LONG,
    );
    assert_eq!(got, Some(WindowSelection::Nothing));
}

#[test]
fn a_window_that_never_answers_costs_the_limit_and_its_late_answer_counts_for_none() {
    let asked = AskedSelections::default();
    let first = Cell::new(0);
    let began = Instant::now();
    let limit = Duration::from_millis(50);
    let tell = |number| {
        first.set(number);
        Ok(())
    };
    assert_eq!(asked.ask(tell, limit), None);
    assert!(began.elapsed() >= limit);
    let got = asked.ask(
        |number| {
            assert_ne!(number, first.get());
            asked.answer(first.get(), WindowSelection::Secret);
            asked.answer(number, WindowSelection::Nothing);
            Ok(())
        },
        LONG,
    );
    assert_eq!(got, Some(WindowSelection::Nothing));
}

#[test]
fn a_window_that_cannot_be_told_is_not_waited_for() {
    let asked = AskedSelections::default();
    let began = Instant::now();
    assert_eq!(asked.ask(|_| Err("gone".into()), LONG), None);
    assert!(began.elapsed() < LONG);
}

#[test]
fn the_debug_output_holds_no_text() {
    let shown = format!(
        "{:?}",
        WindowSelection::Selected {
            text: "secret words".into()
        }
    );
    assert_eq!(shown, "Selected(12 chars)");
}
