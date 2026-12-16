//! DanyWhere: the selection of the application in front, read on request
//! for the collected context (`danywhere_core::selection_request`), without
//! the platform: the order of the checks and of the ways to read, over a
//! [`SelectionPlatform`] that tests replace. No `cfg` here.
//!
//! Through Accessibility only: the application's selected text, its text
//! markers and, where it has no focused element, its accessibility tree
//! asked for (`AXManualAccessibility`, and `AXEnhancedUserInterface` for
//! Chromium browsers, which is switched off again afterwards, noted in
//! [`SwitchedOn`] until it is). Nothing here presses a key, copies, waits
//! for a modifier key or touches the clipboard, whatever
//! [`SelectionPlatform::copy_fallback`] says. The text goes out whole and
//! exactly as the application gave it: no limit, no trimming.
//!
//! The checks, in this order, each ending the read with its reason:
//! Accessibility not granted, no application in front (not given away),
//! DanyWhere itself, an excluded application, Secure Input, then the
//! focused element (none in time: not given away), a password field, and the
//! selection. An application that answers with an empty or white-space-only
//! selection says "nothing selected"; one that answers nothing at all says
//! "not given away" (see `danywhere_core::selection_request`).
//!
//! Time, by the core's rule (`danywhere_core::selection_request::patience`):
//! an application without a focused element is waited for up to
//! `TREE_WAIT` (5 s) after it was asked for its tree, and the overlay says
//! so meanwhile; an empty answer of an application not read before in this
//! run is asked again for up to `EMPTY_AGAIN` (1 s), said in the overlay as
//! well, one read before for `EMPTY_AGAIN_KNOWN` (0.4 s), since its page
//! may be new; an element that answers nothing at all is asked again the
//! same way, since a tree that just came may not be filled in yet. Only a
//! text or an answer that stayed notes the application as read. Every wait looks at the application in front each
//! `POLL` and ends when another one came (`AppChanged`); the password checks
//! are made again on every look. [`read_within`] ends the whole call at
//! [`ANSWER_LIMIT`] whatever a hung application does.

use std::cell::Cell;
use std::sync::{mpsc, Mutex};
use std::time::{Duration, Instant};

use danywhere_core::context_collection::NewPiece;
use danywhere_core::dictation_context;
use danywhere_core::selection_request::patience::{self, AskedApps, Known};
use danywhere_core::selection_request::{NoSelection, SelectionAnswer};

use super::reader::{is_secure, look_up, FrontApp, Lookup, SelectionPlatform, CHROMIUM_BROWSERS};

/// Only for a person at a Mac (`scripts/selection-probe.sh`, an ignored
/// test), so only in test builds.
#[cfg(test)]
pub(super) mod probe;
mod switched;
pub use switched::SwitchedOn;

/// The wait for the reading thread. The call is to end within
/// `danywhere_core::selection_request::ANSWER_LIMIT_MS` (6.5 s); the timer
/// was measured to wake up to 150 ms late under load, hence 6.3 s, which
/// leaves `patience::READ_LIMIT` (6 s) room for the last look.
pub const ANSWER_LIMIT: Duration = Duration::from_millis(6300);

/// What a request follows.
pub struct RequestRules<'a> {
    /// DanyWhere's own process: never read.
    pub own_pid: i32,
    /// The excluded applications.
    pub excluded: &'a [String],
    /// DanyWhere may read other applications.
    pub accessibility_granted: bool,
}

/// What the requests remember between them: the applications asked
/// (`patience::AskedApps`) and the flags switched on in a browser.
pub struct RequestState {
    asked: Mutex<AskedApps>,
    pub switched: SwitchedOn,
    /// Whether a dictation's read of the selection holds the browser
    /// `pid`'s `AXEnhancedUserInterface` now (`reader::Memory`), which a
    /// request then leaves on for it to switch off.
    held_elsewhere: Box<dyn Fn(i32) -> bool + Send + Sync>,
}

impl RequestState {
    pub fn new(
        switched: SwitchedOn,
        held_elsewhere: Box<dyn Fn(i32) -> bool + Send + Sync>,
    ) -> Self {
        Self {
            asked: Mutex::new(AskedApps::new()),
            switched,
            held_elsewhere,
        }
    }

    fn known(&self, front: &FrontApp) -> Known {
        self.asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .known(front.pid, &front.id)
    }

    fn note(&self, front: &FrontApp, known: Known) {
        self.asked
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .note(front.pid, &front.id, known);
    }
}

/// The selection as `rules` allow, with `platform`, remembering in
/// `state`; `waiting` is called when a wait of `patience::SHOW_READING` or
/// more begins.
pub fn read_on_request<P: SelectionPlatform>(
    platform: &P,
    rules: &RequestRules,
    state: &RequestState,
    waiting: &dyn Fn(),
) -> SelectionAnswer {
    use NoSelection::*;
    let no = SelectionAnswer::None;
    if !rules.accessibility_granted {
        return no(NoAccessibility);
    }
    let Some(front) = platform.front_app() else {
        return no(NotGivenAway);
    };
    if front.pid == rules.own_pid {
        return no(OwnApp);
    }
    if dictation_context::is_excluded_app(&front.id, &front.name, rules.excluded) {
        return no(ExcludedApp);
    }
    if platform.secure_input() {
        return no(SecretField);
    }
    let mut read = Read {
        platform,
        front: &front,
        state,
        clock: Clock::start(),
        enhanced: false,
        said: false,
    };
    let answer = read.selection(waiting);
    if read.enhanced {
        if (state.held_elsewhere)(front.pid) {
            log::debug!("Selection: a dictation's read still holds the browser's flag");
        } else {
            platform.reset_enhanced(front.pid);
        }
        state.switched.off(front.pid);
    }
    match answer {
        Ok(found) => {
            let name = dictation_context::clean_app_name(&front.name);
            let window_title = platform
                .window_title(front.pid)
                .and_then(|raw| dictation_context::clean_window_title(&raw, &name));
            SelectionAnswer::Text(NewPiece {
                text: found,
                app_name: Some(name),
                app_id: Some(front.id.clone()),
                window_title,
            })
        }
        Err(reason) => no(reason),
    }
}

