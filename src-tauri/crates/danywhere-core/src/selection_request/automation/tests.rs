//! The rule with a made-up application: its elements, what each answers
//! and how that changes over the looks.

use super::*;
use std::cell::{Cell, RefCell};
use std::time::Duration;

/// Words that may stand in no `Debug` output.
const MARKER: &str = "wombatmarker";

/// One element: its parent, whether it is a password field, what its text
/// pattern and edit value answer, and its classes, name and own text.
#[derive(Clone)]
struct Node {
    parent: Option<usize>,
    password: bool,
    text: TextRead,
    edit: TextRead,
    class: Option<&'static str>,
    name: Option<&'static str>,
    holds: Option<&'static str>,
}

impl Node {
    fn answering(text: TextRead) -> Self {
        Self {
            parent: None,
            password: false,
            text,
            edit: TextRead::NoAnswer,
            class: None,
            name: None,
            holds: None,
        }
    }

    fn silent() -> Self {
        Self::answering(TextRead::NoAnswer)
    }

    fn under(mut self, parent: usize) -> Self {
        self.parent = Some(parent);
        self
    }

    /// With the classes `class`, the name `name` and the text `holds`.
    fn a(mut self, class: &'static str, name: &'static str, holds: &'static str) -> Self {
        self.class = Some(class);
        self.name = Some(name);
        self.holds = Some(holds);
        self
    }
}

/// What the application shows at one look: its elements and which one
/// has the focus.
#[derive(Clone)]
struct Look {
    nodes: Vec<Node>,
    focused: Option<usize>,
}

impl Look {
    fn one(node: Node) -> Self {
        Self {
            nodes: vec![node],
            focused: Some(0),
        }
    }

    fn none() -> Self {
        Self {
            nodes: Vec::new(),
            focused: None,
        }
    }
}

/// A made-up session: the window in front, the looks in turn (the last
/// stays), the clipboard; counts the looks, the pauses and the
/// clipboard's asks.
struct App {
    front: RefCell<Option<FrontWindow>>,
    looks: Vec<Look>,
    /// After this many pauses another window comes to the front.
    changes_after: Option<u32>,
    clipboard: ClipboardSince,
    /// Who put it there.
    owner: ClipboardOwner,
    clipboard_asked: Cell<u32>,
    focus_asked: Cell<usize>,
    paused: Cell<Duration>,
    pauses: Cell<u32>,
    /// The clock: the pauses and the looks' own time.
    clock: Cell<Duration>,
    /// How long each look at the focused element takes.
    look_takes: Duration,
    /// At this look (counted from 1) this window comes to the front right
    /// after the focused element was asked.
    changes_at_look: Option<(usize, FrontWindow)>,
}

impl App {
    fn new(looks: Vec<Look>) -> Self {
        Self {
            front: RefCell::new(Some(window())),
            looks,
            changes_after: None,
            clipboard: ClipboardSince::Unknown,
            owner: ClipboardOwner::Program {
                app_id: "notepad.exe".into(),
                app_name: "notepad".into(),
                own: false,
                frame: None,
            },
            clipboard_asked: Cell::new(0),
            focus_asked: Cell::new(0),
            paused: Cell::new(Duration::ZERO),
            pauses: Cell::new(0),
            clock: Cell::new(Duration::ZERO),
            look_takes: Duration::ZERO,
            changes_at_look: None,
        }
    }

    fn showing(look: Look) -> Self {
        Self::new(vec![look])
    }

    fn with_clipboard(mut self, clipboard: ClipboardSince) -> Self {
        self.clipboard = clipboard;
        self
    }

    fn with_owner(mut self, owner: ClipboardOwner) -> Self {
        self.owner = owner;
        self
    }

    fn with_front(self, front: Option<FrontWindow>) -> Self {
        *self.front.borrow_mut() = front;
        self
    }

    /// The look in turn: the focus asks count the looks.
    fn look(&self) -> &Look {
        let at = self.focus_asked.get().saturating_sub(1);
        &self.looks[at.min(self.looks.len() - 1)]
    }

    fn ask(&self, read: impl FnOnce() -> SelectionAnswer) -> SelectionAnswer {
        read()
    }
}

