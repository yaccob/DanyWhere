//! Where a dictation goes, and delivering the most recent transcript again.
//!
//! With the Accessibility permission a dictation is pasted. Without it, on
//! macOS, it waits in DanyWhere until the user inserts it with the "Insert
//! Last Dictation" service (`insert_service`), so the user's clipboard stays
//! as it was; elsewhere it is left on the clipboard.
//!
//! DanyWhere (user's decision, 2026-11-23): once the user has added
//! DanyWhere's input source on macOS (`input_method`), a dictation that
//! would be pasted with keys is inserted through it instead, with
//! Accessibility or without and without the clipboard; when that fails it
//! goes as above. [`insertion`] is that rule; an [`InputSourceHold`] holds
//! the source for one dictation or "Paste Last" ([`begin_input_source`]).
//!
//! A dictation can also end up nowhere, e.g. when no text field had focus.
//! Instead of dictating again, the user presses the "paste last transcript"
//! shortcut with the cursor where the text belongs: with Accessibility it is
//! pasted like a fresh transcript (when pasting is switched off in the
//! profile it goes with, it is put on the clipboard as a dictation would be,
//! with its "Append" text); without it, on macOS,
//! the shortcut is the "Insert Last Dictation" service's (`insert_service`).
//! "Copy last transcript" puts it on the clipboard for the user to paste,
//! which is also the way to get it into apps where the service doesn't work,
//! such as the Finder.

use crate::surface::Surface;
use std::sync::Arc;

use log::{error, info, warn};

use crate::accessibility_choice::AccessibilityChoice;
use crate::append_text::{AppendKey, KeyPlatform};
use crate::end_keys::EndKey;
use crate::history_entry::HistoryEntry;
use crate::insertion::{HoldId, HoldKind, InputMethod, PasteOutcome};
use crate::own_keys::FrontWindow;
use crate::profile_redo::ForInsert;
use crate::profiles::ProfileValues;
use crate::settings::{AppSettings, ClipboardHandling, PasteMethod};
use crate::sound_type::SoundType;

/// How the last transcript reaches the user.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Paste into the focused application (needs Accessibility on macOS).
    Paste,
    /// Leave the text on the clipboard for the user to paste.
    Clipboard,
}

/// How long a typing tool may take for `text` before it counts as hung
/// (Linux, `danywhere-platform`'s `linux_tools`): a start, and per character
/// more than the slowest tool's default pace (ydotool 1.x presses each key
/// for 20 ms and waits 12 ms after it; a character may need Shift too).
pub fn typing_limit(text: &str) -> std::time::Duration {
    const START: std::time::Duration = std::time::Duration::from_secs(10);
    const PER_CHARACTER: std::time::Duration = std::time::Duration::from_millis(50);
    START + PER_CHARACTER * u32::try_from(text.chars().count()).unwrap_or(u32::MAX)
}

/// The longest a dictation's insertion of `text` with its end's appended
/// text `append` may take by its limits, as a step of its own ("Forward
/// typed keys", `typed_keys::Keeper::on_step`): the wait for the delivery's
/// turn (`end_run::TURN_WAIT`), and each typed as slowly as a typing tool
/// may ([`typing_limit`]); a paste takes far less. The keys an end sends
/// after it fall into `typed_keys::RESERVE`.
pub fn insert_limit(text: &str, append: &str) -> std::time::Duration {
    crate::end_run::TURN_WAIT + typing_limit(text) + typing_limit(append)
}

/// Decides how to deliver a transcript for the given settings.
pub fn delivery_for(settings: &AppSettings) -> Delivery {
    // Without Accessibility the paste keystroke cannot be simulated, even if
    // a paste method was configured again later. DanyWhere: an external
    // script pastes by its own means, so it runs either way.
    let needs_keys = crate::insertion::sends_keys(settings.paste_method);
    if settings.paste_method == PasteMethod::None
        || (needs_keys && !AccessibilityChoice::of(settings).can_simulate_input())
    {
        Delivery::Clipboard
    } else {
        Delivery::Paste
    }
}

/// Whether this build offers the "Insert Last Dictation" service, a macOS
/// service the user calls with a shortcut of its own (see `insert_service`).
pub const INSERT_SERVICE_AVAILABLE: bool = matches!(KeyPlatform::current(), KeyPlatform::Macos);

