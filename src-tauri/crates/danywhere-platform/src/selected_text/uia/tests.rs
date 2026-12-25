//! On Windows itself: windows of the test's own, an edit field, a rich
//! edit field, a password field and a window with an edit field inside it,
//! on a thread that pumps their messages, read through UI Automation from
//! the test's thread as another program's would be; the core's rule runs
//! over the port with the window in front pinned to one of them
//! ([`Pinned`]), since a test can't count on bringing a window of its own
//! to the front.

use super::*;
use std::sync::mpsc;

use windows::core::{w, PCWSTR};
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW, SendMessageW,
    SetForegroundWindow, SetWindowTextW, ShowWindow, TranslateMessage, ES_MULTILINE, ES_PASSWORD,
    MSG, PM_REMOVE, SW_SHOW, SW_SHOWNOACTIVATE, WINDOW_EX_STYLE, WINDOW_STYLE, WS_CHILD,
    WS_OVERLAPPEDWINDOW, WS_VISIBLE,
};

/// `EM_SETSEL`: selects a range of an edit field.
const EM_SETSEL: u32 = 0x00B1;

const TEXT: &str = "The quick brown fox jumps over the lazy dog";

/// The windows' handles, as numbers to cross threads.
struct Windows {
    edit: isize,
    rich: isize,
    password: isize,
    /// A top-level window, and an edit field inside it.
    frame: isize,
    inner: isize,
    stop: mpsc::Sender<()>,
    /// Holds the windows' thread, without answering anybody, until it is
    /// let go of or for [`LONGEST_HOLD`] at most; says when the hold
    /// began.
    hold: mpsc::Sender<(mpsc::Sender<()>, mpsc::Receiver<()>)>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Windows {
    fn drop(&mut self) {
        let _ = self.stop.send(());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn hwnd(handle: isize) -> HWND {
    HWND(handle as *mut core::ffi::c_void)
}

/// One window of `class` with `style`, holding [`TEXT`], with "lazy dog"
/// selected.
unsafe fn window(class: PCWSTR, style: WINDOW_STYLE) -> HWND {
    window_in(class, WS_OVERLAPPEDWINDOW | style, None)
}

/// The same with all of `style`, inside `parent` where given.
unsafe fn window_in(class: PCWSTR, style: WINDOW_STYLE, parent: Option<HWND>) -> HWND {
    let window = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class,
        w!(""),
        style,
        0,
        0,
        400,
        200,
        parent,
        None,
        None,
        None,
    )
    .expect("a window");
    let text: Vec<u16> = TEXT.encode_utf16().chain([0]).collect();
    SetWindowTextW(window, PCWSTR(text.as_ptr())).expect("its text");
    select(window, 35, 43);
    window
}

unsafe fn select(window: HWND, start: usize, end: usize) {
    SendMessageW(
        window,
        EM_SETSEL,
        Some(WPARAM(start)),
        Some(LPARAM(end as isize)),
    );
}

/// Opens the windows on a thread of their own, shown without taking the
/// front: the tests run at once in one process, and a window that comes
/// to the front would move the one `focus_in_front` brought there.
fn open() -> Windows {
    open_with(false)
}

/// [`open`], bringing the frame to the front with `to_front` where the
/// system lets it.
fn open_with(to_front: bool) -> Windows {
    let (made, handles) = mpsc::channel();
    let (stop, stopped) = mpsc::channel::<()>();
    let (hold, holds) = mpsc::channel::<(mpsc::Sender<()>, mpsc::Receiver<()>)>();
    let thread = std::thread::spawn(move || unsafe {
        LoadLibraryW(w!("Msftedit.dll")).expect("the rich edit control");
        let edit = window(w!("Edit"), WINDOW_STYLE(ES_MULTILINE as u32));
        let rich = window(w!("RICHEDIT50W"), WINDOW_STYLE(ES_MULTILINE as u32));
        let password = window(w!("Edit"), WINDOW_STYLE(ES_PASSWORD as u32));
        let frame = window_in(w!("Static"), WS_OVERLAPPEDWINDOW, None);
        let inner = window_in(
            w!("Edit"),
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE(ES_MULTILINE as u32),
            Some(frame),
        );
        if to_front {
            let _ = ShowWindow(frame, SW_SHOW);
            let _ = SetForegroundWindow(frame);
            let _ = SetFocus(Some(inner));
        } else {
            let _ = ShowWindow(frame, SW_SHOWNOACTIVATE);
        }
        made.send([
            edit.0 as isize,
            rich.0 as isize,
            password.0 as isize,
            frame.0 as isize,
            inner.0 as isize,
        ])
        .unwrap();
        let mut message = MSG::default();
        while stopped.try_recv().is_err() {
            if let Ok((began, let_go)) = holds.try_recv() {
                let _ = began.send(());
                let _ = let_go.recv_timeout(LONGEST_HOLD);
            }
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        for window in [inner, frame, edit, rich, password] {
            let _ = DestroyWindow(window);
        }
    });
    let [edit, rich, password, frame, inner] = handles.recv().expect("the windows");
    Windows {
        edit,
        rich,
        password,
        frame,
        inner,
        stop,
        hold,
        thread: Some(thread),
    }
}

impl Windows {
    /// Holds the windows' thread from now on until the port, on this
    /// thread, is about to ask a call that ran out of time once more, or
    /// for [`LONGEST_HOLD`]: whatever the computer's load, the first call
    /// into the windows runs out of time, and the call asked again finds
    /// them answering, as a person's application that was busy for a
    /// moment.
    fn hold_until_asked_again(&self) -> HeldUp {
        let (began, begun) = mpsc::channel();
        let (let_go, held) = mpsc::channel();
        self.hold.send((began, held)).expect("the windows' thread");
        begun.recv().expect("the hold began");
        LET_GO.with(|kept| *kept.borrow_mut() = Some(let_go));
        HeldUp
    }
}

/// The longest a hold lasts where nobody asks again: past the port's
/// timeouts, so that a call asked once only runs out of time.
const LONGEST_HOLD: Duration = Duration::from_secs(5);

thread_local! {
    /// What lets go of the windows this thread's test holds up.
    static LET_GO: std::cell::RefCell<Option<mpsc::Sender<()>>> =
        const { std::cell::RefCell::new(None) };
}

/// The port's call on this thread ran out of time and is about to be
/// asked again: the windows held up are let go of first.
pub(super) fn before_asking_again() {
    if let Some(let_go) = LET_GO.with(|kept| kept.borrow_mut().take()) {
        let _ = let_go.send(());
    }
}

/// A hold of [`Windows::hold_until_asked_again`]; it ends where the test
/// ends.
struct HeldUp;

impl Drop for HeldUp {
    fn drop(&mut self) {
        before_asking_again();
    }
}

/// What the system says of the frame and its field: whether each is a
/// window, visible, and the field's parent and top-level window.
fn state_of(windows: &Windows) -> String {
    use windows::Win32::UI::WindowsAndMessaging::{GetParent, IsWindow, IsWindowVisible};
    let (frame, inner) = (hwnd(windows.frame), hwnd(windows.inner));
    // SAFETY: Win32 reads of window handles, which may have gone.
    unsafe {
        format!(
            "frame: window {} visible {}; field: window {} visible {}, parent is the frame {}, top-level is the frame {}",
            IsWindow(Some(frame)).as_bool(),
            IsWindowVisible(frame).as_bool(),
            IsWindow(Some(inner)).as_bool(),
            IsWindowVisible(inner).as_bool(),
            GetParent(inner).is_ok_and(|parent| parent == frame),
            GetAncestor(inner, GA_ROOT) == frame,
        )
    }
}

fn no_clipboard() -> Clipboard {
    Clipboard {
        since: danywhere_core::selection_request::primary::ClipboardSince::Unknown,
        owner: ClipboardOwner::Unknown,
    }
}

#[test]
fn an_edit_fields_selection_is_read_through_its_text_pattern_and_its_value() {
    let windows = open();
    let port = UiaPort::new(&no_clipboard).expect("UI Automation");
    let edit = port
        .element_of(hwnd(windows.edit))
        .unwrap_or_else(|why| panic!("the edit field: {why}"));
    assert!(!port.is_password(&edit));
    assert_eq!(
        port.text_selection(&edit),
        TextRead::Selected("lazy dog".into())
    );
    assert_eq!(
        port.edit_selection(&edit),
        TextRead::Selected("lazy dog".into())
    );
    unsafe { select(hwnd(windows.edit), 4, 4) };
    assert_eq!(port.text_selection(&edit), TextRead::Empty);
    assert_eq!(port.edit_selection(&edit), TextRead::Empty);
}

#[test]
fn a_fields_class_and_the_text_it_holds_are_read() {
    let windows = open();
    let port = UiaPort::new(&no_clipboard).expect("UI Automation");
    let edit = port
        .element_of(hwnd(windows.edit))
        .unwrap_or_else(|why| panic!("the edit field: {why}"));
    assert_eq!(port.class_name(&edit).as_deref(), Some("Edit"));
    assert!(port.name(&edit).is_some(), "a name, or an empty one");
    assert_eq!(port.own_text(&edit, 1000).as_deref(), Some(TEXT));
    assert_eq!(port.own_text(&edit, 9).as_deref(), Some("The quick"));
}

#[test]
fn a_rich_edit_fields_selection_is_read_through_its_text_pattern() {
    let windows = open();
    let port = UiaPort::new(&no_clipboard).expect("UI Automation");
    let rich = port
        .element_of(hwnd(windows.rich))
        .unwrap_or_else(|why| panic!("the rich edit field: {why}"));
    assert!(!port.is_password(&rich));
    assert_eq!(
        port.text_selection(&rich),
        TextRead::Selected("lazy dog".into())
    );
}

#[test]
fn a_password_field_says_so() {
    let windows = open();
    let port = UiaPort::new(&no_clipboard).expect("UI Automation");
    let password = port
        .element_of(hwnd(windows.password))
        .unwrap_or_else(|why| panic!("the password field: {why}"));
    assert!(port.is_password(&password));
}

#[test]
fn the_rule_never_reads_danywheres_own_window_in_front() {
    // The test's process is DanyWhere's here: whatever is in front, a
    // window of its own is never read, and another one is read only
    // through the rule.
    let port = UiaPort::new(&no_clipboard).expect("UI Automation");
    if let Some(front) = port.front() {
        assert_eq!(front.own, front.pid == std::process::id() as i32);
    }
}

/// The port with the window in front pinned to `front` and the focus to
/// `focus`, which counts only inside the window checked, as the port's
/// own `focused` has it.
struct Pinned<'a> {
    port: UiaPort<'a>,
    front: FrontWindow,
    focus: HWND,
}

impl AutomationPort for Pinned<'_> {
    type Element = Element;

    fn front(&self) -> Option<FrontWindow> {
        Some(self.front.clone())
    }

    fn focused(&self, front: &FrontWindow) -> Option<Element> {
        let element = self.port.element_of(self.focus).ok()?;
        self.port
            .in_window(&element.element, window_of(front))?
            .then_some(element)
    }

    fn parent(&self, element: &Element) -> Option<Element> {
        self.port.parent(element)
    }

    fn is_password(&self, element: &Element) -> bool {
        self.port.is_password(element)
    }

    fn text_selection(&self, element: &Element) -> TextRead {
        self.port.text_selection(element)
    }

    fn edit_selection(&self, element: &Element) -> TextRead {
        self.port.edit_selection(element)
    }

    fn class_name(&self, element: &Element) -> Option<String> {
        self.port.class_name(element)
    }

    fn name(&self, element: &Element) -> Option<String> {
        self.port.name(element)
    }

    fn own_text(&self, element: &Element, most: usize) -> Option<String> {
        self.port.own_text(element, most)
    }

    fn clipboard_since_last_piece(&self) -> Clipboard {
        self.port.clipboard_since_last_piece()
    }

    fn pause(&self, duration: Duration) {
        self.port.pause(duration)
    }

    fn now(&self) -> Duration {
        self.port.now()
    }
}

/// The test's own window `window` as another application's in front.
fn in_front(window: isize) -> FrontWindow {
    FrontWindow {
        pid: std::process::id() as i32,
        window: window as usize as u64,
        app_id: "danywhere-test.exe".into(),
        app_name: "danywhere-test".into(),
        frame: None,
        window_title: None,
        own: false,
        out_of_reach: false,
    }
}

fn ask(pinned: &Pinned, excluded: &[String]) -> SelectionAnswer {
    automation::answer(pinned, excluded, &Mutex::new(AskedApps::new()), &|| {})
}

#[test]
fn the_rule_reads_a_field_inside_the_window_in_front_with_its_application() {
    let windows = open();
    let pinned = Pinned {
        port: UiaPort::new(&no_clipboard).expect("UI Automation"),
        front: in_front(windows.frame),
        focus: hwnd(windows.inner),
    };
    let SelectionAnswer::Text(piece) = ask(&pinned, &[]) else {
        panic!("no text");
    };
    assert_eq!(piece.text, "lazy dog");
    assert_eq!(piece.app_id.as_deref(), Some("danywhere-test.exe"));
    // Excluded, it isn't asked.
    assert_eq!(
        ask(&pinned, &["danywhere-test.exe".to_string()]),
        SelectionAnswer::None(NoSelection::ExcludedApp)
    );
}

#[test]
fn the_rule_reads_no_field_outside_the_window_checked() {
    let windows = open();
    // The focus in the frame's field, the window checked another one.
    let pinned = Pinned {
        port: UiaPort::new(&no_clipboard).expect("UI Automation"),
        front: in_front(windows.rich),
        focus: hwnd(windows.inner),
    };
    assert_eq!(
        ask(&pinned, &[]),
        SelectionAnswer::None(NoSelection::CopyFirst)
    );
}

#[test]
fn the_rule_never_reads_a_password_field() {
    let windows = open();
    let pinned = Pinned {
        port: UiaPort::new(&no_clipboard).expect("UI Automation"),
        front: in_front(windows.password),
        focus: hwnd(windows.password),
    };
    assert_eq!(
        ask(&pinned, &[]),
        SelectionAnswer::None(NoSelection::SecretField)
    );
}

#[test]
fn an_element_lies_in_its_own_top_level_window_only() {
    let windows = open();
    let port = UiaPort::new(&no_clipboard).expect("UI Automation");
    let inner = port
        .element_of(hwnd(windows.inner))
        .unwrap_or_else(|why| panic!("the field: {why}"));
    assert_eq!(
        port.in_window(&inner.element, hwnd(windows.frame)),
        Some(true)
    );
    assert_eq!(
        port.in_window(&inner.element, hwnd(windows.rich)),
        Some(false)
    );
    let rich = port
        .element_of(hwnd(windows.rich))
        .unwrap_or_else(|why| panic!("the rich edit: {why}"));
    assert_eq!(
        port.in_window(&rich.element, hwnd(windows.rich)),
        Some(true)
    );
}

#[test]
fn a_parent_counts_up_to_the_applications_window_only() {
    let windows = open();
    let port = UiaPort::new(&no_clipboard).expect("UI Automation");
    let inner = port
        .element_of(hwnd(windows.inner))
        .unwrap_or_else(|why| panic!("the field: {why}"));
    let asked = Instant::now();
    let frame = port.parent_of(&inner).unwrap_or_else(|miss| {
        panic!(
            "the window around it: {miss:?} after {} ms; {}",
            asked.elapsed().as_millis(),
            state_of(&windows)
        )
    });
    assert_eq!(
        port.in_window(&frame.element, hwnd(windows.frame)),
        Some(true)
    );
    // Above the window lies the desktop, another process's.
    assert!(port.parent(&frame).is_none());
}

#[test]
fn focus_in_front() {
    // Only where the system let the test's window come to the front (a
    // runner without a desktop in front doesn't): the port's own front and
    // focus, through the rule.
    let windows = open_with(true);
    let port = UiaPort::new(&no_clipboard).expect("UI Automation");
    let Some(front) = port.front() else {
        eprintln!("no window in front: not checked");
        return;
    };
    if front.window != windows.frame as usize as u64 {
        eprintln!("the test's window didn't come to the front: not checked");
        return;
    }
    assert!(front.own, "the test's process is DanyWhere's here");
    let read = port
        .focused(&front)
        .map(|focused| port.text_selection(&focused));
    // Another window that came to the front meanwhile moved the focus.
    if port.front().is_none_or(|now| now.window != front.window) {
        eprintln!("the test's window didn't stay in front: not checked");
        return;
    }
    assert_eq!(read, Some(TextRead::Selected("lazy dog".into())));
    // Another window checked: the focus doesn't count.
    assert!(port.focused(&in_front(windows.rich)).is_none());
}

#[test]
fn the_processes_name_this_one_and_its_parent_and_are_listed_only_when_asked() {
    use danywhere_core::selection_request::clipboard_owner::Processes;
    let processes = SystemProcesses::default();
    assert!(processes.table.get().is_none(), "nothing listed yet");
    let own = std::process::id();
    let program = std::env::current_exe().unwrap();
    let program = program.file_name().unwrap().to_string_lossy().to_string();
    assert!(exe_of(own).is_some_and(|exe| exe.eq_ignore_ascii_case(&program)));
    let facts = processes.facts(own).expect("this process is listed");
    assert!(facts.exe.eq_ignore_ascii_case(&program), "{}", facts.exe);
    let parent = facts.parent.expect("it has a parent");
    let above = processes
        .facts(parent)
        .expect("its parent, cargo, is listed");
    let (Some(parent_started), Some(started)) = (above.started, facts.started) else {
        panic!("the starts are read");
    };
    assert!(parent_started <= started, "the parent started first");
    assert_eq!(frame_of(own), None, "no UWP app");
}

#[test]
fn a_parent_comes_from_a_window_held_up_past_the_timeout() {
    let windows = open();
    let port = UiaPort::new(&no_clipboard).expect("UI Automation");
    let inner = port
        .element_of(hwnd(windows.inner))
        .unwrap_or_else(|why| panic!("the field: {why}"));
    let _held = windows.hold_until_asked_again();
    let asked = Instant::now();
    let frame = port.parent_of(&inner).unwrap_or_else(|miss| {
        panic!(
            "the window around it: {miss:?} after {} ms",
            asked.elapsed().as_millis()
        )
    });
    assert_eq!(
        port.in_window(&frame.element, hwnd(windows.frame)),
        Some(true)
    );
}

#[test]
fn a_field_held_up_past_the_timeout_is_read_and_no_password_field() {
    let windows = open();
    let port = UiaPort::new(&no_clipboard).expect("UI Automation");
    let edit = port
        .element_of(hwnd(windows.edit))
        .unwrap_or_else(|why| panic!("the edit field: {why}"));
    let held = windows.hold_until_asked_again();
    assert!(
        !port.is_password(&edit),
        "a timeout made it a password field"
    );
    drop(held);
    let _held = windows.hold_until_asked_again();
    assert_eq!(
        port.text_selection(&edit),
        TextRead::Selected("lazy dog".into())
    );
}

/// Ports made and let go of on many threads at once, as requests whose
/// threads overlap (one left behind ends while the next begins): each that
/// asks reaches the field and the window around it.
#[test]
fn ports_made_and_let_go_on_threads_at_once_each_reach_the_field() {
    const ROUNDS: usize = 10;
    const THREADS: usize = 12;
    let windows = open();
    let inner = windows.inner;
    let mut missed = Vec::new();
    for round in 0..ROUNDS {
        let start = std::sync::Arc::new(std::sync::Barrier::new(THREADS));
        let threads: Vec<_> = (0..THREADS)
            .map(|at| {
                let start = start.clone();
                std::thread::spawn(move || -> Result<(), String> {
                    start.wait();
                    let port = UiaPort::new(&no_clipboard).ok_or("no port")?;
                    // Every other one is let go of at once.
                    if at % 2 == 1 {
                        return Ok(());
                    }
                    let field = port.element_of(hwnd(inner))?;
                    port.parent_of(&field)
                        .map(|_| ())
                        .map_err(|miss| format!("parent: {miss:?}"))
                })
            })
            .collect();
        for thread in threads {
            if let Err(why) = thread.join().expect("a port's thread") {
                missed.push(format!("round {round}: {why}"));
            }
        }
    }
    assert!(
        missed.is_empty(),
        "{} of {} missed: {}",
        missed.len(),
        ROUNDS * THREADS / 2,
        missed.join("; ")
    );
}

/// "Forward Typed Keys"' gate: the kind UI Automation names for the focused
/// element, an edit field, a document, anything else, or none read.
#[test]
fn the_focused_elements_kind_is_read_as_the_gate_knows_it() {
    use windows::Win32::UI::Accessibility::UIA_PaneControlTypeId;
    assert_eq!(role_of(Some(UIA_EditControlTypeId)), FocusedRole::Edit);
    assert_eq!(
        role_of(Some(UIA_DocumentControlTypeId)),
        FocusedRole::Document
    );
    assert_eq!(role_of(Some(UIA_PaneControlTypeId)), FocusedRole::Other);
    assert_eq!(role_of(None), FocusedRole::Other, "not read: doubt");
}
