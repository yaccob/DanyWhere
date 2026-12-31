//! DanyWhere: how a dictation's text gets into the application in front, as
//! the core sees it: the port to DanyWhere's input method ([`InputMethod`],
//! the platform's implementation is in `input_method`), what an insertion
//! answers, and what a paste did ([`PasteOutcome`]).

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::input_method_catch::CatchKey;
use crate::settings::PasteMethod;

/// What a paste (`clipboard::paste_with_values`) did with the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteOutcome {
    Pasted,
    /// The focused window takes no input from Handy, so nothing arrived.
    Blocked,
    /// DanyWhere: the dictation was cancelled while its text waited for a key
    /// the person held (`own_keys::held_down`): nothing went in.
    Cancelled,
}

/// DanyWhere: why a text or keys DanyWhere was to put in didn't go in:
/// what failed, for the log, and whether DanyWhere's own way of pressing
/// keys broke ([`ours`](Self::ours): its lock poisoned by a panic, the main
/// thread gone, a paste method it doesn't know) rather than the system, a
/// typing tool, the application or the person's settings. The notice of a
/// failed paste offers to report only the former
/// ([`origin`](Self::origin), `NoticeCode::cause`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InsertError {
    pub message: String,
    pub ours: bool,
}

impl InsertError {
    /// A failure of DanyWhere's own way of pressing keys.
    pub fn ours(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            ours: true,
        }
    }

    /// Where it came from, for the notice of a failed paste.
    pub fn origin(&self) -> Option<crate::notices::NoticeOrigin> {
        self.ours
            .then_some(crate::notices::NoticeOrigin::KeysInside)
    }

    /// Of several ways tried one after the other that all failed
    /// (`message` says what each said), whose `failed` were ours as given:
    /// ours only where every one of them broke inside DanyWhere, so a way
    /// that failed for a reason of the person's (a tool missing or refused)
    /// keeps the whole failure theirs, whatever the next way did.
    pub fn of_ways(message: impl Into<String>, failed: &[bool]) -> Self {
        Self {
            message: message.into(),
            ours: !failed.is_empty() && failed.iter().all(|&ours| ours),
        }
    }

    /// The same failure, prefixed with what was being done.
    pub fn context(self, what: impl std::fmt::Display) -> Self {
        Self {
            message: format!("{what}: {}", self.message),
            ..self
        }
    }
}

impl From<String> for InsertError {
    fn from(message: String) -> Self {
        Self {
            message,
            ours: false,
        }
    }
}

impl From<&str> for InsertError {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}

impl std::fmt::Display for InsertError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for InsertError {}

/// Whether `paste_method` works by sending keystrokes to the focused window.
pub fn sends_keys(paste_method: PasteMethod) -> bool {
    match paste_method {
        PasteMethod::Direct
        | PasteMethod::CtrlV
        | PasteMethod::CtrlShiftV
        | PasteMethod::ShiftInsert => true,
        PasteMethod::None | PasteMethod::ExternalScript => false,
    }
}

/// Where the input method stands, for the settings and the setup guide.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, Type)]
pub struct InputMethodStatus {
    /// This build carries an input method (macOS builds made by the release
    /// and test-build scripts).
    pub available: bool,
    /// A copy is in `~/Library/Input Methods`.
    pub installed: bool,
    /// The user has added the DanyWhere input source in System Settings.
    pub added: bool,
    /// The input method is running and linked to DanyWhere.
    pub connected: bool,
}

/// Who took a hold on DanyWhere's input source ([`InputMethod::begin`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldKind {
    /// A recording's start (`delivery::begin_input_source`): the input
    /// method may catch the recording's end key for this hold's text.
    Recording,
    /// Right before a text goes in: a dictation whose recording took no
    /// hold, or "Paste Last". No key is ever caught for it.
    Insertion,
}

/// One hold on DanyWhere's input source, as [`InputMethod::begin`] gave it;
/// an [`InputMethod::insert`] names the hold it runs in, so that a key
/// caught for one dictation goes out with that dictation's text only.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HoldId(pub u64);

