//! A dictation's text delivered by steps in a freer order, through the
//! flow's own ports (`Deliver`): the calls that reach them, in their order,
//! for each order of the card's goal and each failure at each place.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use super::{deliver_by_steps, ByStepsOutcome};
use crate::append_text::AppendKey;
use crate::delivery::InsertionContext;
use crate::dictation_context::FrontCapture;
use crate::dictation_flow::ports::{Deliver, Session};
use crate::dictation_flow::{Delivered, DictationInputSource};
use crate::dictation_key_inserts::ClipboardReason;
use crate::end_run::{plan, Plan};
use crate::insertion::testing::{inserted, FakeInputMethod, ImCall};
use crate::insertion::{InputMethod, InsertFailure, Inserted, PasteOutcome};
use crate::own_keys::{After, FrontWindow};
use crate::profile_redo::ForInsert;
use crate::profile_redo::Working;
use crate::profiles::ProfileValues;
use crate::settings::AppSettings;
use crate::transcription_coordinator::FlowStep;
use crate::typed_keys::TypedKeys;
use crate::workflow::{Action, Step};

mod next_dictation;

/// The flow's ports as far as a delivery uses them: every call as words.
struct Ports {
    calls: Arc<Mutex<Vec<String>>>,
    input_method: Arc<dyn InputMethod>,
    paste: RefCell<VecDeque<Result<PasteOutcome, String>>>,
    appends: RefCell<VecDeque<Result<PasteOutcome, String>>>,
    clipboard: Result<(), String>,
    /// What the keys sent without the text went after, one for each call.
    after: RefCell<Vec<After>>,
    /// Escape once this many calls reached the ports.
    cancel_after: Option<usize>,
    waiting_call: Cell<bool>,
    /// "Forward Typed Keys": the keys typed meanwhile, held.
    typed: Option<Arc<dyn TypedKeys>>,
}

impl Ports {
    fn new() -> Self {
        Self::with_input_method(false, inserted())
    }

    fn with_input_method(added: bool, insert: Result<Inserted, InsertFailure>) -> Self {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&calls);
        let input_method = FakeInputMethod::new(added, insert, move |call| {
            if let ImCall::Insert(text) = call {
                record
                    .lock()
                    .unwrap()
                    .push(format!("input method {text:?}"));
            }
        });
        Self {
            calls,
            input_method: Arc::new(input_method),
            paste: RefCell::new(VecDeque::new()),
            appends: RefCell::new(VecDeque::new()),
            clipboard: Ok(()),
            after: RefCell::default(),
            cancel_after: None,
            waiting_call: Cell::new(false),
            typed: None,
        }
    }

    fn push(&self, call: String) {
        self.calls.lock().unwrap().push(call);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }

    fn context(&self) -> InsertionContext {
        InsertionContext {
            service_available: false,
            input_method_added: self.input_method.added(),
            call_waiting: false,
            copy_requested: false,
        }
    }
}