/// An element id within the look it was asked in.
#[derive(Clone, Copy)]
struct Element(usize);

impl AutomationPort for App {
    type Element = Element;

    fn front(&self) -> Option<FrontWindow> {
        self.front.borrow().clone()
    }

    fn focused(&self, checked: &FrontWindow) -> Option<Element> {
        self.focus_asked.set(self.focus_asked.get() + 1);
        self.clock.set(self.clock.get() + self.look_takes);
        let front = self.front.borrow().clone()?;
        if let Some((at, comes)) = &self.changes_at_look {
            if *at == self.focus_asked.get() {
                *self.front.borrow_mut() = Some(comes.clone());
            }
        }
        // The focus lies in the window in front, which has to be the one
        // checked.
        if front.pid != checked.pid || front.window != checked.window {
            return None;
        }
        self.look().focused.map(Element)
    }

    fn parent(&self, element: &Element) -> Option<Element> {
        self.look().nodes[element.0].parent.map(Element)
    }

    fn is_password(&self, element: &Element) -> bool {
        self.look().nodes[element.0].password
    }

    fn text_selection(&self, element: &Element) -> TextRead {
        self.look().nodes[element.0].text.clone()
    }

    fn edit_selection(&self, element: &Element) -> TextRead {
        self.look().nodes[element.0].edit.clone()
    }

    fn class_name(&self, element: &Element) -> Option<String> {
        self.look().nodes[element.0].class.map(str::to_string)
    }

    fn name(&self, element: &Element) -> Option<String> {
        self.look().nodes[element.0].name.map(str::to_string)
    }

    fn own_text(&self, element: &Element, most: usize) -> Option<String> {
        let holds = self.look().nodes[element.0].holds?;
        Some(holds.chars().take(most).collect())
    }

    fn clipboard_since_last_piece(&self) -> Clipboard {
        self.clipboard_asked.set(self.clipboard_asked.get() + 1);
        Clipboard {
            since: self.clipboard.clone(),
            owner: self.owner.clone(),
        }
    }

    fn pause(&self, duration: Duration) {
        self.paused.set(self.paused.get() + duration);
        self.clock.set(self.clock.get() + duration);
        self.pauses.set(self.pauses.get() + 1);
        if self.changes_after == Some(self.pauses.get()) {
            *self.front.borrow_mut() = Some(other_window());
        }
    }

    fn now(&self) -> Duration {
        self.clock.get()
    }
}

fn other_window() -> FrontWindow {
    FrontWindow {
        pid: 99,
        window: 0x99,
        app_id: "explorer.exe".into(),
        app_name: "explorer".into(),
        ..FrontWindow::default()
    }
}

fn window() -> FrontWindow {
    FrontWindow {
        pid: 42,
        window: 0x42,
        app_id: "WINWORD.EXE".into(),
        app_name: "WINWORD".into(),
        window_title: Some("Report - Word".into()),
        own: false,
        out_of_reach: false,
        frame: None,
    }
}

fn selected(text: &str) -> TextRead {
    TextRead::Selected(text.to_string())
}

/// What a request with `app` answers, with nothing excluded and nothing
/// known; whether it said that it waits.
fn read(app: &App) -> (SelectionAnswer, bool) {
    read_with(app, &[], &Mutex::new(AskedApps::new()))
}

fn read_with(app: &App, excluded: &[String], asked: &Mutex<AskedApps>) -> (SelectionAnswer, bool) {
    let said = Cell::new(0);
    let answer = app.ask(|| answer(app, excluded, asked, &|| said.set(said.get() + 1)));
    assert!(said.get() <= 1, "said {} times that it waits", said.get());
    (answer, said.get() == 1)
}

fn text_of(answer: &SelectionAnswer) -> Option<(&str, bool)> {
    match answer {
        SelectionAnswer::Text(piece) => Some((&piece.text, false)),
        SelectionAnswer::FromClipboard(piece) => Some((&piece.text, true)),
        SelectionAnswer::None(_) => None,
    }
}

fn reason(answer: &SelectionAnswer) -> Option<NoSelection> {
    match answer {
        SelectionAnswer::None(reason) => Some(*reason),
        _ => None,
    }
}