/// Where a finished dictation ends up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationTarget {
    /// Pasted into the focused application, or inserted there through
    /// DanyWhere's input method ([`dictation_target_with`]).
    Pasted,
    /// Left on the clipboard for the user to paste.
    Clipboard,
    /// Kept in DanyWhere until the user inserts it with the "Insert Last
    /// Dictation" service; the clipboard stays as the user left it.
    InsertService,
    /// Only kept in the History (pasting and the clipboard copy are off).
    HistoryOnly,
}

/// Decides where a finished dictation goes when DanyWhere's input method has
/// no part in it. `service_available` is [`INSERT_SERVICE_AVAILABLE`],
/// passed in so tests cover every platform. `insert_service` and
/// `dictation_key_inserts` ask it whether dictations wait for the service
/// (the mode without Accessibility), which the input method doesn't change:
/// a service call still gets its text. [`dictation_target_with`] takes the
/// input method into account.
pub fn dictation_target(settings: &AppSettings, service_available: bool) -> DictationTarget {
    // The user's decision (2026-11-11): without Accessibility the dictation
    // no longer replaces what the user copied. Older installations stored
    // CopyToClipboard with this mode, so that setting doesn't count here.
    if AccessibilityChoice::of(settings).runs_without_accessibility() && service_available {
        DictationTarget::InsertService
    } else if delivery_for(settings) == Delivery::Paste {
        DictationTarget::Pasted
    } else if settings.clipboard_handling == ClipboardHandling::CopyToClipboard {
        DictationTarget::Clipboard
    } else {
        DictationTarget::HistoryOnly
    }
}

/// What, besides the settings a text goes with, decides how it is inserted
/// ([`insertion`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct InsertionContext {
    /// This build offers the "Insert Last Dictation" service
    /// ([`INSERT_SERVICE_AVAILABLE`]).
    pub service_available: bool,
    /// The user has added DanyWhere's input source
    /// (`input_method::InputMethod::added`); never on Windows and Linux.
    pub input_method_added: bool,
    /// A call of the "Insert Last Dictation" service waits for the text.
    pub call_waiting: bool,
    /// "Copy Last Transcript" asked for the dictation's text.
    pub copy_requested: bool,
}

impl InsertionContext {
    /// The context as if DanyWhere's input source weren't added: where a
    /// text goes when inserting it through the input method fails.
    pub fn without_input_method(self) -> Self {
        Self {
            input_method_added: false,
            ..self
        }
    }
}

/// How a text is inserted ([`insertion`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Insertion {
    /// "Copy Last Transcript" asked for it during the dictation: it goes on
    /// the clipboard instead (`dictation_key_inserts`).
    CopyInstead,
    /// Through DanyWhere's input method, without the clipboard; then the
    /// "Append" value's key presses if `then_keys`, and the text copied to
    /// the clipboard if `then_copy`. When that fails, as the rule says for
    /// [`InsertionContext::without_input_method`].
    InputMethod { then_keys: bool, then_copy: bool },
    /// Pasted with the paste method: keys sent with Accessibility, or an
    /// external script.
    Paste,
    /// Not inserted: it waits for the "Insert Last Dictation" service.
    WaitForService,
    /// Not inserted: left on the clipboard with its "Append" text.
    LeaveOnClipboard,
    /// Not inserted: kept only in the History.
    HistoryOnly,
}

/// Whether a text that goes with `settings` goes through DanyWhere's input
/// method, once its source is added (`input_method_added`): with a paste
/// method that sends keys, with Accessibility or without. In the mode
/// without Accessibility also with "None", which the mode sets itself
/// (`shortcut::apply_no_accessibility_mode`); with Accessibility "None" is
/// pasting turned off. Never with an external script, which pastes by its
/// own means.
pub fn inserts_through_input_method(settings: &AppSettings, input_method_added: bool) -> bool {
    input_method_added
        && (crate::insertion::sends_keys(settings.paste_method)
            || (settings.paste_method == PasteMethod::None
                && AccessibilityChoice::of(settings).runs_without_accessibility()))
}

