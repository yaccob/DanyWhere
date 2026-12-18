//! A dictation's text delivered by steps in a freer order, through the
//! flow's own ports (`Deliver`): the calls that reach them, in their order,
//! for each order of the card's goal and each failure at each place.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use super::{deliver_by_steps, ByStepsOutcome};
use crate::append_text::AppendKey;
use crate::delivery::InsertionContext;
use crate::dictation_context::FrontCapture;
use crate::dictation_flow::ports::{Deliver, Session};
use crate::dictation_flow::{Delivered, DictationInputSource};
use crate::dictation_key_inserts::ClipboardReason;
use crate::end_run::{plan, Plan};
use crate::history_entry::HistoryEntry;
use crate::insertion::testing::{inserted, FakeInputMethod, ImCall};
use crate::insertion::{InputMethod, InsertFailure, Inserted, PasteOutcome};
use crate::own_keys::FrontWindow;
use crate::profile_redo::ForInsert;
use crate::profile_redo::Working;
use crate::profiles::ProfileValues;
use crate::settings::AppSettings;
use crate::transcription_coordinator::FlowStep;
use crate::workflow::{Action, Step};

/// The flow's ports as far as a delivery uses them: every call as words.
struct Ports {
    calls: Arc<Mutex<Vec<String>>>,
    input_method: Arc<dyn InputMethod>,
    paste: RefCell<VecDeque<Result<PasteOutcome, String>>>,
    appends: RefCell<VecDeque<Result<PasteOutcome, String>>>,
    clipboard: Result<(), String>,
    /// Escape once this many calls reached the ports.
    cancel_after: Option<usize>,
    waiting_call: Cell<bool>,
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
            cancel_after: None,
            waiting_call: Cell::new(false),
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
        _entry: &HistoryEntry,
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
    ) -> Result<PasteOutcome, String> {
        self.push(format!("paste {text:?} + {append_text:?}"));
        self.paste
            .borrow_mut()
            .pop_front()
            .unwrap_or(Ok(PasteOutcome::Pasted))
    }
    fn paste_append(
        &self,
        _values: Option<ProfileValues>,
        append_text: &str,
        window: Option<FrontWindow>,
    ) -> Result<PasteOutcome, String> {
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
    }
    fn leave_on_clipboard(&self, text: &str) -> Result<(), String> {
        self.push(format!("leave_on_clipboard {text:?}"));
        self.clipboard.clone()
    }
    fn text_pieces_over(
        &self,
        _taken: &crate::context_collection::TextPieces,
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
    fn press_keys(&self, keys: Vec<AppendKey>, window: Option<FrontWindow>) -> Result<(), String> {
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
    let plan: Plan = plan(steps).expect("a plan");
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
        &plan,
    )
}

fn delivered(outcome: &ByStepsOutcome) -> Result<Delivered, String> {
    outcome.delivered.clone()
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
        matches!(&outcome.delivered, Err(error) if error.contains("before the text")),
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