// --- What is read ------------------------------------------------------------

#[test]
fn the_focused_elements_text_pattern_gives_the_selection_with_the_application() {
    let app = App::showing(Look::one(Node::answering(selected(" two\nlines "))));
    let (answer, said) = read(&app);
    let SelectionAnswer::Text(piece) = answer else {
        panic!("{answer:?}");
    };
    assert_eq!(piece.text, " two\nlines ", "whole and exactly");
    assert_eq!(piece.app_name.as_deref(), Some("WINWORD"));
    assert_eq!(piece.app_id.as_deref(), Some("WINWORD.EXE"));
    assert_eq!(piece.window_title.as_deref(), Some("Report - Word"));
    assert!(!said);
    assert_eq!(app.pauses.get(), 0, "an answer at once is no wait");
    assert_eq!(
        app.clipboard_asked.get(),
        0,
        "nothing on the clipboard is asked"
    );
}

#[test]
fn a_simple_edit_field_without_a_text_pattern_gives_its_selected_value() {
    let mut field = Node::silent();
    field.edit = selected("value part");
    let (answer, _) = read(&App::showing(Look::one(field)));
    assert_eq!(text_of(&answer), Some(("value part", false)));
}

#[test]
fn where_the_focused_element_has_no_pattern_its_parents_are_asked() {
    // A browser's focused link inside its document, two levels up.
    let look = Look {
        nodes: vec![
            Node::answering(selected("from the document")),
            Node::silent().under(0),
            Node::silent().under(1),
        ],
        focused: Some(2),
    };
    let (answer, _) = read(&App::showing(look));
    assert_eq!(text_of(&answer), Some(("from the document", false)));
}

#[test]
fn parents_above_the_limit_are_not_asked() {
    let mut nodes = vec![Node::answering(selected("far up"))];
    for i in 0..=PARENTS {
        nodes.push(Node::silent().under(i));
    }
    let focused = Some(nodes.len() - 1);
    let app = App::showing(Look { nodes, focused });
    let (answer, _) = read(&app);
    assert_eq!(text_of(&answer), None, "{answer:?}");
}

#[test]
fn a_focused_element_that_answers_empty_is_believed_over_its_parents() {
    let look = Look {
        nodes: vec![
            Node::answering(selected("the page's old selection")),
            Node::answering(TextRead::Empty).under(0),
        ],
        focused: Some(1),
    };
    let app = App::showing(look).with_clipboard(ClipboardSince::Others("copied".into()));
    let (answer, _) = read(&app);
    assert_eq!(reason(&answer), Some(NoSelection::NothingSelected));
    assert_eq!(app.clipboard_asked.get(), 0, "an answer is no silence");
}

#[test]
fn a_selection_of_white_space_only_is_nothing_selected() {
    let app = App::showing(Look::one(Node::answering(selected(" \n\t"))));
    let (answer, _) = read(&app);
    assert_eq!(reason(&answer), Some(NoSelection::NothingSelected));
}

// --- The checks ---------------------------------------------------------------

#[test]
fn a_password_field_is_never_read_and_not_its_parents_either() {
    let mut field = Node::answering(selected("hunter2"));
    field.password = true;
    field.edit = selected("hunter2");
    let look = Look {
        nodes: vec![Node::answering(selected("the form")), field.under(0)],
        focused: Some(1),
    };
    let app = App::showing(look).with_clipboard(ClipboardSince::Others("copied".into()));
    let (answer, _) = read(&app);
    assert_eq!(reason(&answer), Some(NoSelection::SecretField));
    assert_eq!(app.clipboard_asked.get(), 0);
}

#[test]
fn a_password_field_that_takes_the_focus_during_a_wait_ends_it() {
    let mut field = Node::answering(selected("hunter2"));
    field.password = true;
    let app = App::new(vec![
        Look::one(Node::answering(TextRead::Empty)),
        Look::one(field),
    ]);
    let (answer, _) = read(&app);
    assert_eq!(reason(&answer), Some(NoSelection::SecretField));
}