/// The rule for inserting a text that goes with `settings`
/// (`input_method`; `src-tauri/macos/input-method/PROTOCOL.md`, "The rule").
pub fn insertion(settings: &AppSettings, context: InsertionContext) -> Insertion {
    if context.copy_requested {
        return Insertion::CopyInstead;
    }
    // 1. Through the input method, with or without Accessibility. Not for a
    // service call that waits: it inserts the text itself, which would then
    // arrive twice. The key presses after it need Accessibility, and without
    // it a dictation never replaces the clipboard (user, 2026-11-11).
    if !context.call_waiting && inserts_through_input_method(settings, context.input_method_added) {
        let with_accessibility = AccessibilityChoice::of(settings).can_simulate_input();
        return Insertion::InputMethod {
            then_keys: with_accessibility,
            then_copy: with_accessibility
                && settings.clipboard_handling == ClipboardHandling::CopyToClipboard,
        };
    }
    // 2. and 3. As before the input method: pasted with Accessibility (or
    // by an external script), else it waits as the settings say.
    match delivery_for(settings) {
        Delivery::Paste => Insertion::Paste,
        Delivery::Clipboard
            if copies_dictation_to_clipboard(settings, context.service_available) =>
        {
            Insertion::LeaveOnClipboard
        }
        Delivery::Clipboard
            if dictation_target(settings, context.service_available)
                == DictationTarget::InsertService =>
        {
            Insertion::WaitForService
        }
        Delivery::Clipboard => Insertion::HistoryOnly,
    }
}

/// Where a finished dictation goes by [`insertion`]: as [`dictation_target`]
/// says, except that a text inserted through DanyWhere's input method goes
/// into the application in front, also without Accessibility.
pub fn dictation_target_with(settings: &AppSettings, context: InsertionContext) -> DictationTarget {
    match insertion(settings, context) {
        Insertion::InputMethod { .. } => DictationTarget::Pasted,
        _ => dictation_target(settings, context.service_available),
    }
}

/// Whether a finished dictation's text goes into the application in front
/// right away: pasted there or inserted through DanyWhere's input method
/// ([`dictation_target_with`]), or inserted by the service call it made
/// (`context.call_waiting`). Only then can that application's profile redo
/// it (`profile_redo`); a text that waits is looked at when it is inserted.
pub fn goes_into_app_in_front(settings: &AppSettings, context: InsertionContext) -> bool {
    context.call_waiting || dictation_target_with(settings, context) == DictationTarget::Pasted
}

/// One operation's hold on DanyWhere's input source (a dictation, a "Paste
/// Last"): `InputMethod::begin` when made, `InputMethod::end` once when
/// dropped, whatever the source answers by then. Operations overlap (a
/// recording starts while the previous dictation's text is still being
/// inserted); the input method selects the source from before again only
/// when the last hold ends.
pub struct InputSourceHold(Arc<dyn InputMethod>, HoldId);

impl InputSourceHold {
    /// Begins a hold on `input_method`'s source right before a text goes
    /// in ([`HoldKind::Insertion`]).
    pub fn begin(input_method: Arc<dyn InputMethod>) -> Self {
        Self::begin_as(input_method, HoldKind::Insertion)
    }

    /// Begins a hold of `kind` on `input_method`'s source.
    pub fn begin_as(input_method: Arc<dyn InputMethod>, kind: HoldKind) -> Self {
        let id = input_method.begin(kind);
        Self(input_method, id)
    }

    /// The hold's id, which each insertion in it names
    /// (`InputMethod::insert`).
    pub fn id(&self) -> HoldId {
        self.1
    }
}

impl Drop for InputSourceHold {
    fn drop(&mut self) {
        self.0.end();
    }
}

/// At a recording's start: holds DanyWhere's input source when the text of
/// a dictation with `settings` (its start profile's) is to go through it
/// ([`inserts_through_input_method`]). The recording keeps the hold
/// ([`RecordingHold::keep`]); its dictation ends it once its text is in, a
/// cancel by dropping it.
pub fn begin_input_source(
    settings: &AppSettings,
    input_method: &Arc<dyn InputMethod>,
) -> Option<InputSourceHold> {
    inserts_through_input_method(settings, input_method.added()).then(|| {
        info!("Selecting DanyWhere's input source for this recording.");
        InputSourceHold::begin_as(Arc::clone(input_method), HoldKind::Recording)
    })
}

/// The hold the running recording's start took ([`begin_input_source`]),
/// until its stop hands it to its dictation or a cancel drops it. One
/// recording runs at a time. The app's dictation state owns one
/// (`dictation_state::DictationState`); tests make their own.
#[derive(Default)]
pub struct RecordingHold(std::sync::Mutex<Option<InputSourceHold>>);

