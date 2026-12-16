//! DanyWhere: the selection of the application in front, read on request
//! for the collected context (`danywhere_core::selection_request`), without
//! the platform: the order of the checks and of the ways to read, over a
//! [`SelectionPlatform`] that tests replace. No `cfg` here.
//!
//! Through Accessibility only: the application's selected text, its text
//! markers and, where it has no focused element, its accessibility tree
//! asked for (`AXManualAccessibility`, and `AXEnhancedUserInterface` for
//! Chromium browsers, which is switched off again afterwards). Nothing here
//! presses a key, copies, waits for a modifier key or touches the clipboard,
//! whatever [`SelectionPlatform::copy_fallback`] says. The text goes out
//! whole and exactly as the application gave it: no limit, no trimming.
//!
//! The checks, in this order, each ending the read with its reason:
//! Accessibility not granted, no application in front (not given away),
//! DanyWhere itself, an excluded application, Secure Input, then the
//! focused element (none in time: not given away), a password field, and the
//! selection. An application that answers with an empty or white-space-only
//! selection says "nothing selected"; one that answers nothing at all says
//! "not given away" (see `danywhere_core::selection_request`).
//!
//! Time: an application that answers is read within 500 ms; the wait for a
//! tree is cut at [`TREE_LIMIT`], and [`read_within`] ends the whole call at
//! [`ANSWER_LIMIT`] whatever a hung application does.

use std::sync::mpsc;
use std::time::{Duration, Instant};

use danywhere_core::context_collection::NewPiece;
use danywhere_core::dictation_context;
use danywhere_core::selection_request::{NoSelection, SelectionAnswer};

use super::reader::{
    is_secure, look_up, FrontApp, Lookup, SelectionPlatform, CHROMIUM_BROWSERS, TREE_PAUSE,
};

/// The wait for the reading thread. The call is to end within
/// `danywhere_core::selection_request::ANSWER_LIMIT_MS` (2.5 s); the timer
/// was measured to wake up to 150 ms late under load, hence 2.3 s.
pub const ANSWER_LIMIT: Duration = Duration::from_millis(2300);
/// How long an application's tree is waited for, so that the call ends by
/// itself before [`ANSWER_LIMIT`].
const TREE_LIMIT: Duration = Duration::from_millis(1800);

/// What a request follows.
pub struct RequestRules<'a> {
    /// DanyWhere's own process: never read.
    pub own_pid: i32,
    /// The excluded applications.
    pub excluded: &'a [String],
    /// DanyWhere may read other applications.
    pub accessibility_granted: bool,
}

/// The selection as `rules` allow, with `platform`.
pub fn read_on_request<P: SelectionPlatform>(
    platform: &P,
    rules: &RequestRules,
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
    let (element, enhanced) = focused(platform, &front);
    let answer = match element {
        None => no(NotGivenAway),
        Some(element) if is_secure(platform, &element) => no(SecretField),
        Some(element) => match look_up(platform, &element) {
            Lookup::Found { text, .. } => {
                let name = dictation_context::clean_app_name(&front.name);
                let window_title = platform
                    .window_title(front.pid)
                    .and_then(|raw| dictation_context::clean_window_title(&raw, &name));
                SelectionAnswer::Text(NewPiece {
                    text,
                    app_name: Some(name),
                    app_id: Some(front.id.clone()),
                    window_title,
                })
            }
            Lookup::Empty => no(NothingSelected),
            Lookup::NoAnswer => no(NotGivenAway),
        },
    };
    if enhanced {
        platform.reset_enhanced(front.pid);
    }
    answer
}

/// The focused element of `front`; without one, the application is asked
/// for its tree and then asked again until [`TREE_LIMIT`]. Whether
/// `AXEnhancedUserInterface` was switched on, to be switched off again.
fn focused<P: SelectionPlatform>(platform: &P, front: &FrontApp) -> (Option<P::Element>, bool) {
    if let Some(element) = platform.focused_element(front.pid) {
        return (Some(element), false);
    }
    let enhanced = CHROMIUM_BROWSERS
        .iter()
        .any(|id| id.eq_ignore_ascii_case(&front.id));
    platform.ask_for_tree(front.pid, enhanced);
    let started = Instant::now();
    let polls = (TREE_LIMIT.as_millis() / TREE_PAUSE.as_millis()) as usize;
    for _ in 0..polls {
        if started.elapsed() >= TREE_LIMIT {
            break;
        }
        platform.pause(TREE_PAUSE);
        if let Some(element) = platform.focused_element(front.pid) {
            return (Some(element), enhanced);
        }
    }
    (None, enhanced)
}

/// [`read_on_request`] on a thread of its own with a platform `make` builds
/// there, given up on after `limit`: an application that never answers
/// leaves the thread behind and the answer is "not given away".
pub fn read_within<P, M>(
    make: M,
    own_pid: i32,
    excluded: Vec<String>,
    accessibility_granted: bool,
    limit: Duration,
) -> SelectionAnswer
where
    P: SelectionPlatform,
    M: FnOnce() -> P + Send + 'static,
{
    let (send, receive) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("selection-request".into())
        .spawn(move || {
            let platform = make();
            let answer = read_on_request(
                &platform,
                &RequestRules {
                    own_pid,
                    excluded: &excluded,
                    accessibility_granted,
                },
            );
            let _ = send.send(answer);
        });
    if let Err(error) = spawned {
        log::warn!("Could not start the selection request: {error}");
        return SelectionAnswer::None(NoSelection::NotGivenAway);
    }
    receive
        .recv_timeout(limit)
        .unwrap_or(SelectionAnswer::None(NoSelection::NotGivenAway))
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::text_selection::TextRange;
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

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
    }

    impl Fake {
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
            self.secure_input.get()
        }
        fn focused_element(&self, pid: i32) -> Option<El> {
            self.focus_asked.borrow_mut().push(pid);
            if let (Some(after), Some(asked)) = (self.tree_after.get(), self.asked_at.get()) {
                if self.clock.get() < asked + after {
                    return None;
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
            let selected = self.nodes.borrow().get(&e.0)?.selected.clone()?;
            Some(if self.clock.get() < self.text_from.get() {
                String::new()
            } else {
                selected
            })
        }
        fn marker_text(&self, e: &El) -> Option<String> {
            self.nodes.borrow().get(&e.0)?.markers.clone()
        }
        fn selected_range(&self, e: &El) -> Option<TextRange> {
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

    fn hung_answer(limit: Duration) -> (SelectionAnswer, Duration) {
        let started = Instant::now();
        let answer = read_within(
            || {
                let fake = Fake::app("com.apple.TextEdit", 7).selecting("x");
                fake.hang_front.set(true);
                fake
            },
            OWN,
            vec![],
            true,
            limit,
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
    #[ignore = "real 2.3 s wait; run by hand to see the measured time"]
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
            OWN,
            vec![],
            true,
            ANSWER_LIMIT,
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
        let answer = read(&fake);
        assert!(!matches!(answer, SelectionAnswer::Text(_)), "{answer:?}");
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
}