impl Deliver for Ports {
    fn insert_service_available(&self) -> bool {
        false
    }
    fn app_in_front(&self) -> Option<String> {
        None
    }
    fn copies_instead_of_pasting(&self, _session: u64) -> bool {
        false
    }
    fn call_waiting(&self) -> bool {
        false
    }
    fn redo_for_app_in_front(
        &self,
        _entry: &crate::profile_redo::on_its_way::OnItsWay,
        _show: &dyn Fn(Working),
    ) -> Option<ForInsert> {
        unreachable!("a delivery redoes nothing")
    }
    fn apply_hook(&self, text: String) -> impl std::future::Future<Output = String> + Send {
        std::future::ready(text)
    }
    fn paste(
        &self,
        text: String,
        _values: Option<ProfileValues>,
        append_text: &str,
    ) -> Result<PasteOutcome, crate::insertion::InsertError> {
        self.push(format!("paste {text:?} + {append_text:?}"));
        self.paste
            .borrow_mut()
            .pop_front()
            .unwrap_or(Ok(PasteOutcome::Pasted))
            .map_err(Into::into)
    }
    fn paste_append(
        &self,
        _values: Option<ProfileValues>,
        append_text: &str,
        window: Option<FrontWindow>,
        after: After,
    ) -> Result<PasteOutcome, crate::insertion::InsertError> {
        self.after.borrow_mut().push(after);
        let into = if window.is_some() {
            " into the window"
        } else {
            ""
        };
        self.push(format!("paste_append {append_text:?}{into}"));
        self.appends
            .borrow_mut()
            .pop_front()
            .unwrap_or(Ok(PasteOutcome::Pasted))
            .map_err(Into::into)
    }
    fn leave_on_clipboard(&self, text: &str) -> Result<(), String> {
        self.push(format!("leave_on_clipboard {text:?}"));
        self.clipboard.clone()
    }
    fn text_pieces_over(
        &self,
        _used: &crate::context_collection::listing::PiecesUsed<'_>,
        _outcome: crate::context_collection::Outcome,
    ) {
    }
    fn deliver_to_waiting_call(&self, text: &str) -> bool {
        self.push(format!("waiting call {text:?}"));
        self.waiting_call.get()
    }
    fn field_waiting(&self) -> bool {
        false
    }
    fn deliver_to_field(&self, _text: Option<String>) {}
    fn put_on_clipboard_if_requested(&self, _session: u64, _text: &str) -> Option<ClipboardReason> {
        None
    }
    fn input_method(&self) -> Arc<dyn InputMethod> {
        Arc::clone(&self.input_method)
    }
    fn key_window(&self) -> Option<FrontWindow> {
        self.push("key_window".to_string());
        Some(FrontWindow::named("TextEdit"))
    }
    fn insertion_place(&self) -> crate::insertion_place::InsertionPlace {
        crate::insertion_place::InsertionPlace::not_known()
    }
    fn press_keys(
        &self,
        keys: Vec<AppendKey>,
        window: Option<FrontWindow>,
        after: After,
    ) -> Result<(), String> {
        self.after.borrow_mut().push(after);
        let into = if window.is_some() {
            " into the window"
        } else {
            ""
        };
        self.push(format!("press_keys {keys:?}{into}"));
        Ok(())
    }
    fn app_to_restart_for_input_method(&self) -> Option<String> {
        None
    }
    fn typed_keys(&self) -> Option<Arc<dyn TypedKeys>> {
        self.typed.clone()
    }
}

impl Session for Ports {
    fn cancelled(&self) -> bool {
        self.cancel_after
            .is_some_and(|after| self.calls.lock().unwrap().len() >= after)
    }
    fn owns_ui(&self) -> bool {
        true
    }
    fn begin_window_capture(&self, _settings: &AppSettings) {}
    fn take_window(&self) -> FrontCapture {
        unreachable!("a delivery captures no window")
    }
    fn spawn_paste(&self, _run: Box<dyn FnOnce() + Send>) -> std::io::Result<()> {
        unreachable!("a delivery runs on the paste thread")
    }
    fn finished(&self) {}
    fn step(&self, _step: FlowStep) {}
    fn inserting(&self) {}
    fn inserted(&self) {}
    fn warm_up_post_processing(&self) {}
}

fn insert() -> Step {
    Step::of(Action::Insert)
}

fn clipboard() -> Step {
    Step::of(Action::Clipboard)
}

fn key(name: &str) -> Step {
    Step::with_key(Action::SendKey, name)
}

fn text(text: &str) -> Step {
    Step::type_text(text)
}

fn with_accessibility() -> AppSettings {
    crate::settings::get_default_settings()
}

fn without_accessibility() -> AppSettings {
    crate::accessibility_choice::testing::settings_without_accessibility()
}

/// Delivers "Hello" by `steps` with `settings` through `ports`; the end's
/// stored "Append" value is `stored`.
fn deliver(ports: &Ports, settings: &AppSettings, steps: &[Step], stored: &str) -> ByStepsOutcome {
    deliver_plan(ports, settings, &plan(steps).expect("a plan"), stored)
}

fn deliver_plan(
    ports: &Ports,
    settings: &AppSettings,
    plan: &Plan,
    stored: &str,
) -> ByStepsOutcome {
    let mut input_source = DictationInputSource {
        input_method: ports.input_method(),
        hold: None,
    };
    deliver_by_steps(
        ports,
        &mut input_source,
        settings,
        ports.context(),
        "Hello".to_string(),
        None,
        stored,
        plan,
        (1, std::time::Duration::from_secs(20)),
    )
}