impl RecordingHold {
    fn lock(&self) -> std::sync::MutexGuard<'_, Option<InputSourceHold>> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Keeps the hold a recording's start took. One left by a recording
    /// that ended unseen is dropped (ended) now.
    pub fn keep(&self, hold: InputSourceHold) {
        let left = self.lock().replace(hold);
        drop(left);
    }

    /// The running recording's hold, taken: its stop hands it to its
    /// dictation, a cancel drops it.
    pub fn take(&self) -> Option<InputSourceHold> {
        self.lock().take()
    }

    /// The id of the running recording's hold, left where it is: the end
    /// keys the input method catches are armed for it alone
    /// (`InputMethod::catch_keys`).
    pub fn id(&self) -> Option<HoldId> {
        self.lock().as_ref().map(InputSourceHold::id)
    }
}

/// Whether a dictation's text is written to the clipboard after it was
/// delivered.
pub fn copies_dictation_to_clipboard(settings: &AppSettings, service_available: bool) -> bool {
    settings.clipboard_handling == ClipboardHandling::CopyToClipboard
        && dictation_target(settings, service_available) != DictationTarget::InsertService
}

/// What the overlay says after a dictation that the user still has to bring
/// into place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationNotice {
    /// "On the clipboard – ⌘V to paste".
    OnClipboard,
    /// "Ready – <service shortcut> to insert".
    ReadyToInsert,
}

/// The overlay notice after a finished dictation, if any.
pub fn dictation_notice(
    settings: &AppSettings,
    service_available: bool,
) -> Option<DictationNotice> {
    notice_for(dictation_target(settings, service_available))
}

/// The overlay notice after a dictation that went to `target`, if any.
pub fn notice_for(target: DictationTarget) -> Option<DictationNotice> {
    match target {
        DictationTarget::Clipboard => Some(DictationNotice::OnClipboard),
        DictationTarget::InsertService => Some(DictationNotice::ReadyToInsert),
        DictationTarget::Pasted | DictationTarget::HistoryOnly => None,
    }
}

/// Whether the user has to act to get a finished dictation into place, which
/// is when the waiting sound plays while the done sound is off.
pub fn dictation_waits_for_user(settings: &AppSettings, service_available: bool) -> bool {
    dictation_notice(settings, service_available).is_some()
}

/// How long to show the "on the clipboard" notice, or `None` when it is off.
pub fn clipboard_notice_duration(settings: &AppSettings) -> Option<std::time::Duration> {
    (settings.clipboard_notice_ms > 0)
        .then(|| std::time::Duration::from_millis(settings.clipboard_notice_ms))
}

/// The "Append" text the last dictation gets outside a dictation: that of
/// the end shortcut it ended with (`ended_with`), when DanyWhere knows it
/// (`profile_redo::LastDictation::made_with`); else that of the end a text takes that no
/// end chose, in the profile `settings` hold (`end_keys::fallback_end`).
pub fn append_of_last(
    settings: &AppSettings,
    ended_with: Option<&crate::end_keys::EndKey>,
) -> String {
    match ended_with {
        Some(end) => end.append_text.clone(),
        None => {
            crate::end_keys::fallback_end(&crate::profiles::ProfileValues::from_settings(settings))
                .append_text
        }
    }
}

/// What "Copy Last Transcript" puts on the clipboard outside a dictation:
/// the last dictation, `latest`, with its "Append" text ([`append_of_last`]),
/// as the "Insert Last Dictation" service inserts it (user, 2026-11-16).
/// Key presses have no place on the clipboard. Copying has no target
/// application that could choose another profile.
pub fn text_to_copy(
    latest: String,
    settings: &AppSettings,
    ended_with: Option<&crate::end_keys::EndKey>,
) -> String {
    crate::append_text::text_to_paste(latest, &append_of_last(settings, ended_with))
}

/// What "Paste Last Transcript" did with the last transcript ([`paste_last`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PasteLastOutcome {
    /// Pasted into the application in front.
    Pasted,
    /// Put on the clipboard with its "Append" text, with the clipboard sound
    /// and notice.
    OnClipboard,
    /// The focused window takes no input from DanyWhere.
    Blocked,
    /// Pasting it, or putting it on the clipboard, failed.
    Failed(String),
}