/// An insertion through the input method that went through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inserted {
    /// Bundle id of the application the text went into, if known.
    pub client: Option<String>,
}

/// Why an insertion through the input method did not happen. The caller
/// then falls back to rule 2 or 3.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertFailure {
    /// The source isn't added, or this build has no input method.
    NotAdded,
    /// The source could not be selected.
    NotSelected,
    /// The input method didn't link up in time.
    NotConnected,
    /// No text field has the input method (no focus in a text field, a
    /// password field, an app without input method support).
    NoClient,
    /// The text was sent, but the input method didn't confirm it in time or
    /// the link broke before its answer. The text may have arrived, so it
    /// is not inserted another way: a ⌘V after a late insertion would put
    /// it in twice.
    Unanswered,
    /// Another error; the detail is for the log.
    Failed(String),
}

impl InsertFailure {
    /// Whether the text may have arrived all the same, so that no other way
    /// of inserting it may follow.
    pub fn may_have_arrived(&self) -> bool {
        matches!(self, InsertFailure::Unanswered)
    }
}

/// What DanyWhere asks of its input method.
pub trait InputMethod: Send + Sync {
    /// Whether the user has added the DanyWhere input source and this build
    /// carries the input method. Cheap; asked at every decision.
    fn added(&self) -> bool;

    /// The state for the settings and the setup guide.
    fn status(&self) -> InputMethodStatus;

    /// Whether the input method has DanyWhere in front for a moment, to have
    /// the application in front hand it its text field: nobody went to
    /// DanyWhere's window then. Waits for nothing.
    fn holds_the_front(&self) -> bool {
        false
    }

    /// Adds a hold on the DanyWhere source for one operation (a dictation
    /// whose text is to go through the input method, from its recording's
    /// start or right before its insertion; a "Paste Last"). Operations
    /// overlap: a recording starts while the previous dictation's text is
    /// still being inserted. While another source is current, remembers it
    /// and its keyboard layout, tells the input method the layout, and
    /// selects the DanyWhere source; with it current already, nothing more.
    /// Selects nothing when the source isn't added or the current source
    /// can't be read. Every `begin` is ended by exactly one [`Self::end`]
    /// (`delivery::InputSourceHold`). The hold's id goes with each
    /// [`Self::insert`] in it.
    fn begin(&self, kind: HoldKind) -> HoldId;

    /// Inserts `text` into the focused text field through the input method,
    /// within a hold ([`Self::begin`]): selects the source first if it isn't
    /// the current one (remembering the one that is), never changes the
    /// holds. The text goes in at the insertion point, replacing what the
    /// field has selected, as typing does. `NotSelected` when the current
    /// source can't be read. Blocks for at most about two seconds; never
    /// call it on the main thread.
    ///
    /// Where the input method caught a key for it and still holds it
    /// ([`Self::catch_keys`]), the text goes in with that key's release
    /// and the key goes through right after it; where the text can't go in
    /// there, the key goes nowhere; and where the hold ran out first, the
    /// key went nowhere and the text goes in as without it. A caught key is
    /// the end key of the recording whose hold its catch was armed for: it
    /// goes out only with the text of that hold, never with another
    /// dictation's or "Paste Last"'s, which go in as without it.
    fn insert(&self, text: &str, hold: HoldId) -> Result<Inserted, InsertFailure>;

    /// Stage 2 (`input_method_catch`): has the input method catch the next
    /// press of one of `keys` in the text field it has and hold it for the
    /// [`Self::insert`] of `hold`, the running recording's hold
    /// ([`HoldKind::Recording`], `delivery::RecordingHold::id`), at most
    /// `hold_ms`; an empty list stops catching, and so do keys without a
    /// hold: a recording that took none has no text a key could go out
    /// with, and its end keys stay the system's. Nothing without a link.
    /// True where keys are armed while no text field has the input method:
    /// the caller brings one back with [`Self::keep_field`], off its thread
    /// (on the test stand a field went a millisecond before the catch was
    /// armed, so no field's change came after it).
    fn catch_keys(&self, keys: &[CatchKey], hold_ms: u64, hold: Option<HoldId>) -> bool {
        let _ = (keys, hold_ms, hold);
        false
    }