#[test]
fn danywhere_itself_an_excluded_application_and_no_window_are_not_read() {
    let own =
        App::showing(Look::one(Node::answering(selected("x")))).with_front(Some(FrontWindow {
            own: true,
            ..window()
        }));
    assert_eq!(reason(&read(&own).0), Some(NoSelection::OwnApp));

    let app = App::showing(Look::one(Node::answering(selected("x"))));
    let excluded = ["winword".to_string()];
    let (answer, _) = read_with(&app, &excluded, &Mutex::new(AskedApps::new()));
    assert_eq!(reason(&answer), Some(NoSelection::ExcludedApp));
    assert_eq!(app.focus_asked.get(), 0, "not even its element is asked");

    let none = App::showing(Look::none()).with_front(None);
    assert_eq!(reason(&read(&none).0), Some(NoSelection::NotGivenAway));
}

#[test]
fn a_uwp_app_is_excluded_by_its_own_name_or_by_its_frames() {
    let uwp = || {
        App::showing(Look::one(Node::answering(selected("x")))).with_front(Some(FrontWindow {
            app_id: "HxOutlook.exe".into(),
            app_name: "HxOutlook".into(),
            frame: Some("ApplicationFrameHost.exe".into()),
            ..window()
        }))
    };
    for excluded in [
        "HxOutlook",
        "hxoutlook.exe",
        "ApplicationFrameHost",
        "applicationframehost.exe",
    ] {
        let app = uwp();
        let (answer, _) = read_with(&app, &[excluded.to_string()], &Mutex::new(AskedApps::new()));
        assert_eq!(
            reason(&answer),
            Some(NoSelection::ExcludedApp),
            "{excluded}"
        );
        assert_eq!(app.focus_asked.get(), 0, "{excluded}: not asked");
    }
    let (answer, _) = read_with(
        &uwp(),
        &["notepad".to_string()],
        &Mutex::new(AskedApps::new()),
    );
    assert_eq!(text_of(&answer), Some(("x", false)));
}

#[test]
fn a_program_run_as_administrator_is_named_and_not_asked() {
    let app =
        App::showing(Look::one(Node::answering(selected("x")))).with_front(Some(FrontWindow {
            out_of_reach: true,
            ..window()
        }));
    let (answer, said) = read(&app);
    assert_eq!(reason(&answer), Some(NoSelection::RunsAsAdministrator));
    assert_eq!(app.focus_asked.get(), 0);
    assert!(!said);
}

#[test]
fn a_program_run_as_administrator_gives_a_text_copied_from_it() {
    let app = App::showing(Look::none())
        .with_front(Some(FrontWindow {
            out_of_reach: true,
            ..window()
        }))
        .with_clipboard(ClipboardSince::Others("copied there".into()));
    assert_eq!(text_of(&read(&app).0), Some(("copied there", true)));
}

// --- Time ---------------------------------------------------------------------

#[test]
fn a_browser_that_builds_its_tree_on_the_first_ask_is_waited_for_and_said() {
    // No pattern on the first looks, the selection on the fourth.
    let app = App::new(vec![
        Look::one(Node::silent()),
        Look::none(),
        Look::one(Node::silent()),
        Look::one(Node::answering(selected("built late"))),
    ]);
    let (answer, said) = read(&app);
    assert_eq!(text_of(&answer), Some(("built late", false)));
    assert!(said, "the overlay says that it reads");
    assert_eq!(app.pauses.get(), 3);
}

#[test]
fn the_wait_for_a_tree_ends_at_its_limit_and_is_shorter_after_one_that_gave_none() {
    let asked = Mutex::new(AskedApps::new());
    let app = App::showing(Look::one(Node::silent()));
    let (answer, said) = read_with(&app, &[], &asked);
    assert_eq!(reason(&answer), Some(NoSelection::CopyFirst));
    assert!(said);
    assert!(
        app.paused.get() <= patience::TREE_WAIT,
        "{:?}",
        app.paused.get()
    );
    assert!(
        app.paused.get() + patience::POLL > patience::TREE_WAIT,
        "{:?}",
        app.paused.get()
    );

    let again = App::showing(Look::one(Node::silent()));
    let (answer, said) = read_with(&again, &[], &asked);
    assert_eq!(reason(&answer), Some(NoSelection::CopyFirst));
    assert!(again.paused.get() <= patience::TREE_WAIT_AFTER_NONE);
    assert!(said, "a wait of a second is said too");
}