fn delivered(outcome: &ByStepsOutcome) -> Result<Delivered, String> {
    outcome.delivered.clone().map_err(|error| error.message)
}

// ---- The freer orders of the card's goal ---------------------------------

#[test]
fn todays_order_is_one_paste_with_the_stored_value() {
    let ports = Ports::new();
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[insert(), text(" "), key("Tab"), key("Enter")],
        r"\s{Tab}{Enter}",
    );
    assert_eq!(ports.calls(), [r#"paste "Hello" + "\\s{Tab}{Enter}""#]);
    assert_eq!(
        delivered(&outcome),
        Ok(Delivered::AsBefore(PasteOutcome::Pasted))
    );
    assert_eq!(outcome.record_append, r"\s{Tab}{Enter}");
}

#[test]
fn a_key_before_the_text() {
    let ports = Ports::new();
    let outcome = deliver(&ports, &with_accessibility(), &[key("Tab"), insert()], "");
    assert_eq!(
        ports.calls(),
        [
            "key_window",
            r#"paste_append "{Tab}" into the window"#,
            r#"paste "Hello" + """#,
        ]
    );
    assert_eq!(
        delivered(&outcome),
        Ok(Delivered::AsBefore(PasteOutcome::Pasted))
    );
    // History keeps what followed the text: nothing; the Tab before it
    // has no place there.
    assert_eq!(outcome.record_append, "");
}

/// The notice of one that isn't sent says that the text is in only where it is.
#[test]
fn a_key_goes_after_the_text_only_once_that_is_in() {
    let on_clipboard = [clipboard(), key("Enter")];
    let only_history = [key("Enter")];
    let before = [key("Tab"), insert()];
    let after = [insert(), key("Tab"), text("Kind regards"), key("Enter")];
    let around = [key("Tab"), insert(), key("Tab"), text("Bye"), key("Enter")];
    let cases: [(&[Step], &[After]); 5] = [
        (&on_clipboard, &[After::Nothing]),
        (&only_history, &[After::Nothing]),
        (&before, &[After::Nothing]),
        (&after, &[After::Text]),
        (&around, &[After::Nothing, After::Text]),
    ];
    for (steps, goes_after) in cases {
        let ports = Ports::new();
        deliver(&ports, &with_accessibility(), steps, "");
        assert_eq!(*ports.after.borrow(), goes_after, "{steps:?}");
    }
    // Through the input method, with the text in.
    let ports = Ports::with_input_method(true, inserted());
    let settings = with_accessibility();
    deliver(&ports, &settings, &[insert(), key("Enter")], "{Enter}");
    assert!(!ports.after.borrow().contains(&After::Nothing));
}

#[test]
fn a_text_between_two_keys() {
    let ports = Ports::new();
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[insert(), key("Tab"), text("Kind regards"), key("Enter")],
        "",
    );
    assert_eq!(
        ports.calls(),
        [
            r#"paste "Hello" + "{Tab}""#,
            "key_window",
            r#"paste_append "Kind regards{Enter}" into the window"#,
        ]
    );
    assert_eq!(outcome.record_append, "{Tab}Kind regards{Enter}");
}