/// What "Paste Last Transcript" needs from the app (`app_delivery::AppPasteLast`); tests
/// put a fake in its place.
pub trait PasteLastPorts {
    /// The settings as stored.
    fn settings(&self) -> AppSettings;
    /// DanyWhere: entry `entry_id`'s text went in or on the clipboard, with
    /// the text pieces its dictation put in: where they still are in the
    /// collection, they follow the text rule of the exit that dictation
    /// took, kept with them (`ContextCollection::disable_after_use_by`).
    fn text_went_in(&self, _entry_id: i64) {}
    /// The values of the dictation in progress, when its profile isn't the
    /// active one (`app_profiles::CurrentDictation`).
    fn dictation_values(&self) -> Option<ProfileValues>;
    /// Looks at inserting `entry` into the application in front: that
    /// application's profile's values, its end and, when the profile differs
    /// from the dictation's, the text redone for it
    /// (`profile_redo::for_insert_outside_dictation`). `None` while choosing
    /// the profile by application is off or the application is unknown.
    fn for_app_in_front(&self, entry: &HistoryEntry) -> Option<ForInsert>;
    /// The end shortcut entry `entry_id` ended with, when DanyWhere knows it
    /// (`profile_redo::LastDictation::made_with`).
    fn ended_with(&self, entry_id: i64) -> Option<EndKey>;
    /// Pastes `text` with the paste method of `values` (of the stored
    /// settings without), then `append_text` (`utils::paste_with_values`).
    fn paste(
        &self,
        text: String,
        values: Option<ProfileValues>,
        append_text: &str,
    ) -> Result<PasteOutcome, String>;
    /// Puts `text` on the clipboard as the person's copy, once a paste under
    /// way lets it (`clipboard_copy::copy_now`): whether it is there now,
    /// not when there was nothing to copy or something newer was copied.
    fn put_on_clipboard(&self, text: String) -> Result<bool, String>;
    /// The clipboard sound if `sound` and the "on the clipboard" notice if
    /// `notice`, as the stored settings with `values` in them say.
    fn clipboard_feedback(&self, values: Option<ProfileValues>, sound: bool, notice: bool);
    /// Whether a recording or its transcription is under way
    /// (`Surface::dictation_in_progress`, the coordinator's phase): its
    /// overlay and microphone are busy.
    fn dictating(&self) -> bool;
    /// DanyWhere's input method (`input_method::current`).
    fn input_method(&self) -> Arc<dyn InputMethod>;
    /// The place a text is about to go into, for the "Append" value's key
    /// presses after it (`own_keys_out::front_window`).
    fn key_window(&self) -> Option<FrontWindow>;
    /// Sends `keys`, the "Append" value's key presses, after a text was
    /// inserted through the input method into `window`, the place
    /// [`PasteLastPorts::key_window`] named before it (`clipboard::press_keys`).
    fn press_keys(&self, keys: Vec<AppendKey>, window: Option<FrontWindow>) -> Result<(), String>;
}