#[test]
fn an_empty_answer_is_asked_again_shorter_in_an_application_read_before() {
    let asked = Mutex::new(AskedApps::new());
    let first = App::new(vec![
        Look::one(Node::answering(TextRead::Empty)),
        Look::one(Node::answering(selected("came"))),
    ]);
    let (answer, said) = read_with(&first, &[], &asked);
    assert_eq!(text_of(&answer), Some(("came", false)));
    assert!(said, "a new application's second of waiting is said");

    let empty = App::showing(Look::one(Node::answering(TextRead::Empty)));
    let (answer, said) = read_with(&empty, &[], &asked);
    assert_eq!(reason(&answer), Some(NoSelection::NothingSelected));
    assert!(empty.paused.get() <= patience::EMPTY_AGAIN_KNOWN);
    assert!(empty.paused.get() > Duration::ZERO, "looked again");
    assert!(!said, "a short wait is not said");
}

#[test]
fn another_window_in_front_during_a_wait_ends_it_and_nothing_is_taken() {
    let mut app = App::new(vec![
        Look::one(Node::silent()),
        Look::one(Node::answering(selected("the other one's"))),
    ])
    .with_clipboard(ClipboardSince::Others("copied".into()));
    app.changes_after = Some(1);
    let (answer, _) = read(&app);
    assert_eq!(reason(&answer), Some(NoSelection::AppChanged));
    assert_eq!(app.clipboard_asked.get(), 0);
}

#[test]
fn every_wait_together_stays_within_the_read_limit() {
    // A tree that comes empty after a while, and stays empty.
    let mut looks = vec![Look::one(Node::silent()); 30];
    looks.push(Look::one(Node::answering(TextRead::Empty)));
    let app = App::new(looks);
    let (answer, _) = read(&app);
    assert_eq!(reason(&answer), Some(NoSelection::NothingSelected));
    assert!(
        app.paused.get() <= patience::READ_LIMIT,
        "{:?}",
        app.paused.get()
    );
}

// --- The clipboard as a way out -----------------------------------------------

#[test]
fn an_application_that_gives_nothing_takes_what_another_program_copied_saying_so() {
    let app = App::showing(Look::one(Node::silent()))
        .with_clipboard(ClipboardSince::Others("copied text".into()));
    let (answer, _) = read(&app);
    let SelectionAnswer::FromClipboard(piece) = &answer else {
        panic!("{answer:?}");
    };
    assert_eq!(piece.text, "copied text");
    assert_eq!(
        piece.app_name, None,
        "the clipboard doesn't say where it came from"
    );
    assert_eq!(piece.window_title, None);
    assert_eq!(app.clipboard_asked.get(), 1);
}

#[test]
fn without_another_programs_copy_it_asks_to_copy_first() {
    for clipboard in [
        ClipboardSince::Own,
        ClipboardSince::Unknown,
        ClipboardSince::Concealed,
        ClipboardSince::Others("  \n".into()),
    ] {
        let app = App::showing(Look::none()).with_clipboard(clipboard);
        assert_eq!(reason(&read(&app).0), Some(NoSelection::CopyFirst));
    }
}

#[test]
fn a_copy_of_danywhere_itself_or_of_an_excluded_application_is_not_taken() {
    let copied = || {
        App::showing(Look::one(Node::silent()))
            .with_clipboard(ClipboardSince::Others("copied".into()))
    };
    let own = copied().with_owner(ClipboardOwner::Program {
        app_id: "danywhere.exe".into(),
        app_name: "danywhere".into(),
        own: true,
        frame: None,
    });
    assert_eq!(reason(&read(&own).0), Some(NoSelection::CopyFirst));
    let keepass = || ClipboardOwner::Program {
        app_id: "KeePass.exe".into(),
        app_name: "KeePass".into(),
        own: false,
        frame: None,
    };
    let excluded = vec!["keepass.exe".to_string()];
    let asked = Mutex::new(AskedApps::new());
    let app = copied().with_owner(keepass());
    assert_eq!(
        reason(&read_with(&app, &excluded, &asked).0),
        Some(NoSelection::ExcludedApp)
    );
    // Excluded by its name too, as the window in front is.
    let by_name = vec!["KeePass".to_string()];
    let app = copied().with_owner(keepass());
    assert_eq!(
        reason(&read_with(&app, &by_name, &Mutex::new(AskedApps::new())).0),
        Some(NoSelection::ExcludedApp)
    );
    // Another program's, not excluded: taken.
    let app = copied().with_owner(keepass());
    let other = vec!["notepad.exe".to_string()];
    assert_eq!(
        text_of(&read_with(&app, &other, &Mutex::new(AskedApps::new())).0),
        Some(("copied", true))
    );
}