#[test]
fn onto_the_clipboard_at_one_exit_and_not_at_another() {
    let ports = Ports::new();
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[text("> "), clipboard(), text("!")],
        "",
    );
    // Nothing goes into the application, the texts go with the text.
    assert_eq!(ports.calls(), [r#"leave_on_clipboard "> Hello!""#]);
    assert_eq!(delivered(&outcome), Ok(Delivered::OnClipboard));
    assert_eq!(outcome.record_append, "!");

    let ports = Ports::new();
    deliver(
        &ports,
        &with_accessibility(),
        &[text("> "), insert(), text("!")],
        "",
    );
    assert_eq!(
        ports.calls(),
        [r#"paste_append "> ""#, r#"paste "Hello" + "!""#]
    );
}

#[test]
fn an_exit_that_neither_inserts_nor_copies_keeps_the_text_in_history() {
    let ports = Ports::new();
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[Step::of(Action::History)],
        "",
    );
    assert!(ports.calls().is_empty(), "{:?}", ports.calls());
    assert_eq!(delivered(&outcome), Ok(Delivered::KeptInHistory));
    assert_eq!(
        crate::dictation_flow::way::delivery_way(
            false,
            Ok(Delivered::KeptInHistory),
            crate::delivery::Insertion::Paste,
            false,
            false
        ),
        crate::dictation_record::DeliveryWay::Kept
    );
}

/// Pasting turned off says nothing of them: no text goes in either way.
#[test]
fn the_keys_of_an_end_that_inserts_nothing_go_out_once_its_work_is_done() {
    let mut off = with_accessibility();
    off.paste_method = crate::settings::PasteMethod::None;
    let kept = [key("tab")];
    let with_kept = |steps: [Step; 2]| [&kept[..], &steps].concat();
    let copies = with_kept([clipboard(), key("Enter")]);
    let keeps = with_kept([Step::of(Action::History), key("Enter")]);
    let on_clipboard = r#"leave_on_clipboard "Hello""#;
    let pressed = ["key_window", "press_keys [Tab, Enter] into the window"];
    for settings in [with_accessibility(), off] {
        let ports = Ports::new();
        let outcome = deliver(&ports, &settings, &copies, "");
        assert_eq!(ports.calls(), [&[on_clipboard][..], &pressed].concat());
        assert_eq!(delivered(&outcome), Ok(Delivered::OnClipboard));

        let ports = Ports::new();
        let outcome = deliver(&ports, &settings, &keeps, "");
        assert_eq!(ports.calls(), pressed);
        assert_eq!(delivered(&outcome), Ok(Delivered::KeptInHistory));
    }
    // A text that didn't get there, and an Escape once it did.
    let fails = Ports {
        clipboard: Err("no clipboard".to_string()),
        ..Ports::new()
    };
    let escape = Ports {
        cancel_after: Some(1),
        ..Ports::new()
    };
    for ports in [fails, escape] {
        deliver(&ports, &with_accessibility(), &copies, "");
        assert_eq!(ports.calls(), [on_clipboard]);
    }
}

#[test]
fn through_the_input_method_with_keys_before_and_after() {
    let ports = Ports::with_input_method(true, inserted());
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[key("Tab"), insert(), key("Enter"), text("ok")],
        "",
    );
    assert_eq!(
        ports.calls(),
        [
            "key_window",
            r#"paste_append "{Tab}" into the window"#,
            "key_window",
            r#"input method "Hello""#,
            "press_keys [Enter] into the window",
            r#"paste_append "ok""#,
        ]
    );
    assert_eq!(delivered(&outcome), Ok(Delivered::ThroughInputMethod));
    assert_eq!(outcome.record_append, "{Enter}ok");
}

// ---- Table 2: a failure at each place in the order -----------------------

#[test]
fn a_paste_that_failed_sends_nothing_after_it() {
    let ports = Ports::new();
    ports
        .paste
        .borrow_mut()
        .push_back(Err("no clipboard".to_string()));
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[key("Tab"), insert(), key("Tab"), text("a"), key("Enter")],
        "",
    );
    assert_eq!(
        ports.calls(),
        [
            "key_window",
            r#"paste_append "{Tab}" into the window"#,
            r#"paste "Hello" + "{Tab}""#,
        ]
    );
    assert_eq!(delivered(&outcome), Err("no clipboard".to_string()));
    assert_eq!(outcome.record_append, "", "the failed part isn't recorded");
}