/// Delivers `entry`'s `text` for "Paste Last Transcript": pasted, or left on
/// the clipboard with its sound and notice, as `delivery_for` says for the
/// values the text goes with. Those are the values of the profile of the
/// application in front while choosing the profile by application applies
/// (the text redone for it when needed, `profile_redo`), else the values in
/// use. Either way it ends with the "Append" text of the end it takes there
/// (else of the end it ended with, [`append_of_last`]): sent after the paste,
/// or on the clipboard as its text without key presses, as a dictation's.
/// Where it is pasted with keys and DanyWhere's input source is added, it is
/// inserted through the input method instead, as a dictation is
/// ([`insertion`]), pasted only when that fails; it holds the source for
/// that ([`InputSourceHold`]) and ends its hold after the last attempt, so
/// the source from before comes back once no dictation holds it either.
/// Call from a worker thread: a paste sleeps
/// between steps, an insertion through the input method waits for it.
pub fn paste_last<P: PasteLastPorts>(
    ports: &P,
    entry: &HistoryEntry,
    latest: crate::history_versions::EntryText,
) -> PasteLastOutcome {
    let crate::history_versions::EntryText { text, pieces_in } = latest;
    let stored = ports.settings();
    // DanyWhere: without Accessibility nothing is pasted, whatever the
    // values say (C3), so the application in front isn't looked at and
    // nothing is redone for it.
    let insert = if AccessibilityChoice::of(&stored).can_simulate_input() {
        ports.for_app_in_front(entry)
    } else {
        None
    };
    // DanyWhere: whether the entry's text pieces stand in the text that
    // goes: a redo puts them in unless its post-processing failed, the
    // entry's own text where they stand in it (`EntryText::pieces_in`).
    let (text, values, append_text, post_process_failed, pieces_go) = match insert {
        Some(insert) => {
            let failed = insert.post_process_failure.is_some();
            let pieces_go = !failed && (insert.text.is_some() || pieces_in);
            (
                insert.text.unwrap_or(text),
                Some(insert.values),
                insert.end.append_text,
                failed,
                pieces_go,
            )
        }
        None => (
            text,
            ports.dictation_values(),
            append_of_last(&stored, ports.ended_with(entry.id).as_ref()),
            false,
            pieces_in,
        ),
    };
    // DanyWhere: decided with the values the text goes with, as a dictation
    // is (`dictation_flow::deliver_text`). Until 2026-11-23 the profile in
    // use decided: when the profile of the application in front didn't
    // paste, the text went nowhere and the log said "Pasted".
    let settings = crate::app_profiles::with_values(&stored, values.as_ref());
    match delivery_for(&settings) {
        Delivery::Clipboard => {
            info!(
                "Not pasting the last transcript: without Accessibility, or pasting is off in the profile it goes with."
            );
            // DanyWhere: with its end's "Append" text, key presses left
            // out, as a dictation leaves its text on the clipboard
            // (`dictation_flow::deliver_dictation`, user, 2026-11-23).
            let text = crate::append_text::text_to_paste(text, &append_text);
            match ports.put_on_clipboard(text) {
                Ok(on_clipboard) => {
                    info!("Put the last transcript on the clipboard.");
                    // A failed post-processing's notice stays on the overlay,
                    // as after a dictation. During a recording its overlay and
                    // its microphone are busy: no notice and no sound then,
                    // asked once the copy is there, which may have waited.
                    // DanyWhere: its text pieces are on the clipboard with it.
                    if on_clipboard && pieces_go {
                        ports.text_went_in(entry.id);
                    }
                    if on_clipboard {
                        let quiet = ports.dictating();
                        ports.clipboard_feedback(values, !quiet, !quiet && !post_process_failed);
                    }
                    PasteLastOutcome::OnClipboard
                }
                Err(err) => {
                    error!(
                        "Failed to put the last transcript on the clipboard: {}",
                        err
                    );
                    PasteLastOutcome::Failed(err)
                }
            }
        }
        Delivery::Paste => {
            let outcome = paste_last_into(ports, &settings, text, values, &append_text);
            // DanyWhere: its text pieces went in with it, where they stand
            // in it (`pieces_go`).
            if matches!(outcome, PasteLastOutcome::Pasted) && pieces_go {
                ports.text_went_in(entry.id);
            }
            outcome
        }
    }
}

/// Puts the last transcript `text` in with `settings`, as [`paste_last`]
/// does where it pastes: through the input method once its source is
/// added, else as before; and says how it went.
fn paste_last_into<P: PasteLastPorts>(
    ports: &P,
    settings: &AppSettings,
    text: String,
    values: Option<ProfileValues>,
    append_text: &str,
) -> PasteLastOutcome {
    // DanyWhere: through the input method once its source is added
    // (user, 2026-11-23), as a dictation (`insertion`).
    let input_method = ports.input_method();
    let context = InsertionContext {
        service_available: INSERT_SERVICE_AVAILABLE,
        input_method_added: input_method.added(),
        ..InsertionContext::default()
    };
    let Insertion::InputMethod {
        then_keys,
        then_copy,
    } = insertion(settings, context)
    else {
        return paste_last_as_before(ports, text, values, append_text);
    };
    let with_append = crate::append_text::text_to_paste(text.clone(), append_text);
    // Its own hold: a dictation may hold the source at the same time.
    let hold = InputSourceHold::begin(Arc::clone(&input_method));
    // The place the keys after it go to, before the text goes in.
    let window = if then_keys {
        key_window_for(append_text, || ports.key_window())
    } else {
        None
    };
    let outcome = match input_method.insert(&with_append, hold.id()) {
        Ok(inserted) => {
            info!(
                "Inserted the last transcript through DanyWhere's input method (into {:?}).",
                inserted.client
            );
            if then_keys {
                press_append_keys(append_text, |keys| ports.press_keys(keys, window));
            }
            if then_copy {
                // Quietly, as a paste copies.
                if let Err(err) = ports.put_on_clipboard(with_append) {
                    warn!("Inserted the last transcript, but couldn't copy it: {err}");
                }
            }
            PasteLastOutcome::Pasted
        }
        // Nothing more: a paste could put it in twice, and the
        // "Append" keys could send what isn't there.
        Err(failure) if failure.may_have_arrived() => {
            warn!(
                    "DanyWhere's input method didn't confirm the last transcript ({failure:?}); not inserting it another way."
                );
            PasteLastOutcome::Pasted
        }
        Err(failure) => {
            info!(
                    "Couldn't insert the last transcript through DanyWhere's input method ({failure:?}); pasting it."
                );
            paste_last_as_before(ports, text, values, append_text)
        }
    };
    // After the last attempt to insert it.
    drop(hold);
    outcome
}