    /// Whether a text field has the input method now: only then does it see
    /// the person's keys, and only then can it catch one.
    fn has_field(&self) -> bool {
        false
    }

    /// During a recording whose end keys the input method is armed for
    /// ([`Self::catch_keys`]): no text field has it any more, so it would
    /// see no end key. Brings the field of the application in front back to
    /// it, once per armed catch: waits a moment for one to come by itself,
    /// selects DanyWhere's source again where another one became current,
    /// and takes the activation round where still none came. Blocks for up
    /// to about two seconds; never call it on the main thread. Nothing
    /// without a hold ([`Self::begin`]) or an armed catch.
    fn keep_field(&self) {}

    /// Tells `caught` of each key the input method caught, and `field` each
    /// time a text field gets or loses the input method: on a thread of the
    /// link, never under one of its locks. Set once, at startup.
    fn when_keys_come(
        &self,
        caught: Box<dyn Fn(CatchKey) + Send + Sync>,
        field: Box<dyn Fn() + Send + Sync>,
    ) {
        let _ = (caught, field);
    }

    /// Ends one hold ([`Self::begin`]), whatever its operation's outcome.
    /// Only when the last hold ends: selects the remembered input source
    /// again unless the user chose another one meanwhile (that one stays),
    /// and tells the input method to forget the layout and the source to go
    /// back to.
    fn end(&self);

    /// Installs or updates the copy in `~/Library/Input Methods`, registers
    /// it and opens System Settings where the user adds the source.
    fn set_up(&self) -> Result<(), String>;

    /// Whether the application `bundle_id` ignores the DanyWhere source
    /// until it restarts (`app_caches`): its input source cache lacks the
    /// source (removed now, so it builds a new one at its next start), or
    /// DanyWhere removed its cache in this run after it was launched. Asked
    /// when inserting into it failed for want of a link or a text field.
    fn restart_needed(&self, bundle_id: &str) -> bool {
        let _ = bundle_id;
        false
    }
}

/// The name of `front`, the application in front as `(bundle id, name)`
/// (`window_capture::frontmost_app`), if `input_method` can insert into it
/// only after it restarts once ([`InputMethod::restart_needed`]).
pub fn app_to_restart(
    input_method: &dyn InputMethod,
    front: Option<(String, String)>,
) -> Option<String> {
    let (bundle_id, name) = front?;
    input_method.restart_needed(&bundle_id).then_some(name)
}

/// The answer without an input method: never added.
#[derive(Debug, Default)]
pub struct NotAvailable;

impl InputMethod for NotAvailable {
    fn added(&self) -> bool {
        false
    }

    fn status(&self) -> InputMethodStatus {
        InputMethodStatus::default()
    }

    fn begin(&self, _kind: HoldKind) -> HoldId {
        HoldId(0)
    }

    fn insert(&self, _text: &str, _hold: HoldId) -> Result<Inserted, InsertFailure> {
        Err(InsertFailure::NotAdded)
    }

    fn end(&self) {}

    fn set_up(&self) -> Result<(), String> {
        Err("This build has no input method".into())
    }
}