#[test]
fn a_copy_in_a_uwp_app_is_excluded_by_its_own_name_or_by_its_frames() {
    let copied = || {
        App::showing(Look::one(Node::silent()))
            .with_clipboard(ClipboardSince::Others("copied".into()))
            .with_owner(ClipboardOwner::Program {
                app_id: "HxOutlook.exe".into(),
                app_name: "HxOutlook".into(),
                own: false,
                frame: Some("ApplicationFrameHost.exe".into()),
            })
    };
    for excluded in [
        "HxOutlook",
        "hxoutlook.exe",
        "ApplicationFrameHost",
        "applicationframehost.exe",
    ] {
        let (answer, _) = read_with(
            &copied(),
            &[excluded.to_string()],
            &Mutex::new(AskedApps::new()),
        );
        assert_eq!(
            reason(&answer),
            Some(NoSelection::ExcludedApp),
            "{excluded}"
        );
    }
    let (answer, _) = read_with(
        &copied(),
        &["notepad".to_string()],
        &Mutex::new(AskedApps::new()),
    );
    assert_eq!(text_of(&answer), Some(("copied", true)));
}

#[test]
fn a_copy_whose_program_cant_be_told_is_taken_only_where_nothing_is_excluded() {
    let copied = || {
        App::showing(Look::one(Node::silent()))
            .with_clipboard(ClipboardSince::Others("copied".into()))
            .with_owner(ClipboardOwner::Unknown)
    };
    assert_eq!(text_of(&read(&copied()).0), Some(("copied", true)));
    let excluded = vec!["keepass.exe".to_string()];
    assert_eq!(
        reason(&read_with(&copied(), &excluded, &Mutex::new(AskedApps::new())).0),
        Some(NoSelection::CopyFirst)
    );
    // The same for a program run as administrator.
    let admin = copied().with_front(Some(FrontWindow {
        out_of_reach: true,
        ..window()
    }));
    assert_eq!(
        reason(&read_with(&admin, &excluded, &Mutex::new(AskedApps::new())).0),
        Some(NoSelection::RunsAsAdministrator)
    );
}

#[test]
fn a_window_that_comes_to_the_front_while_the_selection_is_read_gives_nothing() {
    let mut same_app = window();
    same_app.window = 0x43;
    // Another application, or another window of the same one, right
    // after the focus was asked: its text isn't the checked window's.
    for comes in [other_window(), same_app] {
        let mut app = App::showing(Look::one(Node::answering(selected("the other one's"))))
            .with_clipboard(ClipboardSince::Others("copied".into()));
        app.changes_at_look = Some((1, comes));
        assert_eq!(reason(&read(&app).0), Some(NoSelection::AppChanged));
        assert_eq!(app.clipboard_asked.get(), 0);
    }
}