/// Pastes the last transcript as before the input method, and says how it
/// went.
fn paste_last_as_before<P: PasteLastPorts>(
    ports: &P,
    text: String,
    values: Option<ProfileValues>,
    append_text: &str,
) -> PasteLastOutcome {
    match ports.paste(text, values, append_text) {
        Ok(PasteOutcome::Pasted) => {
            info!("Pasted the last transcript.");
            PasteLastOutcome::Pasted
        }
        Ok(PasteOutcome::Blocked) => {
            error!("Couldn't paste the last transcript: the focused window takes no input");
            PasteLastOutcome::Blocked
        }
        // Nothing cancels it.
        Ok(PasteOutcome::Cancelled) => PasteLastOutcome::Failed("cancelled".to_string()),
        Err(err) => {
            error!("Failed to paste the last transcript: {}", err);
            PasteLastOutcome::Failed(err)
        }
    }
}

/// The place a text is about to go into, asked of `ask` only where
/// `append_text` presses keys after it: they go only there after a wait
/// (`own_keys`).
pub fn key_window_for(
    append_text: &str,
    ask: impl FnOnce() -> Option<FrontWindow>,
) -> Option<FrontWindow> {
    if crate::append_text::for_value(append_text).keys.is_empty() {
        None
    } else {
        ask()
    }
}

/// After a text was inserted through DanyWhere's input method: sends the
/// key presses of its "Append" value `append_text` with `press`, as after a
/// paste. A failure only goes to the log, as after a paste
/// (`clipboard::paste_as_configured`).
pub fn press_append_keys(
    append_text: &str,
    press: impl FnOnce(Vec<AppendKey>) -> Result<(), String>,
) {
    let keys = crate::append_text::for_value(append_text).keys;
    if keys.is_empty() {
        return;
    }
    if let Err(err) = press(keys) {
        warn!("Inserted the text, but the appended key presses failed: {err}");
    }
}

/// Whether the waiting sound plays after a finished dictation while the done
/// sound is off: when the user still has to paste or insert it, which
/// includes a dictation that "Copy Last Transcript" put on the clipboard
/// (`put_on_clipboard`).
pub fn plays_waiting_sound(
    settings: &AppSettings,
    service_available: bool,
    put_on_clipboard: bool,
) -> bool {
    put_on_clipboard || dictation_waits_for_user(settings, service_available)
}

/// How a dictation ended, as far as the sound after it is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DictationEnd {
    /// Whether its text was delivered (`Typed`), or why not.
    pub outcome: crate::dictation_flow::TranscriptionOutcome,
    /// Escape was pressed for this dictation.
    pub cancelled: bool,
    /// The service call that ended the dictation inserted it right away.
    pub inserted_by_service: bool,
    /// DanyWhere's input method inserted it into the application in front,
    /// also without Accessibility: nothing waits.
    pub inserted_by_input_method: bool,
    /// "Copy Last Transcript", or an app that missed the dictation shortcut,
    /// put its text on the clipboard.
    pub put_on_clipboard: bool,
    /// No newer dictation has started since (it would hear the sound).
    pub owns_ui: bool,
}