/// The time a request has waited: the pauses it made, and the clock, so
/// that slow calls into the application count too.
struct Clock {
    started: Instant,
    paused: Cell<Duration>,
}

impl Clock {
    fn start() -> Self {
        Self {
            started: Instant::now(),
            paused: Cell::new(Duration::ZERO),
        }
    }

    fn waited(&self) -> Duration {
        self.paused.get().max(self.started.elapsed())
    }

    fn paused_for(&self, pause: Duration) {
        self.paused.set(self.paused.get() + pause);
    }
}

/// How a wait ended.
enum Waited<T> {
    Got(T),
    Over,
    AppChanged,
}

/// One request's read of `front`.
struct Read<'a, P: SelectionPlatform> {
    platform: &'a P,
    front: &'a FrontApp,
    state: &'a RequestState,
    clock: Clock,
    /// `AXEnhancedUserInterface` was switched on, to be switched off again.
    enhanced: bool,
    /// The person was told that the read waits.
    said: bool,
}

impl<P: SelectionPlatform> Read<'_, P> {
    fn selection(&mut self, waiting: &dyn Fn()) -> Result<String, NoSelection> {
        let known = self.state.known(self.front);
        let element = match self.platform.focused_element(self.front.pid) {
            Some(element) => element,
            None => self.tree(known, waiting)?,
        };
        if is_secure(self.platform, &element) {
            return Err(NoSelection::SecretField);
        }
        let known = self.state.known(self.front);
        let first = match look_up(self.platform, &element) {
            Lookup::Found { text, .. } => {
                self.state.note(self.front, Known::Read);
                return Ok(text);
            }
            Lookup::Empty => NoSelection::NothingSelected,
            // A tree that just came, or a page loaded anew, may answer
            // nothing yet: asked again as an empty answer is.
            Lookup::NoAnswer => NoSelection::NotGivenAway,
        };
        let again = patience::empty_again(known);
        self.say_waiting(again, waiting);
        let last = Cell::new(first);
        let found = self.wait(again, || self.look_again(&last));
        match found {
            Waited::Got(Ok(text)) => {
                self.state.note(self.front, Known::Read);
                Ok(text)
            }
            // A password field or Secure Input: nothing learnt of the
            // application.
            Waited::Got(Err(reason)) => Err(reason),
            Waited::Over => {
                self.state.note(self.front, Known::Read);
                Err(last.get())
            }
            Waited::AppChanged => Err(NoSelection::AppChanged),
        }
    }

    /// Calls `waiting` for a wait of `limit` that the person should hear
    /// of (`patience::SHOW_READING`), once per request.
    fn say_waiting(&mut self, limit: Duration, waiting: &dyn Fn()) {
        if limit >= patience::SHOW_READING && !self.said {
            self.said = true;
            waiting();
        }
    }

    /// Asks the application for its tree and waits for its focused element.
    fn tree(&mut self, known: Known, waiting: &dyn Fn()) -> Result<P::Element, NoSelection> {
        let front = self.front;
        let chromium = CHROMIUM_BROWSERS
            .iter()
            .any(|id| id.eq_ignore_ascii_case(&front.id));
        if chromium {
            if !self.state.switched.on(front.pid, &front.id) {
                return Err(NoSelection::NotGivenAway);
            }
            self.enhanced = true;
        }
        log::debug!(
            "Selection: {} has no focused element; asking it for its accessibility tree{}",
            front.id,
            if chromium { " (enhanced)" } else { "" }
        );
        self.platform.ask_for_tree(front.pid, chromium);
        let limit = patience::tree_wait(known);
        self.say_waiting(limit, waiting);
        let platform = self.platform;
        match self.wait(limit, || platform.focused_element(front.pid)) {
            Waited::Got(element) => {
                self.state.note(front, Known::GaveTree);
                Ok(element)
            }
            Waited::Over => {
                log::debug!("Selection: {} gave no focused element in time", front.id);
                self.state.note(front, Known::GaveNoTree);
                Err(NoSelection::NotGivenAway)
            }
            Waited::AppChanged => Err(NoSelection::AppChanged),
        }
    }

    /// The selection looked at again, with every check made anew: a text,
    /// or a reason to stop (Secure Input, a password field); `None` while it
    /// is still empty or answers nothing, which `last` notes as the reason
    /// to give when the wait is over.
    fn look_again(&self, last: &Cell<NoSelection>) -> Option<Result<String, NoSelection>> {
        if self.platform.secure_input() {
            return Some(Err(NoSelection::SecretField));
        }
        let element = self.platform.focused_element(self.front.pid)?;
        if is_secure(self.platform, &element) {
            return Some(Err(NoSelection::SecretField));
        }
        match look_up(self.platform, &element) {
            Lookup::Found { text, .. } => Some(Ok(text)),
            Lookup::Empty => {
                last.set(NoSelection::NothingSelected);
                None
            }
            Lookup::NoAnswer => {
                last.set(NoSelection::NotGivenAway);
                None
            }
        }
    }

    /// Looks with `look` every `patience::POLL` for up to `limit` (and no
    /// longer than `patience::READ_LIMIT` in all), as long as the same
    /// application stays in front.
    fn wait<T>(&self, limit: Duration, mut look: impl FnMut() -> Option<T>) -> Waited<T> {
        let from = self.clock.waited();
        loop {
            // No pause that would end past the limit.
            let after_pause = self.clock.waited() + patience::POLL;
            if after_pause > from + limit || after_pause > patience::READ_LIMIT {
                return Waited::Over;
            }
            self.platform.pause(patience::POLL);
            self.clock.paused_for(patience::POLL);
            if self
                .platform
                .front_app()
                .is_some_and(|now| now.pid != self.front.pid)
            {
                log::debug!("Selection: another application came to the front");
                return Waited::AppChanged;
            }
            if let Some(found) = look() {
                return Waited::Got(found);
            }
        }
    }
}