#[test]
fn looks_that_take_their_time_count_and_the_clipboard_still_comes_in_time() {
    // An application that never gives a tree, each look 50 ms: the
    // request ends by the clock, within its limit, with the copy.
    let mut app = App::showing(Look::one(Node::silent()))
        .with_clipboard(ClipboardSince::Others("copied".into()));
    app.look_takes = Duration::from_millis(50);
    let (answer, _) = read(&app);
    assert_eq!(text_of(&answer), Some(("copied", true)));
    assert!(
        app.clock.get() <= patience::TREE_WAIT + patience::POLL,
        "{:?}",
        app.clock.get()
    );
    assert!(
        app.clock.get() < Duration::from_millis(super::super::ANSWER_LIMIT_MS),
        "{:?}",
        app.clock.get()
    );

    // A tree that comes empty late in its wait and stays empty, with slow
    // looks: all waits together within the read limit, by the clock.
    let mut looks = vec![Look::one(Node::silent()); 27];
    looks.push(Look::one(Node::answering(TextRead::Empty)));
    let mut app = App::new(looks);
    app.look_takes = Duration::from_millis(80);
    let (answer, _) = read(&app);
    assert_eq!(reason(&answer), Some(NoSelection::NothingSelected));
    assert!(
        app.clock.get() <= patience::READ_LIMIT + app.look_takes,
        "{:?}",
        app.clock.get()
    );
}

// --- An editor's stand-in ------------------------------------------------------

/// VS Code's field with the focus, by its two ways of taking the keys.
const EDIT_CONTEXT: &str = "native-edit-context";
const TEXT_AREA: &str = "inputarea monaco-mouse-cursor-text";
/// Its name while its accessibility support is off, in the language VS Code
/// is shown in.
const HINT: &str = "Auf den Editor kann derzeit nicht zugegriffen werden.";

/// `field` with the focus in a document that says that nothing is selected.
fn in_a_document(field: Node) -> Look {
    Look {
        nodes: vec![Node::answering(TextRead::Empty), field.under(0)],
        focused: Some(1),
    }
}

/// VS Code with a text selected in its editor.
fn editor() -> Look {
    in_a_document(Node::answering(TextRead::Empty).a(EDIT_CONTEXT, HINT, ""))
}

#[test]
fn an_editors_stand_in_asks_to_copy_first_at_once_and_then_takes_the_copy() {
    for class in [
        EDIT_CONTEXT,
        TEXT_AREA,
        "inputarea monaco-mouse-cursor-text ime-input",
    ] {
        // The field answers empty, or not at all below a document that does.
        for answers in [TextRead::Empty, TextRead::NoAnswer, selected("\n")] {
            // It holds nothing, or no more than its hint.
            for holds in ["", "\n", "\u{fffc}", HINT] {
                let field = Node::answering(answers.clone()).a(class, HINT, holds);
                let case = format!("{class}, {answers:?}, {holds:?}");
                let app = App::showing(in_a_document(field.clone()));
                let (answer, said) = read(&app);
                assert_eq!(reason(&answer), Some(NoSelection::CopyFirst), "{case}");
                assert_eq!(app.pauses.get(), 0, "{case}: no wait");
                assert!(!said, "{case}");

                let copied = App::showing(in_a_document(field))
                    .with_clipboard(ClipboardSince::Others("copied text".into()));
                assert_eq!(
                    text_of(&read(&copied).0),
                    Some(("copied text", true)),
                    "{case}"
                );
            }
        }
    }
}

#[test]
fn an_editor_whose_accessibility_support_is_on_is_believed() {
    for class in [EDIT_CONTEXT, TEXT_AREA] {
        let field = |answers| Node::answering(answers).a(class, "main.rs", "fn main() {}\n");
        let app = App::showing(in_a_document(field(selected("main"))))
            .with_clipboard(ClipboardSince::Others("copied".into()));
        assert_eq!(text_of(&read(&app).0), Some(("main", false)), "{class}");

        let app = App::showing(in_a_document(field(TextRead::Empty)))
            .with_clipboard(ClipboardSince::Others("copied".into()));
        assert_eq!(
            reason(&read(&app).0),
            Some(NoSelection::NothingSelected),
            "{class}"
        );
        assert_eq!(app.clipboard_asked.get(), 0, "{class}");
    }
}