/// An input method for tests, without macOS: added or not, inserting as a
/// test says, and telling the test each call in order.
#[cfg(any(test, feature = "test-support"))]
pub mod testing {
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex};

    use super::{HoldId, HoldKind, InputMethod, InputMethodStatus, InsertFailure, Inserted};

    /// One call of a [`FakeInputMethod`].
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum ImCall {
        Begin,
        /// The text it was asked to insert.
        Insert(String),
        End,
    }

    /// What an insertion that went through answers: the text went into
    /// TextEdit.
    pub fn inserted() -> Result<Inserted, InsertFailure> {
        Ok(Inserted {
            client: Some("com.apple.TextEdit".to_string()),
        })
    }

    /// Records every call, also those a real input method would only count
    /// (`begin` and `end` while the source isn't added), so a test sees a
    /// call that shouldn't have been made.
    pub struct FakeInputMethod {
        added: AtomicBool,
        insert: Mutex<Result<Inserted, InsertFailure>>,
        record: Box<dyn Fn(ImCall) + Send + Sync>,
        /// The bundle ids [`InputMethod::restart_needed`] says yes to.
        restart_needed: Mutex<Vec<String>>,
        /// How many holds were begun, for their ids.
        holds: AtomicU64,
    }

    impl FakeInputMethod {
        /// The source is `added` or not; an insertion while it is answers
        /// `insert`; each call goes to `record`.
        pub fn new(
            added: bool,
            insert: Result<Inserted, InsertFailure>,
            record: impl Fn(ImCall) + Send + Sync + 'static,
        ) -> Self {
            Self {
                added: AtomicBool::new(added),
                insert: Mutex::new(insert),
                record: Box::new(record),
                restart_needed: Mutex::new(Vec::new()),
                holds: AtomicU64::new(0),
            }
        }

        /// From now on the applications `bundle_ids` need a restart before
        /// the input method can insert into them.
        pub fn set_restart_needed(&self, bundle_ids: &[&str]) {
            *self.restart_needed.lock().unwrap() =
                bundle_ids.iter().map(|id| id.to_string()).collect();
        }

        /// From now on the source answers as `added` (e.g. `false` as when
        /// the main thread doesn't answer in time).
        pub fn set_added(&self, added: bool) {
            self.added.store(added, Ordering::SeqCst);
        }

        /// A fake that keeps its calls in `calls`.
        pub fn keeping_calls_in(
            added: bool,
            insert: Result<Inserted, InsertFailure>,
            calls: &Arc<Mutex<Vec<ImCall>>>,
        ) -> Self {
            let calls = Arc::clone(calls);
            Self::new(added, insert, move |call| calls.lock().unwrap().push(call))
        }
    }

    impl InputMethod for FakeInputMethod {
        fn added(&self) -> bool {
            self.added.load(Ordering::SeqCst)
        }

        fn status(&self) -> InputMethodStatus {
            let added = self.added();
            InputMethodStatus {
                available: true,
                installed: added,
                added,
                connected: added,
            }
        }

        fn begin(&self, _kind: HoldKind) -> HoldId {
            (self.record)(ImCall::Begin);
            HoldId(self.holds.fetch_add(1, Ordering::SeqCst) + 1)
        }

        fn insert(&self, text: &str, _hold: HoldId) -> Result<Inserted, InsertFailure> {
            (self.record)(ImCall::Insert(text.to_string()));
            if !self.added() {
                return Err(InsertFailure::NotAdded);
            }
            self.insert.lock().unwrap().clone()
        }

        fn end(&self) {
            (self.record)(ImCall::End);
        }

        fn set_up(&self) -> Result<(), String> {
            Err("A fake input method sets nothing up".into())
        }

        fn restart_needed(&self, bundle_id: &str) -> bool {
            self.restart_needed
                .lock()
                .unwrap()
                .iter()
                .any(|id| id == bundle_id)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{inserted, FakeInputMethod};
    use super::{app_to_restart, InputMethod, NotAvailable};

    fn textedit() -> Option<(String, String)> {
        Some(("com.apple.TextEdit".to_string(), "TextEdit".to_string()))
    }

    #[test]
    fn the_app_in_front_is_named_when_it_needs_a_restart() {
        let input_method = FakeInputMethod::new(true, inserted(), |_| {});
        input_method.set_restart_needed(&["com.apple.TextEdit"]);
        assert_eq!(
            app_to_restart(&input_method, textedit()),
            Some("TextEdit".to_string())
        );
    }

    #[test]
    fn no_app_is_named_when_none_is_in_front_or_it_needs_no_restart() {
        let input_method = FakeInputMethod::new(true, inserted(), |_| {});
        input_method.set_restart_needed(&["com.apple.Safari"]);
        assert_eq!(app_to_restart(&input_method, textedit()), None);
        assert_eq!(app_to_restart(&input_method, None), None);
        // Without an input method nothing ever needs a restart.
        assert!(!NotAvailable.restart_needed("com.apple.TextEdit"));
        assert_eq!(app_to_restart(&NotAvailable, textedit()), None);
    }
}