/// What the reading thread says.
enum Said {
    Waiting,
    Answer(SelectionAnswer),
}

/// [`read_on_request`] on a thread of its own with a platform `make` builds
/// there, given up on after `limit`: an application that never answers
/// leaves the thread behind and the answer is "not given away". `waiting`
/// is called on this thread when the read begins a long wait.
pub fn read_within<P, M>(
    make: M,
    state: std::sync::Arc<RequestState>,
    rules: (i32, Vec<String>, bool),
    limit: Duration,
    waiting: &dyn Fn(),
) -> SelectionAnswer
where
    P: SelectionPlatform,
    M: FnOnce() -> P + Send + 'static,
{
    let (own_pid, excluded, accessibility_granted) = rules;
    let (send, receive) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("selection-request".into())
        .spawn(move || {
            let platform = make();
            let told = send.clone();
            let answer = read_on_request(
                &platform,
                &RequestRules {
                    own_pid,
                    excluded: &excluded,
                    accessibility_granted,
                },
                &state,
                &move || {
                    let _ = told.send(Said::Waiting);
                },
            );
            let _ = send.send(Said::Answer(answer));
        });
    if let Err(error) = spawned {
        log::warn!("Could not start the selection request: {error}");
        return SelectionAnswer::None(NoSelection::NotGivenAway);
    }
    let started = Instant::now();
    loop {
        let left = limit.saturating_sub(started.elapsed());
        match receive.recv_timeout(left) {
            Ok(Said::Waiting) => waiting(),
            Ok(Said::Answer(answer)) => return answer,
            Err(_) => return SelectionAnswer::None(NoSelection::NotGivenAway),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::text_selection::TextRange;
    use std::cell::{Cell, OnceCell, RefCell};
    use std::collections::HashMap;
    use std::sync::Arc;

    #[derive(Clone, Copy, PartialEq, Debug)]
    struct El(u32);

    #[derive(Default, Clone)]
    struct Node {
        role: Option<&'static str>,
        parent: Option<u32>,
        selected: Option<String>,
        markers: Option<String>,
        range: Option<TextRange>,
    }

    /// A Mac that counts every forbidden call.
    #[derive(Default)]
    struct Fake {
        front: RefCell<Option<FrontApp>>,
        secure_input: Cell<bool>,
        nodes: RefCell<HashMap<u32, Node>>,
        focus: RefCell<Option<u32>>,
        focus_after_asking: RefCell<Option<u32>>,
        title: RefCell<Option<String>>,
        forbidden: Cell<usize>,
        asked: RefCell<Vec<(i32, bool)>>,
        reset: RefCell<Vec<i32>>,
        hang_front: Cell<bool>,
        asked_secure: Cell<bool>,
        /// The time the fake has waited (`pause` moves it on).
        clock: Cell<Duration>,
        /// After the tree was asked for, how long until the focused
        /// element exists; `None`: at once.
        tree_after: Cell<Option<Duration>>,
        /// When the tree was asked for.
        asked_at: Cell<Option<Duration>>,
        /// The selected text answers empty until this time.
        text_from: Cell<Duration>,
        /// Another application comes to the front at this time.
        other_front: RefCell<Option<(Duration, FrontApp)>>,
        /// The processes whose focused element was asked for.
        focus_asked: RefCell<Vec<i32>>,
        /// The elements whose selected text was asked for.
        text_asked: RefCell<Vec<u32>>,
        /// What the requests remember, across presses on this fake.
        state: OnceCell<RequestState>,
        /// A dictation's read holds the browser's flag.
        held_elsewhere: Arc<std::sync::atomic::AtomicBool>,
        /// How often a request said that it waits.
        waited: Cell<usize>,
        /// The focus moves to this element at this time.
        focus_moves: RefCell<Option<(Duration, u32)>>,
        /// Secure Input comes on at this time.
        secure_from: RefCell<Option<Duration>>,
        /// The element answers no question until this time (a tree that
        /// came, whose elements aren't filled in yet).
        silent_until: Cell<Duration>,
    }

    impl Fake {
        fn state(&self) -> &RequestState {
            self.state.get_or_init(|| {
                let held = self.held_elsewhere.clone();
                RequestState::new(
                    SwitchedOn::new(None),
                    Box::new(move |_| held.load(std::sync::atomic::Ordering::SeqCst)),
                )
            })
        }
        fn app(id: &str, pid: i32) -> Self {
            let fake = Self::default();
            *fake.front.borrow_mut() = Some(FrontApp {
                id: id.into(),
                name: format!(" {} ", id.rsplit('.').next().unwrap()),
                pid,
            });
            fake
        }
        fn with(self, id: u32, node: Node) -> Self {
            self.nodes.borrow_mut().insert(id, node);
            self
        }
        fn focused_on(self, id: u32) -> Self {
            *self.focus.borrow_mut() = Some(id);
            self
        }
        fn silent(&self) -> bool {
            self.clock.get() < self.silent_until.get()
        }
        fn front(&self) -> FrontApp {
            self.front.borrow().clone().unwrap()
        }
        fn selecting(self, text: &str) -> Self {
            self.with(
                1,
                Node {
                    selected: Some(text.into()),
                    ..Node::default()
                },
            )
            .focused_on(1)
        }
    }

    impl SelectionPlatform for Fake {
        type Element = El;
        type Saved = ();
        fn front_app(&self) -> Option<FrontApp> {
            if self.hang_front.get() {
                std::thread::sleep(Duration::from_secs(30));
            }
            if let Some((at, other)) = self.other_front.borrow().clone() {
                if self.clock.get() >= at {
                    return Some(other);
                }
            }
            self.front.borrow().clone()
        }
        fn secure_input(&self) -> bool {
            self.asked_secure.set(true);
            let from = *self.secure_from.borrow();
            self.secure_input.get() || from.is_some_and(|at| self.clock.get() >= at)
        }
        fn focused_element(&self, pid: i32) -> Option<El> {
            self.focus_asked.borrow_mut().push(pid);
            if let (Some(after), Some(asked)) = (self.tree_after.get(), self.asked_at.get()) {
                if self.clock.get() < asked + after {
                    return None;
                }
            }
            if let Some((at, id)) = *self.focus_moves.borrow() {
                if self.clock.get() >= at {
                    return Some(El(id));
                }
            }
            self.focus.borrow().map(El)
        }
        fn ask_for_tree(&self, pid: i32, enhanced: bool) {
            self.asked.borrow_mut().push((pid, enhanced));
            if self.asked_at.get().is_none() {
                self.asked_at.set(Some(self.clock.get()));
            }
            let after = *self.focus_after_asking.borrow();
            if let Some(id) = after {
                *self.focus.borrow_mut() = Some(id);
            }
        }
        fn reset_enhanced(&self, pid: i32) {
            self.reset.borrow_mut().push(pid);
        }
        fn role(&self, e: &El) -> Option<String> {
            self.nodes.borrow().get(&e.0)?.role.map(str::to_string)
        }
        fn subrole(&self, _: &El) -> Option<String> {
            None
        }
        fn parent(&self, e: &El) -> Option<El> {
            self.nodes.borrow().get(&e.0)?.parent.map(El)
        }
        fn selected_text(&self, e: &El) -> Option<String> {
            self.text_asked.borrow_mut().push(e.0);
            if self.silent() {
                return None;
            }
            let selected = self.nodes.borrow().get(&e.0)?.selected.clone()?;
            Some(if self.clock.get() < self.text_from.get() {
                String::new()
            } else {
                selected
            })
        }
        fn marker_text(&self, e: &El) -> Option<String> {
            if self.silent() {
                return None;
            }
            self.nodes.borrow().get(&e.0)?.markers.clone()
        }
        fn selected_range(&self, e: &El) -> Option<TextRange> {
            if self.silent() {
                return None;
            }
            self.nodes.borrow().get(&e.0)?.range
        }
        fn same_element(&self, a: &El, b: &El) -> bool {
            a == b
        }
        fn is_editable(&self, _: &El) -> bool {
            false
        }
        fn set_range(&self, _: &El, _: TextRange) -> bool {
            self.forbidden.set(self.forbidden.get() + 1);
            false
        }
        fn collapse_markers(&self, _: &El) -> bool {
            self.forbidden.set(self.forbidden.get() + 1);
            false
        }
        fn modifiers_held(&self) -> bool {
            self.forbidden.set(self.forbidden.get() + 1);
            false
        }
        fn with_paste_lock(&self, _: &mut dyn FnMut()) -> bool {
            self.forbidden.set(self.forbidden.get() + 1);
            false
        }
        fn clipboard_count(&self) -> i64 {
            self.forbidden.set(self.forbidden.get() + 1);
            0
        }
        fn save_clipboard(&self) -> Option<()> {
            self.forbidden.set(self.forbidden.get() + 1);
            None
        }
        fn restore_clipboard(&self, _: ()) {
            self.forbidden.set(self.forbidden.get() + 1);
        }
        fn clipboard_text(&self) -> Option<String> {
            self.forbidden.set(self.forbidden.get() + 1);
            Some("the clipboard".into())
        }
        fn copy_fallback(&self) -> bool {
            // The copy is allowed here, so that a path that asked would use it.
            true
        }
        fn press_copy(&self) -> bool {
            self.forbidden.set(self.forbidden.get() + 1);
            true
        }
        fn press_right_arrow(&self) -> bool {
            self.forbidden.set(self.forbidden.get() + 1);
            true
        }
        fn pause(&self, duration: Duration) {
            self.clock.set(self.clock.get() + duration);
        }
        fn window_title(&self, _: i32) -> Option<String> {
            self.title.borrow().clone()
        }
    }

    const OWN: i32 = 1;

    fn read(fake: &Fake) -> SelectionAnswer {
        read_with(fake, &[], true)
    }

    fn read_with(fake: &Fake, excluded: &[String], granted: bool) -> SelectionAnswer {
        let answer = read_on_request(
            fake,
            &RequestRules {
                own_pid: OWN,
                excluded,
                accessibility_granted: granted,
            },
            fake.state(),
            &|| fake.waited.set(fake.waited.get() + 1),
        );
        assert_eq!(
            fake.forbidden.get(),
            0,
            "a copy, a key or the clipboard was used"
        );
        answer
    }

    fn text_of(answer: SelectionAnswer) -> NewPiece {
        match answer {
            SelectionAnswer::Text(piece) => piece,
            other => panic!("expected a text, got {other:?}"),
        }
    }

    fn none(reason: NoSelection) -> SelectionAnswer {
        SelectionAnswer::None(reason)
    }

    #[test]
    fn the_selected_text_comes_with_its_application() {
        let fake = Fake::app("com.apple.TextEdit", 7).selecting("hello");
        let piece = text_of(read(&fake));
        assert_eq!(piece.text, "hello");
        assert_eq!(piece.app_id.as_deref(), Some("com.apple.TextEdit"));
        assert_eq!(piece.app_name.as_deref(), Some("TextEdit"));
        assert_eq!(piece.window_title, None);
    }

    #[test]
    fn the_window_title_comes_along_when_it_is_known() {
        let fake = Fake::app("com.apple.TextEdit", 7).selecting("hello");
        *fake.title.borrow_mut() = Some("Notes.txt".into());
        assert_eq!(
            text_of(read(&fake)).window_title.as_deref(),
            Some("Notes.txt")
        );
    }

    #[test]
    fn the_text_markers_are_the_second_way() {
        let fake = Fake::app("com.apple.Safari", 7)
            .with(
                1,
                Node {
                    markers: Some("from markers".into()),
                    ..Node::default()
                },
            )
            .focused_on(1);
        assert_eq!(text_of(read(&fake)).text, "from markers");
    }

    #[test]
    fn the_markers_of_the_web_area_above_are_the_third_way() {
        let fake = Fake::app("com.apple.Safari", 7)
            .with(
                1,
                Node {
                    parent: Some(2),
                    selected: Some(String::new()),
                    ..Node::default()
                },
            )
            .with(
                2,
                Node {
                    role: Some("AXWebArea"),
                    markers: Some("page text".into()),
                    ..Node::default()
                },
            )
            .focused_on(1);
        assert_eq!(text_of(read(&fake)).text, "page text");
    }

    #[test]
    fn an_application_without_a_focused_element_is_asked_for_its_tree() {
        let fake = Fake::app("org.whispersystems.signal-desktop", 7).with(
            1,
            Node {
                selected: Some("electron text".into()),
                ..Node::default()
            },
        );
        *fake.focus_after_asking.borrow_mut() = Some(1);
        assert_eq!(text_of(read(&fake)).text, "electron text");
        assert_eq!(*fake.asked.borrow(), vec![(7, false)]);
        assert!(fake.reset.borrow().is_empty());
    }

    #[test]
    fn a_chromium_browser_is_asked_enhanced_and_gets_the_flag_back() {
        let fake = Fake::app("com.google.Chrome", 9).with(
            1,
            Node {
                selected: Some("page".into()),
                ..Node::default()
            },
        );
        *fake.focus_after_asking.borrow_mut() = Some(1);
        assert_eq!(text_of(read(&fake)).text, "page");
        assert_eq!(*fake.asked.borrow(), vec![(9, true)]);
        assert_eq!(*fake.reset.borrow(), vec![9]);
    }

    #[test]
    fn nothing_selected_when_the_application_answers_empty() {
        for node in [
            Node {
                selected: Some(String::new()),
                ..Node::default()
            },
            Node {
                selected: Some(" \n\t ".into()),
                ..Node::default()
            },
            Node {
                range: Some(TextRange {
                    location: 3,
                    length: 0,
                }),
                ..Node::default()
            },
            Node {
                markers: Some(String::new()),
                ..Node::default()
            },
        ] {
            let fake = Fake::app("com.apple.TextEdit", 7)
                .with(1, node)
                .focused_on(1);
            assert_eq!(read(&fake), none(NoSelection::NothingSelected));
        }
    }

    #[test]
    fn not_given_away_when_the_application_answers_nothing() {
        // The element exists and answers none of the questions.
        let fake = Fake::app("com.apple.Terminal", 7)
            .with(1, Node::default())
            .focused_on(1);
        assert_eq!(read(&fake), none(NoSelection::NotGivenAway));
        // No focused element, even after its tree was asked for.
        let fake = Fake::app("com.example.Silent", 7);
        assert_eq!(read(&fake), none(NoSelection::NotGivenAway));
        assert_eq!(fake.asked.borrow().len(), 1);
        // No application in front.
        let fake = Fake::default();
        assert_eq!(read(&fake), none(NoSelection::NotGivenAway));
    }

    #[test]
    fn an_excluded_application_is_not_read() {
        let fake = Fake::app("com.apple.TextEdit", 7).selecting("hello");
        let excluded = vec!["com.apple.TextEdit".to_string()];
        assert_eq!(
            read_with(&fake, &excluded, true),
            none(NoSelection::ExcludedApp)
        );
        // An excluded application is not even looked into.
        assert!(fake.asked.borrow().is_empty());
    }

    #[test]
    fn a_password_field_and_secure_input_are_secret() {
        let fake = Fake::app("com.apple.Safari", 7)
            .with(
                1,
                Node {
                    role: Some("AXSecureTextField"),
                    selected: Some("hunter2".into()),
                    ..Node::default()
                },
            )
            .focused_on(1);
        assert_eq!(read(&fake), none(NoSelection::SecretField));
        let fake = Fake::app("com.apple.TextEdit", 7).selecting("hello");
        fake.secure_input.set(true);
        assert_eq!(read(&fake), none(NoSelection::SecretField));
    }

    #[test]
    fn our_own_application_is_not_read() {
        let fake = Fake::app("net.yaccob.danywhere", OWN).selecting("hello");
        assert_eq!(read(&fake), none(NoSelection::OwnApp));
    }

    #[test]
    fn without_accessibility_nothing_is_asked() {
        let fake = Fake::app("com.apple.TextEdit", 7).selecting("hello");
        assert_eq!(
            read_with(&fake, &[], false),
            none(NoSelection::NoAccessibility)
        );
        assert!(fake.asked.borrow().is_empty() && !fake.asked_secure.get());
    }

    #[test]
    fn the_order_of_the_reasons_is_fixed() {
        let excluded = vec!["com.apple.TextEdit".to_string()];
        // Excluded before Secure Input.
        let fake = Fake::app("com.apple.TextEdit", 7).selecting("x");
        fake.secure_input.set(true);
        assert_eq!(
            read_with(&fake, &excluded, true),
            none(NoSelection::ExcludedApp)
        );
        // Our own application before excluded.
        let fake = Fake::app("com.apple.TextEdit", OWN).selecting("x");
        assert_eq!(read_with(&fake, &excluded, true), none(NoSelection::OwnApp));
        // No Accessibility before everything.
        let fake = Fake::app("com.apple.TextEdit", OWN).selecting("x");
        fake.secure_input.set(true);
        assert_eq!(
            read_with(&fake, &excluded, false),
            none(NoSelection::NoAccessibility)
        );
        // Secure Input before a password field's emptiness.
        let fake = Fake::app("com.apple.TextEdit", 7)
            .with(1, Node::default())
            .focused_on(1);
        fake.secure_input.set(true);
        assert_eq!(read(&fake), none(NoSelection::SecretField));
    }

    #[test]
    fn the_text_comes_back_whole_and_unchanged() {
        let big = "ä".repeat(200_000);
        let breaks = " \r\n\r\u{2028}\u{2029}\n\n\u{85} lines\u{b}\u{c} ";
        let texts = [
            big,
            breaks.to_string(),
            "🙂 👨‍👩‍👧 🇩🇪 e\u{301}".to_string(),
            "שלום עולם \u{200f}مرحبا\u{202e} abc".to_string(),
            "  padded  ".to_string(),
        ];
        for text in texts {
            let fake = Fake::app("com.apple.TextEdit", 7).selecting(&text);
            assert_eq!(text_of(read(&fake)).text, text);
        }
    }

    fn shared_state() -> Arc<RequestState> {
        Arc::new(RequestState::new(
            SwitchedOn::new(None),
            Box::new(|_| false),
        ))
    }

    fn hung_answer(limit: Duration) -> (SelectionAnswer, Duration) {
        let started = Instant::now();
        let answer = read_within(
            || {
                let fake = Fake::app("com.apple.TextEdit", 7).selecting("x");
                fake.hang_front.set(true);
                fake
            },
            shared_state(),
            (OWN, vec![], true),
            limit,
            &|| {},
        );
        (answer, started.elapsed())
    }

    #[test]
    fn an_application_that_never_answers_ends_the_call_at_its_limit() {
        let limit = Duration::from_millis(100);
        let (answer, took) = hung_answer(limit);
        assert_eq!(answer, none(NoSelection::NotGivenAway));
        // Far before the fake's 30 s hang; the bound leaves a busy machine room.
        assert!(took < limit + Duration::from_secs(1), "{took:?}");
    }

    #[test]
    fn the_limit_leaves_room_below_the_cores_answer_limit() {
        // The timer may wake late under load (measured up to 150 ms).
        assert!(
            ANSWER_LIMIT + Duration::from_millis(150)
                < Duration::from_millis(danywhere_core::selection_request::ANSWER_LIMIT_MS)
        );
    }

    #[test]
    #[ignore = "real 6.3 s wait; run by hand to see the measured time"]
    fn measure_the_real_limit_of_a_hung_application() {
        let (answer, took) = hung_answer(ANSWER_LIMIT);
        eprintln!("hung application: answered after {took:?}");
        assert_eq!(answer, none(NoSelection::NotGivenAway));
    }

    #[test]
    fn an_answering_application_is_read_fast_through_the_thread() {
        let started = Instant::now();
        let answer = read_within(
            || Fake::app("com.apple.TextEdit", 7).selecting("quick"),
            shared_state(),
            (OWN, vec![], true),
            ANSWER_LIMIT,
            &|| panic!("no wait"),
        );
        assert_eq!(text_of(answer).text, "quick");
        assert!(started.elapsed() < ANSWER_LIMIT);
    }

    // --- A tree or a selection that comes late (browsers) ----------------

    const SECOND: Duration = Duration::from_secs(1);

    /// Chrome, whose tree exists `after` the first ask, with `text`
    /// selected.
    fn late_chrome(after: Option<Duration>, text: &str) -> Fake {
        let fake = Fake::app("com.google.Chrome", 9).with(
            1,
            Node {
                selected: Some(text.into()),
                ..Node::default()
            },
        );
        *fake.focus_after_asking.borrow_mut() = Some(1);
        match after {
            Some(after) => fake.tree_after.set(Some(after)),
            // Never: no focused element at all.
            None => *fake.focus_after_asking.borrow_mut() = None,
        }
        fake
    }

    #[test]
    fn a_tree_that_comes_late_is_waited_for_at_the_first_press() {
        for millis in [300, 1000, 2000, 4000] {
            let fake = late_chrome(Some(Duration::from_millis(millis)), "page text");
            assert_eq!(
                read(&fake),
                SelectionAnswer::Text(NewPiece {
                    text: "page text".into(),
                    app_name: Some("Chrome".into()),
                    app_id: Some("com.google.Chrome".into()),
                    window_title: None,
                }),
                "tree after {millis} ms"
            );
            assert_eq!(*fake.asked.borrow(), vec![(9, true)], "{millis} ms");
            assert_eq!(*fake.reset.borrow(), vec![9], "{millis} ms: flag back off");
        }
    }

    #[test]
    fn a_tree_that_never_comes_ends_within_the_limit_with_the_flag_back_off() {
        let fake = late_chrome(None, "page text");
        assert_eq!(read(&fake), none(NoSelection::NotGivenAway));
        assert_eq!(*fake.reset.borrow(), vec![9]);
        assert!(fake.clock.get() <= ANSWER_LIMIT, "{:?}", fake.clock.get());
    }

    #[test]
    fn an_empty_answer_of_a_first_ask_is_asked_again_until_the_text_comes() {
        let fake = Fake::app("com.apple.Safari", 7).selecting("fresh page");
        fake.text_from.set(Duration::from_millis(400));
        assert_eq!(text_of(read(&fake)).text, "fresh page");
        assert!(fake.clock.get() < SECOND, "{:?}", fake.clock.get());
    }

    #[test]
    fn an_empty_answer_that_stays_says_nothing_selected_within_a_second() {
        let fake = Fake::app("com.apple.Safari", 7).selecting("");
        assert_eq!(read(&fake), none(NoSelection::NothingSelected));
        assert!(fake.clock.get() <= SECOND, "{:?}", fake.clock.get());
    }

    #[test]
    fn nothing_of_an_application_that_came_to_the_front_meanwhile_is_taken() {
        let fake = late_chrome(Some(SECOND), "chrome text");
        *fake.other_front.borrow_mut() = Some((
            Duration::from_millis(500),
            FrontApp {
                id: "com.apple.TextEdit".into(),
                name: "TextEdit".into(),
                pid: 12,
            },
        ));
        assert_eq!(read(&fake), none(NoSelection::AppChanged));
        assert!(!fake.focus_asked.borrow().contains(&12));
        assert_eq!(*fake.reset.borrow(), vec![9], "the flag back off");
    }

    #[test]
    fn a_password_field_whose_tree_comes_late_is_not_read() {
        let fake = late_chrome(Some(SECOND), "hunter2");
        fake.nodes.borrow_mut().get_mut(&1).unwrap().role = Some("AXSecureTextField");
        assert_eq!(read(&fake), none(NoSelection::SecretField));
        assert!(fake.text_asked.borrow().is_empty());
        assert_eq!(*fake.reset.borrow(), vec![9]);
    }

    #[test]
    fn a_known_application_says_nothing_selected_within_half_a_second() {
        let fake = Fake::app("com.apple.Safari", 7).selecting("");
        assert_eq!(read(&fake), none(NoSelection::NothingSelected));
        let first = fake.clock.get();
        assert!(first > Duration::ZERO, "the first ask was asked again");
        let said = fake.waited.get();
        assert_eq!(read(&fake), none(NoSelection::NothingSelected));
        let second = fake.clock.get() - first;
        assert!(second <= Duration::from_millis(500), "{second:?}");
        assert_eq!(fake.waited.get(), said, "a short wait isn't said");
    }

    // A page loaded anew in a browser read before: its first answer is
    // empty for a moment, in the same process.
    #[test]
    fn a_page_loaded_anew_in_a_known_browser_gives_its_text_at_the_first_press() {
        let fake = Fake::app("com.apple.Safari", 7).selecting("first page");
        assert_eq!(text_of(read(&fake)).text, "first page");
        fake.nodes.borrow_mut().get_mut(&1).unwrap().selected = Some("new page".into());
        fake.text_from
            .set(fake.clock.get() + Duration::from_millis(300));
        assert_eq!(text_of(read(&fake)).text, "new page");
    }

    #[test]
    fn an_element_that_answers_nothing_yet_once_the_tree_came_is_asked_again() {
        let fake = late_chrome(Some(Duration::from_secs(2)), "page text");
        fake.silent_until.set(Duration::from_millis(2300));
        assert_eq!(text_of(read(&fake)).text, "page text");
        assert_eq!(*fake.reset.borrow(), vec![9], "the flag back off");
        // The same in a browser read before, whose element is silent for a
        // moment after a new page.
        let fake = Fake::app("com.apple.Safari", 7).selecting("first page");
        assert_eq!(text_of(read(&fake)).text, "first page");
        fake.silent_until
            .set(fake.clock.get() + Duration::from_millis(300));
        assert_eq!(text_of(read(&fake)).text, "first page");
    }

    #[test]
    fn an_element_that_stays_silent_is_still_not_given_away() {
        let fake = late_chrome(Some(SECOND), "page text");
        fake.silent_until.set(Duration::from_secs(60));
        assert_eq!(read(&fake), none(NoSelection::NotGivenAway));
        assert!(
            fake.clock.get() <= patience::READ_LIMIT,
            "{:?}",
            fake.clock.get()
        );
    }

    #[test]
    fn read_before_is_not_noted_after_another_application_or_a_password_field() {
        // Another application came to the front during the second look.
        let fake = Fake::app("com.apple.Safari", 7).selecting("");
        *fake.other_front.borrow_mut() = Some((
            Duration::from_millis(200),
            FrontApp {
                id: "com.apple.TextEdit".into(),
                name: "TextEdit".into(),
                pid: 12,
            },
        ));
        assert_eq!(read(&fake), none(NoSelection::AppChanged));
        assert_eq!(fake.state().known(&fake.front()), Known::New);
        // A password field took the focus.
        let fake = Fake::app("com.apple.Safari", 7).selecting("").with(
            2,
            Node {
                role: Some("AXSecureTextField"),
                selected: Some("hunter2".into()),
                ..Node::default()
            },
        );
        *fake.focus_moves.borrow_mut() = Some((Duration::from_millis(200), 2));
        assert_eq!(read(&fake), none(NoSelection::SecretField));
        assert_eq!(fake.state().known(&fake.front()), Known::New);
        // Secure Input came on.
        let fake = Fake::app("com.apple.Safari", 7).selecting("");
        *fake.secure_from.borrow_mut() = Some(Duration::from_millis(200));
        assert_eq!(read(&fake), none(NoSelection::SecretField));
        assert_eq!(fake.state().known(&fake.front()), Known::New);
        // An empty answer that stayed is noted.
        let fake = Fake::app("com.apple.Safari", 7).selecting("");
        assert_eq!(read(&fake), none(NoSelection::NothingSelected));
        assert_eq!(fake.state().known(&fake.front()), Known::Read);
    }

    #[test]
    fn the_wait_after_a_first_empty_answer_is_said_once() {
        let fake = Fake::app("com.apple.Safari", 7).selecting("");
        assert_eq!(read(&fake), none(NoSelection::NothingSelected));
        assert_eq!(fake.waited.get(), 1, "the second's wait was said");
        // A tree waited for and then an empty answer: said once.
        let fake = late_chrome(Some(SECOND), "");
        assert_eq!(read(&fake), none(NoSelection::NothingSelected));
        assert_eq!(fake.waited.get(), 1);
    }

    #[test]
    fn the_wait_after_a_first_empty_answer_is_said_through_the_thread() {
        let said = Cell::new(0);
        let answer = read_within(
            || {
                let fake = Fake::app("com.apple.Safari", 7).selecting("fresh page");
                fake.text_from.set(Duration::from_millis(400));
                fake
            },
            shared_state(),
            (OWN, vec![], true),
            ANSWER_LIMIT,
            &|| said.set(said.get() + 1),
        );
        assert_eq!(text_of(answer).text, "fresh page");
        assert_eq!(said.get(), 1);
    }

    #[test]
    fn a_second_press_in_a_browser_that_gave_its_tree_reads_at_once() {
        let fake = late_chrome(Some(Duration::from_secs(2)), "page text");
        assert_eq!(text_of(read(&fake)).text, "page text");
        assert_eq!(fake.waited.get(), 1, "the wait for the tree was said");
        let after_first = fake.clock.get();
        assert_eq!(text_of(read(&fake)).text, "page text");
        assert_eq!(fake.clock.get(), after_first);
        assert_eq!(fake.asked.borrow().len(), 1, "asked for its tree once");
        assert_eq!(fake.waited.get(), 1);
    }

    #[test]
    fn a_browser_that_gave_no_tree_holds_the_next_press_up_for_a_second_only() {
        let fake = late_chrome(None, "page text");
        assert_eq!(read(&fake), none(NoSelection::NotGivenAway));
        let first = fake.clock.get();
        assert!(first >= patience::TREE_WAIT, "{first:?}");
        assert_eq!(read(&fake), none(NoSelection::NotGivenAway));
        assert!(fake.clock.get() - first <= patience::TREE_WAIT_AFTER_NONE);
        assert_eq!(*fake.reset.borrow(), vec![9, 9], "off again each time");
    }

    #[test]
    fn a_password_field_that_takes_the_focus_while_asked_again_is_not_read() {
        let fake = Fake::app("com.apple.Safari", 7).selecting("").with(
            2,
            Node {
                role: Some("AXSecureTextField"),
                selected: Some("hunter2".into()),
                ..Node::default()
            },
        );
        *fake.focus_moves.borrow_mut() = Some((Duration::from_millis(200), 2));
        assert_eq!(read(&fake), none(NoSelection::SecretField));
        assert!(
            !fake.text_asked.borrow().contains(&2),
            "the field wasn't read"
        );
        // Secure Input coming on meanwhile ends it the same way.
        let fake = Fake::app("com.apple.Safari", 7).selecting("");
        *fake.secure_from.borrow_mut() = Some(Duration::from_millis(200));
        assert_eq!(read(&fake), none(NoSelection::SecretField));
    }

    #[test]
    fn a_flag_a_dictation_holds_stays_on_for_it() {
        let fake = late_chrome(Some(SECOND), "page text");
        fake.held_elsewhere
            .store(true, std::sync::atomic::Ordering::SeqCst);
        assert_eq!(text_of(read(&fake)).text, "page text");
        assert!(fake.reset.borrow().is_empty());
        assert!(!fake.state().switched.any(), "no longer the request's");
    }

    #[test]
    fn once_the_app_ends_no_request_switches_the_flag_on() {
        let fake = late_chrome(Some(SECOND), "page text");
        fake.state().switched.put_back(&|_| None, &|_| {}, true);
        assert_eq!(read(&fake), none(NoSelection::NotGivenAway));
        assert!(
            fake.asked.borrow().is_empty(),
            "not asked once the app ends"
        );
        assert!(fake.reset.borrow().is_empty());
    }

    #[test]
    fn a_wait_is_said_through_the_thread_and_the_text_still_comes() {
        let said = Cell::new(0);
        let answer = read_within(
            || late_chrome(Some(Duration::from_millis(300)), "page text"),
            shared_state(),
            (OWN, vec![], true),
            ANSWER_LIMIT,
            &|| said.set(said.get() + 1),
        );
        assert_eq!(text_of(answer).text, "page text");
        assert_eq!(said.get(), 1);
    }

    #[test]
    fn no_slow_way_copies_presses_a_key_or_touches_the_clipboard() {
        // `read` fails on any of them; every slow way once more, together.
        let late = late_chrome(Some(Duration::from_secs(4)), "x");
        read(&late);
        let never = late_chrome(None, "x");
        read(&never);
        let empty = Fake::app("com.apple.Safari", 7).selecting("");
        read(&empty);
        let turning = Fake::app("com.apple.Safari", 7).selecting("y");
        turning.text_from.set(Duration::from_millis(400));
        read(&turning);
        for fake in [late, never, empty, turning] {
            assert_eq!(fake.forbidden.get(), 0);
        }
    }

    #[test]
    fn the_probe_names_each_way_and_when_but_never_the_text() {
        let secret = "wombat secret words";
        let fake = late_chrome(Some(Duration::from_millis(700)), secret);
        fake.text_from.set(Duration::from_millis(900));
        let lines = probe::probe(&fake);
        let all = lines.join("\n");
        assert!(!all.contains("wombat") && !all.contains("secret"), "{all}");
        assert!(all.contains("asking for the tree"), "{all}");
        assert!(all.contains("focused element: came"), "{all}");
        assert!(
            all.contains("AXSelectedText: text of 0 characters"),
            "{all}"
        );
        assert!(
            all.contains(&format!(
                "AXSelectedText: text of {} characters",
                secret.len()
            )),
            "{all}"
        );
        assert!(all.contains("switched back off"), "{all}");
        assert_eq!(*fake.reset.borrow(), vec![9]);
        assert_eq!(fake.forbidden.get(), 0);
        // A password field is named, not read.
        let fake = late_chrome(Some(SECOND), "hunter2");
        fake.nodes.borrow_mut().get_mut(&1).unwrap().role = Some("AXSecureTextField");
        assert!(probe::probe(&fake).join("\n").contains("password field"));
        assert!(fake.text_asked.borrow().is_empty());
    }
}