#[test]
fn an_ordinary_field_that_says_nothing_is_selected_is_believed_however_empty() {
    let bare = Node::answering(TextRead::Empty);
    let fields = [
        bare.clone(),
        bare.clone().a("", "", ""),
        bare.clone().a("form-control", "Search", ""),
        bare.clone().a("form-control", "Search", "Search"),
        // Part of a mark, or a class that only begins like one.
        bare.clone().a("inputarea", "Message", ""),
        bare.clone().a("monaco-mouse-cursor-text", "Message", ""),
        bare.clone().a("native-edit-contexts", "Message", ""),
        Node::silent().a("form-control", "Search", ""),
    ];
    for field in fields {
        let case = format!("{:?}", field.class);
        let app = App::showing(in_a_document(field))
            .with_clipboard(ClipboardSince::Others("copied".into()));
        let (answer, _) = read(&app);
        assert_eq!(
            reason(&answer),
            Some(NoSelection::NothingSelected),
            "{case}"
        );
        assert_eq!(app.clipboard_asked.get(), 0, "{case}");
    }
}

#[test]
fn an_editor_never_asked_before_is_answered_as_soon_as_its_field_is_there() {
    // VS Code just started: the first look finds only a pane that answers
    // nothing, the next one the editor's field.
    let started = || vec![Look::one(Node::silent().a("View", "", "")), editor()];
    let app = App::new(started());
    let (answer, said) = read(&app);
    assert_eq!(reason(&answer), Some(NoSelection::CopyFirst));
    assert_eq!(app.pauses.get(), 1, "no longer than until the field is there");
    assert!(said, "its tree was waited for");

    let app = App::new(started()).with_clipboard(ClipboardSince::Others("copied".into()));
    assert_eq!(text_of(&read(&app).0), Some(("copied", true)));
    assert_eq!(app.pauses.get(), 1);
}

#[test]
fn an_editors_stand_in_that_shows_late_ends_the_wait_for_a_selection() {
    // The same field without its classes on the first looks.
    let bare = in_a_document(Node::answering(TextRead::Empty));
    let app = App::new(vec![bare.clone(), bare, editor()])
        .with_clipboard(ClipboardSince::Others("copied".into()));
    assert_eq!(text_of(&read(&app).0), Some(("copied", true)));
    assert_eq!(app.pauses.get(), 2);
}

#[test]
fn an_editors_stand_in_changes_nothing_about_what_is_never_taken() {
    let copied =
        |look: Look| App::showing(look).with_clipboard(ClipboardSince::Others("copied".into()));
    let program = |app_id: &str, own| ClipboardOwner::Program {
        app_id: app_id.into(),
        app_name: app_id.into(),
        own,
        frame: None,
    };
    let excluded = ["keepass.exe".to_string()];
    let excluding = |app: &App| read_with(app, &excluded, &Mutex::new(AskedApps::new())).0;

    let mut secret = Node::answering(TextRead::Empty).a(EDIT_CONTEXT, HINT, "");
    secret.password = true;
    let app = copied(in_a_document(secret));
    assert_eq!(reason(&read(&app).0), Some(NoSelection::SecretField));
    assert_eq!(app.clipboard_asked.get(), 0);

    let app = copied(editor());
    let (answer, _) = read_with(
        &app,
        &["winword".to_string()],
        &Mutex::new(AskedApps::new()),
    );
    assert_eq!(reason(&answer), Some(NoSelection::ExcludedApp));
    assert_eq!(app.clipboard_asked.get(), 0);

    let app = copied(editor()).with_owner(program("danywhere.exe", true));
    assert_eq!(reason(&read(&app).0), Some(NoSelection::CopyFirst));
    let app = copied(editor()).with_owner(program("keepass.exe", false));
    assert_eq!(reason(&excluding(&app)), Some(NoSelection::ExcludedApp));
    let app = copied(editor()).with_owner(ClipboardOwner::Unknown);
    assert_eq!(reason(&excluding(&app)), Some(NoSelection::CopyFirst));

    let mut app = copied(editor());
    app.changes_at_look = Some((1, other_window()));
    assert_eq!(reason(&read(&app).0), Some(NoSelection::AppChanged));
    assert_eq!(app.clipboard_asked.get(), 0);
}

// --- What is said of it -------------------------------------------------------

#[test]
fn no_debug_output_holds_a_text_or_a_title() {
    let shown = format!(
        "{:?} {:?}",
        FrontWindow {
            window_title: Some(MARKER.into()),
            ..window()
        },
        TextRead::Selected(MARKER.into())
    );
    assert!(!shown.contains(MARKER), "{shown}");
}