#[test]
fn a_blocked_paste_sends_nothing_after_it() {
    let ports = Ports::new();
    ports
        .paste
        .borrow_mut()
        .push_back(Ok(PasteOutcome::Blocked));
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[insert(), key("Tab"), text("a"), key("Enter")],
        "",
    );
    assert_eq!(ports.calls(), [r#"paste "Hello" + "{Tab}""#]);
    assert_eq!(
        delivered(&outcome),
        Ok(Delivered::AsBefore(PasteOutcome::Blocked))
    );
}

/// Escape while something waits for a key the person holds: the text of that
/// dictation doesn't go in, whether it waited itself or a key before it did.
#[test]
fn a_dictation_cancelled_while_a_part_waited_puts_nothing_in() {
    let cancelled = Ok(Delivered::AsBefore(PasteOutcome::Cancelled));
    let ports = Ports::new();
    let answers = |all: &RefCell<VecDeque<_>>| {
        all.borrow_mut().push_back(Ok(PasteOutcome::Cancelled));
    };
    answers(&ports.paste);
    let steps = [insert(), key("Tab"), text("a"), key("Enter")];
    let outcome = deliver(&ports, &with_accessibility(), &steps, "");
    assert_eq!(ports.calls(), [r#"paste "Hello" + "{Tab}""#]);
    assert_eq!(delivered(&outcome), cancelled);

    let ports = Ports {
        cancel_after: Some(2),
        ..Ports::new()
    };
    answers(&ports.appends);
    let steps = [key("Tab"), insert()];
    let outcome = deliver(&ports, &with_accessibility(), &steps, "");
    assert_eq!(
        ports.calls(),
        ["key_window", r#"paste_append "{Tab}" into the window"#]
    );
    assert_eq!(delivered(&outcome), cancelled);
}

#[test]
fn an_input_method_that_may_have_inserted_it_sends_nothing_after_it() {
    let ports = Ports::with_input_method(true, Err(InsertFailure::Unanswered));
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[insert(), key("Tab"), text("a"), key("Enter")],
        "",
    );
    assert_eq!(ports.calls(), ["key_window", r#"input method "Hello""#]);
    assert_eq!(delivered(&outcome), Ok(Delivered::MayHaveArrived));
    assert_eq!(outcome.record_append, "");
}

#[test]
fn an_input_method_that_failed_falls_back_to_the_paste_and_the_keys_follow() {
    let ports = Ports::with_input_method(true, Err(InsertFailure::NoClient));
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[insert(), key("Tab"), text("a"), key("Enter")],
        "",
    );
    assert_eq!(
        ports.calls(),
        [
            "key_window",
            r#"input method "Hello""#,
            r#"paste "Hello" + "{Tab}""#,
            "key_window",
            r#"paste_append "a{Enter}" into the window"#,
        ]
    );
    assert_eq!(
        delivered(&outcome),
        Ok(Delivered::AsBefore(PasteOutcome::Pasted))
    );
    assert_eq!(outcome.record_append, "{Tab}a{Enter}");
}

#[test]
fn without_accessibility_no_key_and_the_texts_go_with_the_text() {
    let ports = Ports::new();
    let outcome = deliver(
        &ports,
        &without_accessibility(),
        &[key("Tab"), insert(), key("Tab"), text("a"), key("Enter")],
        "",
    );
    // No service in this build: on the clipboard, with the typed texts.
    assert_eq!(ports.calls(), [r#"leave_on_clipboard "Helloa""#]);
    assert_eq!(
        delivered(&outcome),
        Ok(Delivered::AsBefore(PasteOutcome::Pasted))
    );
    assert_eq!(outcome.record_append, "a");
}

#[test]
fn a_key_before_the_text_that_failed_keeps_the_text_out() {
    let ports = Ports::new();
    ports
        .appends
        .borrow_mut()
        .push_back(Err("the key wasn't sent".to_string()));
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[key("Tab"), insert(), key("Enter")],
        "",
    );
    assert_eq!(
        ports.calls(),
        ["key_window", r#"paste_append "{Tab}" into the window"#]
    );
    assert!(
        matches!(&outcome.delivered, Err(error) if error.message.contains("before the text")),
        "{:?}",
        outcome.delivered
    );
}

#[test]
fn a_key_before_the_text_into_a_window_that_takes_no_input_keeps_the_text_out() {
    let ports = Ports::new();
    ports
        .appends
        .borrow_mut()
        .push_back(Ok(PasteOutcome::Blocked));
    let outcome = deliver(&ports, &with_accessibility(), &[key("Tab"), insert()], "");
    assert_eq!(
        ports.calls(),
        ["key_window", r#"paste_append "{Tab}" into the window"#]
    );
    assert!(outcome.delivered.is_err());
}

#[test]
fn a_part_after_the_text_that_failed_is_not_recorded_and_ends_the_steps() {
    let ports = Ports::new();
    ports
        .appends
        .borrow_mut()
        .push_back(Err("the key wasn't sent".to_string()));
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[
            insert(),
            key("Tab"),
            text("a"),
            key("Tab"),
            text("b"),
            key("Enter"),
        ],
        "",
    );
    assert_eq!(
        ports.calls(),
        [
            r#"paste "Hello" + "{Tab}""#,
            "key_window",
            r#"paste_append "a{Tab}" into the window"#,
        ]
    );
    // The text went in: the dictation counts as inserted.
    assert_eq!(
        delivered(&outcome),
        Ok(Delivered::AsBefore(PasteOutcome::Pasted))
    );
    assert_eq!(outcome.record_append, "{Tab}");
}

#[test]
fn escape_after_the_text_stops_what_follows_it() {
    let mut ports = Ports::new();
    // Escape once the key before and the text went.
    ports.cancel_after = Some(3);
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[key("Tab"), insert(), key("Tab"), text("a"), key("Enter")],
        "",
    );
    assert_eq!(
        ports.calls(),
        [
            "key_window",
            r#"paste_append "{Tab}" into the window"#,
            r#"paste "Hello" + "{Tab}""#,
        ]
    );
    assert_eq!(outcome.record_append, "{Tab}");
}

#[test]
fn a_clipboard_step_that_failed_is_a_failure() {
    let mut ports = Ports::new();
    ports.clipboard = Err("the clipboard is busy".to_string());
    let outcome = deliver(&ports, &with_accessibility(), &[clipboard(), text("!")], "");
    assert_eq!(ports.calls(), [r#"leave_on_clipboard "Hello!""#]);
    assert_eq!(
        delivered(&outcome),
        Err("the clipboard is busy".to_string())
    );
}

#[test]
fn one_part_whose_texts_differ_from_the_stored_value_records_what_ran() {
    let ports = Ports::new();
    let outcome = deliver(
        &ports,
        &with_accessibility(),
        &[insert(), text("a"), text("b")],
        "",
    );
    assert_eq!(ports.calls(), [r#"paste "Hello" + "ab""#]);
    assert_eq!(outcome.record_append, "ab");

    let ports = Ports::new();
    let outcome = deliver(&ports, &with_accessibility(), &[clipboard(), text("!")], "");
    assert_eq!(ports.calls(), [r#"leave_on_clipboard "Hello!""#]);
    assert_eq!(outcome.record_append, "!");
}

// ---- "Forward Typed Keys": what was typed comes after all of it ---------

/// handy-keys' sluice as far as the order goes, fed as the app feeds it
/// (`shortcut::typed_keys`): the keys typed while it holds, and what it
/// lets out written into the calls as "typed …"; the paste thread's wait
/// for what it put in as "in".
struct Sluice {
    calls: Arc<Mutex<Vec<String>>>,
    forwarding: Mutex<crate::typed_keys::Forwarding>,
    surface: crate::surface::testing::RecordingSurface,
    held: Arc<Mutex<Vec<(Instant, &'static str)>>>,
    /// Let out and on its way, which takes its time.
    draining: Arc<std::sync::atomic::AtomicBool>,
}

impl Sluice {
    fn new(calls: Arc<Mutex<Vec<String>>>) -> Self {
        Self {
            calls,
            forwarding: Mutex::default(),
            surface: crate::surface::testing::RecordingSurface::default(),
            held: Arc::default(),
            draining: Arc::default(),
        }
    }

    fn run(&self, action: crate::typed_keys::KeeperAction) {
        use crate::typed_keys::KeeperAction;
        match action {
            KeeperAction::ReleaseAll => {
                let held: Vec<_> = self.held.lock().unwrap().drain(..).collect();
                for (_, key) in held {
                    self.calls.lock().unwrap().push(format!("typed {key}"));
                }
            }
            KeeperAction::ReleaseUntil(until) => self.release(until),
            KeeperAction::Nothing | KeeperAction::Close | KeeperAction::Refresh => {}
        }
    }

    fn phase(&self, phase: crate::transcription_coordinator::RecordingPhase) {
        self.phase_of(phase, 1, Instant::now());
    }

    /// `phase` of the recording of `session`, a start's as it was asked for.
    fn phase_of(
        &self,
        phase: crate::transcription_coordinator::RecordingPhase,
        session: u64,
        at: Instant,
    ) {
        let mut forwarding = self.forwarding.lock().unwrap();
        let action = forwarding.on_phase(phase, session, || true, at, &self.surface);
        drop(forwarding);
        self.run(action);
    }

    /// The person types `key`.
    fn type_key(&self, key: &'static str) {
        self.type_key_at(key, Instant::now());
    }

    fn type_key_at(&self, key: &'static str, at: Instant) {
        if self.forwarding.lock().unwrap().holding() {
            self.held.lock().unwrap().push((at, key));
        } else {
            self.calls.lock().unwrap().push(format!("typed {key}"));
        }
    }

    /// The dictation's pipeline finished.
    fn finished(&self) {
        self.finished_of(1);
    }

    fn finished_of(&self, session: u64) {
        let mut forwarding = self.forwarding.lock().unwrap();
        let action = forwarding.on_finished(session, Instant::now(), &self.surface);
        drop(forwarding);
        self.run(action);
    }
}

impl crate::typed_keys::HeldEvents for Sluice {
    fn held_events(&self) -> Option<usize> {
        Some(self.held.lock().unwrap().len())
    }
}

impl TypedKeys for Sluice {
    fn release(&self, until: Instant) {
        use std::sync::atomic::Ordering::SeqCst;
        let (calls, held) = (Arc::clone(&self.calls), Arc::clone(&self.held));
        let draining = Arc::clone(&self.draining);
        draining.store(true, SeqCst);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(50));
            for (_, key) in held.lock().unwrap().extract_if(.., |(at, _)| *at <= until) {
                calls.lock().unwrap().push(format!("typed {key}"));
            }
            draining.store(false, SeqCst);
        });
    }
    fn drop_typed(&self, since: Instant, until: Instant) {
        let mut held = self.held.lock().unwrap();
        held.retain(|(at, _)| *at <= since || *at > until);
    }
    fn draining(&self) -> bool {
        self.draining.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn wait_until_in(&self) {
        self.calls.lock().unwrap().push("in".to_string());
    }
    fn delivery_begins(&self, session: u64) {
        self.forwarding.lock().unwrap().on_delivery_begins(session);
    }
    fn delivery_ends(&self, session: u64) {
        let action = self.forwarding.lock().unwrap().on_delivery_ends(
            session,
            std::time::Instant::now(),
            &self.surface,
        );
        self.run(action);
    }
}

/// A dictation with "Forward Typed Keys": "!" typed before its end key,
/// "?" after it, while the text is computed; then its paste thread
/// delivers "Hello" by `steps` (the end's stored "Append" value `stored`)
/// and ends. What reached the application, in order; where the place for
/// the keys was asked and the wait for the paste don't matter here.
fn typed_around_the_end(steps: &[Step], stored: &str) -> Vec<String> {
    typed_and_waited_around_the_end(steps, stored)
        .into_iter()
        .filter(|call| call != "in")
        .collect()
}

/// [`typed_around_the_end`] with the paste thread's wait for what it put
/// in ("in").
fn typed_and_waited_around_the_end(steps: &[Step], stored: &str) -> Vec<String> {
    around_the_end(Some(steps), stored, false)
}

/// [`typed_and_waited_around_the_end`], where the end `drops` what was typed
/// before it (`DictationSnapshot::dropped_typed`); without `steps`, no text comes of it.
fn around_the_end(steps: Option<&[Step]>, stored: &str, drops: bool) -> Vec<String> {
    use crate::transcription_coordinator::RecordingPhase;
    let mut ports = Ports::new();
    let sluice = Arc::new(Sluice::new(Arc::clone(&ports.calls)));
    ports.typed = Some(Arc::clone(&sluice) as Arc<dyn TypedKeys>);
    let since = Instant::now();
    sluice.phase(RecordingPhase::Started);
    sluice.type_key("!");
    // The end key: the recording stops.
    let until = Instant::now();
    if drops {
        sluice.drop_typed(since, until);
    }
    sluice.phase(RecordingPhase::Stopped);
    sluice.type_key("?");
    if let Some(steps) = steps {
        let delivering = crate::typed_keys::Delivering::begin(ports.typed.clone(), 1);
        let kept = crate::workflow::orders::KeptKeys {
            until: Some(until),
            ..Default::default()
        };
        let plan = crate::end_run::plan_after(steps, None, &kept).expect("a plan");
        deliver_plan(&ports, &with_accessibility(), &plan, stored);
        drop(delivering);
    }
    sluice.finished();
    ports
        .calls()
        .into_iter()
        .filter(|call| call != "key_window")
        .collect()
}

/// The user's rule of 2026-12-18: the text, then what the end or hold key
/// appends, characters, keys or both, then everything typed, in the order
/// typed, before the end key or after it.
fn assert_typed_after_all_of(steps: &[Step], stored: &str) {
    assert_eq!(
        typed_around_the_end(steps, stored),
        [
            format!("paste \"Hello\" + {stored:?}"),
            "typed !".to_string(),
            "typed ?".to_string(),
        ],
        "appended {stored:?}"
    );
}

#[test]
fn an_end_that_drops_lets_out_only_what_is_typed_after_it() {
    let mut arrived = around_the_end(Some(&[insert()]), "", true);
    arrived.retain(|call| call != "in");
    assert_eq!(arrived, [r#"paste "Hello" + """#, "typed ?"]);
}

/// "Everything pressed so far, then ↩" sends a message with all of it, however
/// long that takes to get there; what is typed after the end key comes last.
#[test]
fn a_key_behind_what_was_typed_waits_until_that_is_in() {
    let steps = [insert(), Step::of(Action::AppendTyped), key("Enter")];
    let arrived = around_the_end(Some(&steps), "", false);
    let of_it = |call: &&String| ["typed", "Enter"].iter().any(|word| call.contains(word));
    let order: Vec<_> = arrived.iter().filter(of_it).collect();
    assert_eq!(order.len(), 3, "{arrived:?}");
    assert_eq!((&order[0][..], &order[2][..]), ("typed !", "typed ?"));
    assert_eq!(arrived[1], "in", "behind the text, once that is in");
}

/// Its thread died, say: the end goes on without its answer.
#[test]
fn what_never_gets_in_holds_the_end_up_for_a_limited_time() {
    let sluice = Sluice::new(Arc::default());
    sluice
        .draining
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let began = Instant::now();
    sluice.wait_until_out(std::time::Duration::from_millis(30));
    assert!(began.elapsed() >= std::time::Duration::from_millis(30));
}

/// The transcription failed, say: what the person typed was not of its text's
/// making, and only the end says whether it is wanted.
#[test]
fn without_a_text_what_was_typed_comes_all_the_same() {
    assert_eq!(around_the_end(None, "", false), ["typed !", "typed ?"]);
    assert_eq!(around_the_end(None, "", true), ["typed ?"]);
}

#[test]
fn typed_keys_come_after_appended_characters() {
    assert_typed_after_all_of(&[insert(), text(r"\n\n")], r"\n\n");
}

#[test]
fn typed_keys_come_after_appended_keys() {
    assert_typed_after_all_of(&[insert(), key("Enter")], "{Enter}");
}

#[test]
fn typed_keys_come_after_appended_characters_and_keys() {
    assert_typed_after_all_of(&[insert(), text(" "), key("Enter")], r"\s{Enter}");
}

#[test]
fn without_anything_appended_the_typed_keys_follow_the_text() {
    assert_eq!(
        typed_around_the_end(&[insert()], ""),
        [r#"paste "Hello" + """#, "typed !", "typed ?"]
    );
}

#[test]
fn the_typed_keys_go_only_once_what_the_paste_put_in_arrived() {
    // A receipt-sequenced paste sends the appended Enter only once the
    // application read the text: the keys wait for it.
    assert_eq!(
        typed_and_waited_around_the_end(&[insert(), key("Enter")], "{Enter}"),
        [r#"paste "Hello" + "{Enter}""#, "in", "typed !", "typed ?"]
    );
}

#[test]
fn a_cancel_lets_every_typed_key_out_at_once() {
    use crate::transcription_coordinator::RecordingPhase;
    let calls = Arc::new(Mutex::new(Vec::new()));
    let sluice = Sluice::new(Arc::clone(&calls));
    sluice.phase(RecordingPhase::Started);
    sluice.type_key("!");
    sluice.phase(RecordingPhase::Stopped);
    sluice.type_key("?");
    assert!(calls.lock().unwrap().is_empty(), "held after the end");
    sluice.phase(RecordingPhase::Cancelled);
    assert_eq!(*calls.lock().unwrap(), ["typed !", "typed ?"]);
}