/// The one sound that ends a dictation, if any.
///
/// With the done sound on (the default) every dictation whose text was
/// delivered ends with it, however it was delivered: pasted, inserted by the
/// service, left on the clipboard, waiting for the service, or only kept in
/// the History. The user's wish (2026-11-15): it says that everything is
/// done, post-processing included, and makes no difference between pasted
/// and on the clipboard. It replaces the waiting sound for dictations, so a
/// dictation the user still has to paste never plays two sounds; the overlay
/// still says where the text waits. With the done sound off only a
/// dictation the user still has to paste or insert plays the waiting sound,
/// as before.
///
/// Nothing plays when no text came out or pasting failed (a notice says so),
/// after Escape, once a newer dictation has started (it would record the
/// sound), or while the feedback sounds are off.
pub fn sound_after_dictation(
    settings: &AppSettings,
    service_available: bool,
    end: DictationEnd,
) -> Option<SoundType> {
    if !settings.audio_feedback
        || end.outcome != crate::dictation_flow::TranscriptionOutcome::Typed
        || end.cancelled
        || !end.owns_ui
    {
        None
    } else if settings.done_sound {
        Some(SoundType::Done)
    } else if !end.inserted_by_service
        && !end.inserted_by_input_method
        && plays_waiting_sound(settings, service_available, end.put_on_clipboard)
    {
        Some(SoundType::Clipboard)
    } else {
        None
    }
}

/// What the overlay shows after a finished dictation: where its text waits
/// when it was not pasted, and for how long. `None`: the overlay just hides
/// (pasted, kept only in the History, or the notice switched off).
pub fn overlay_after_dictation(
    settings: &AppSettings,
    service_available: bool,
) -> Option<(DictationNotice, std::time::Duration)> {
    overlay_after(dictation_target(settings, service_available), settings)
}

/// [`overlay_after_dictation`] for a dictation that went to `target`, with
/// the notice time of `settings`.
pub fn overlay_after(
    target: DictationTarget,
    settings: &AppSettings,
) -> Option<(DictationNotice, std::time::Duration)> {
    Some((notice_for(target)?, clipboard_notice_duration(settings)?))
}

/// Ends the overlay after a finished dictation as `after` says
/// ([`overlay_after_dictation`]; in the app
/// `app_delivery::finish_overlay_after_dictation`); `ready_keys` gives the "Insert Last
/// Dictation" shortcut, asked only for the "ready" notice.
pub fn show_overlay_after(
    surface: &dyn Surface,
    after: Option<(DictationNotice, std::time::Duration)>,
    ready_keys: impl FnOnce() -> Option<String>,
) {
    match after {
        Some((DictationNotice::OnClipboard, duration)) => surface.show_clipboard_notice(duration),
        Some((DictationNotice::ReadyToInsert, duration)) => {
            surface.show_ready_notice(ready_keys(), duration)
        }
        None => surface.hide_overlay(),
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod recording_hold_tests {
    use super::{InputSourceHold, RecordingHold};
    use crate::insertion::testing::{inserted, FakeInputMethod};
    use crate::insertion::InputMethod;
    use std::sync::Arc;

    #[test]
    fn two_owners_keep_their_own_hold() {
        let input_method: Arc<dyn InputMethod> =
            Arc::new(FakeInputMethod::new(true, inserted(), |_| {}));
        let one = RecordingHold::default();
        let other = RecordingHold::default();
        one.keep(InputSourceHold::begin(Arc::clone(&input_method)));
        assert!(other.take().is_none(), "the other owner holds nothing");
        assert!(one.take().is_some(), "the owner gets its hold back");
        assert!(one.take().is_none(), "once");
    }

    #[test]
    fn the_id_of_the_running_recordings_hold_is_read_without_taking_it() {
        let input_method: Arc<dyn InputMethod> =
            Arc::new(FakeInputMethod::new(true, inserted(), |_| {}));
        let holds = RecordingHold::default();
        assert_eq!(holds.id(), None, "no recording holds the source");
        let hold = InputSourceHold::begin(Arc::clone(&input_method));
        let id = hold.id();
        holds.keep(hold);
        assert_eq!(holds.id(), Some(id));
        assert_eq!(holds.id(), Some(id), "still there");
        assert_eq!(holds.take().map(|hold| hold.id()), Some(id));
        assert_eq!(holds.id(), None, "handed to its dictation");
    }
}
