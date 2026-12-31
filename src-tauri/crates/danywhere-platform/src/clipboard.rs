use crate::clipboard_snapshot::ClipboardSnapshot;
use crate::input;
use crate::platform_host::{ClipboardImage, Host, PlatformHost};
#[cfg(target_os = "linux")]
use danywhere_core::settings::TypingTool;
use danywhere_core::settings::{AppSettings, PasteMethod};
use enigo::Enigo;
use log::info;
use std::sync::mpsc;
use std::time::Duration;

use crate::own_keys_out::TextWay;
use danywhere_core::own_keys::After;

mod external_script;
use external_script::paste_via_external_script;
mod held_key;
pub(crate) use held_key::until_up;
pub use held_key::PasteCaller;
use held_key::{text_can_go, text_held};
mod paste_turn;
use paste_turn::PasteTurn;
pub(crate) use paste_turn::PASTE_WAITS;
pub use paste_turn::{PasteLock, Waits};

#[cfg(target_os = "linux")]
use crate::utils::is_wayland;

#[cfg(target_os = "linux")]
pub(crate) mod linux_tools;
#[cfg(target_os = "linux")]
mod own_modifiers;
#[cfg(target_os = "linux")]
pub use linux_tools::get_available_typing_tools;
#[cfg(target_os = "linux")]
use linux_tools::{is_wl_copy_available, try_direct_typing_linux, write_clipboard_via_wl_copy};
#[cfg(target_os = "linux")]
use own_modifiers::{send_paste_chord, type_through};

/// Serializes pastes: overlapping ones would restore each other's transcript as
/// the user's clipboard. Only taken by `paste` and, DanyWhere, by
/// `leave_on_clipboard`, the person's copies (`clipboard_copy`, with a time
/// limit) and a
/// paste's restore (`clipboard_restore`), which never run on the main thread.
/// A dictation's paste waits for it within a limit (`paste_turn`).
static PASTE_LOCK: PasteLock = PasteLock::new();

/// DanyWhere: the lock pastes hold, for the person's copies
/// (`clipboard_copy`) and a paste's restore in the background
/// (`clipboard_restore`).
pub fn paste_lock() -> &'static PasteLock {
    &PASTE_LOCK
}

/// DanyWhere: the pastes' turn for a dictation's paste that may hold it
/// `may_take`: once the pastes that waited before it are done, or, where
/// one holds it past what it said it may take, an error, so its dictation
/// says that its text wasn't pasted rather than wait for ever
/// (`paste_turn`). `told` hears how long the wait may still last and, once
/// the turn is its own, `may_take`: the dictation's keeper holds the keys
/// typed meanwhile that long (`typed_keys::Keeper::on_step`).
fn paste_turn(
    may_take: Duration,
    told: &dyn Fn(Duration),
) -> Result<PasteTurn<'static>, InsertError> {
    PASTE_LOCK
        .take(may_take, PASTE_WAITS, told)
        .map_err(InsertError::from)
}

// DanyWhere: a paste's error says whether DanyWhere's own way of pressing
// keys broke (a lock poisoned by a panic, the main thread gone, a paste
// method it doesn't know), which the notice offers to report
// (`InsertError::ours`).
use danywhere_core::insertion::InsertError;

/// Runs `f` with the shared Enigo on the main thread (macOS TIS APIs require it)
/// and waits for the result. Runs inline if already on the main thread, so no deadlock.
/// DanyWhere: what fails on the way to `f` is DanyWhere's own
/// ([`InsertError::ours`]), what `f` says is not.
pub(crate) fn with_enigo<T: Send + 'static>(
    host: &Host,
    f: impl FnOnce(&mut Enigo) -> Result<T, String> + Send + 'static,
) -> Result<T, InsertError> {
    let (tx, rx) = mpsc::sync_channel(1);
    let app = host.clone();
    host.run_on_main_thread(Box::new(move || {
        let result = (|| {
            let enigo_state = app
                .enigo()
                .ok_or_else(|| InsertError::from("Enigo state not initialized"))?;
            let mut enigo = enigo_state
                .0
                .lock()
                .map_err(|e| InsertError::ours(format!("Failed to lock Enigo: {}", e)))?;
            f(&mut enigo).map_err(InsertError::from)
        })();
        let _ = tx.send(result);
    }))
    .map_err(|e| InsertError::ours(format!("Failed to run input on the main thread: {}", e)))?;
    // A dropped closure (event loop shutting down) closes the channel.
    rx.recv()
        .map_err(|_| InsertError::ours("Main thread dropped the input request"))?
}

pub(crate) fn write_text_to_clipboard(host: &dyn PlatformHost, text: &str) -> Result<(), String> {
    // Any text but a dictation to insert stays.
    crate::clipboard_copy::own_write_as(host, crate::clipboard_copy::OwnWrite::Own, || {
        write_text_now(host, text, false)
    })
}

/// DanyWhere: the text of a paste, which is only on the clipboard to be
/// inserted: marked as transient and kept on this computer where the
/// platform can ([`PlatformHost::clipboard_write_transient_text`]).
/// `kind`: [`crate::clipboard_copy::OwnWrite::Pasted`], or `PastedOver`
/// where the paste took an earlier paste's restore over.
fn write_inserted_text_to_clipboard(
    host: &dyn PlatformHost,
    text: &str,
    kind: crate::clipboard_copy::OwnWrite,
) -> Result<(), String> {
    crate::clipboard_copy::own_write_as(host, kind, || write_text_now(host, text, true))
}

fn write_text_now(host: &dyn PlatformHost, text: &str, transient: bool) -> Result<(), String> {
    // DanyWhere: a dictation to insert goes through the host where it saves
    // the whole clipboard (Wayland with data-control), which marks it and
    // knows whether its offer still holds the clipboard.
    #[cfg(target_os = "linux")]
    if is_wayland()
        && is_wl_copy_available()
        && !(transient && crate::clipboard_snapshot::whole_clipboard())
    {
        info!("Using wl-copy for clipboard write on Wayland");
        return through_tool_else_host(
            || write_clipboard_via_wl_copy(text),
            || write_through_host(host, text, transient),
        );
    }

    write_through_host(host, text, transient)
}

fn write_through_host(host: &dyn PlatformHost, text: &str, transient: bool) -> Result<(), String> {
    if transient {
        host.clipboard_write_transient_text(text)
    } else {
        host.clipboard_write_text(text)
    }
    .map_err(|e| format!("Failed to write to clipboard: {}", e))
}

/// DanyWhere: a write through a clipboard tool (wl-copy), and through the
/// plugin where the tool fails.
#[cfg(target_os = "linux")]
fn through_tool_else_host(
    tool: impl FnOnce() -> Result<(), String>,
    host: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    tool().or_else(|e| {
        log::warn!("{e}; writing the clipboard through the plugin instead");
        host()
    })
}

fn finish_clipboard_paste(
    paste_result: Result<(), String>,
    paste_delay_after_ms: u64,
    restore_clipboard: impl FnOnce(),
) -> Result<(), String> {
    std::thread::sleep(Duration::from_millis(paste_delay_after_ms));
    restore_clipboard();
    paste_result
}

/// What a paste through the clipboard found there before it, and puts back
/// after it ([`save_clipboard`], [`restore_clipboard`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SavedClipboard {
    /// DanyWhere: every item with every type, where the platform saves them
    /// (macOS, `clipboard_snapshot`): put back as they were.
    Full(ClipboardSnapshot),
    /// Text, put back as plain text.
    Text(String),
    /// DanyWhere: text with marks of nspasteboard.org, such as a password a
    /// password manager copied as concealed: put back with the same marks,
    /// so clipboard managers keep skipping it (review task Z).
    MarkedText { text: String, marks: Vec<String> },
    /// An image and no text, put back as an image.
    Image(ClipboardImage),
    /// Nothing at all: emptied again after the paste.
    Empty,
    /// DanyWhere: something DanyWhere can't read back (a file copied in the
    /// Finder or Explorer, an app's own format, a read that failed), or a
    /// clipboard the platform can't tell empty. The paste replaces it
    /// either way, so the dictation stays on the clipboard afterwards
    /// rather than an empty clipboard: the user's content is gone in both
    /// cases, the dictation can still be pasted by hand where the paste
    /// missed, and clearing wouldn't take it back from clipboard managers,
    /// which saw it during the paste (review finding 28).
    Unsaved,
}

/// What the clipboard holds now, for [`restore_clipboard`] after a paste.
pub(crate) fn save_clipboard(host: &dyn PlatformHost) -> SavedClipboard {
    // DanyWhere: the whole clipboard first; past its limits (or where the
    // platform has no such read) text or an image as before.
    save_whole(host).unwrap_or_else(|| save_text_or_image(host))
}

/// [`save_clipboard`] on the main thread, which doesn't wait for a program
/// that promised a type and answers late: an error where the whole
/// clipboard's read was given up and still waits for one. The text may be
/// that program's too, and reading it would hold every window up, so the
/// caller leaves the clipboard alone and the paste's own thread saves it.
#[cfg(target_os = "macos")]
pub(crate) fn save_clipboard_on_main_thread(
    host: &dyn PlatformHost,
) -> Result<SavedClipboard, String> {
    if let Some(saved) = save_whole(host) {
        return Ok(saved);
    }
    if crate::pasteboard_turn::a_read_waits_for_a_promise() {
        return Err("the clipboard still waits for the program that promised its content".into());
    }
    Ok(save_text_or_image(host))
}

/// The whole clipboard; none where the host can't read it, or not within
/// its limits.
fn save_whole(host: &dyn PlatformHost) -> Option<SavedClipboard> {
    let snapshot = host.clipboard_snapshot()?;
    Some(if snapshot.is_empty() {
        SavedClipboard::Empty
    } else {
        SavedClipboard::Full(snapshot)
    })
}

/// The clipboard's text or image.
fn save_text_or_image(host: &dyn PlatformHost) -> SavedClipboard {
    if let Some(text) = host.clipboard_read_text().ok().filter(|t| !t.is_empty()) {
        let marks = match host.clipboard_marks() {
            Some(marks) => marks,
            // Never put a text back unmarked whose marks couldn't be read:
            // it may be a password.
            None => {
                let marks = host.clipboard_keep_out_marks();
                info!(
                    "The clipboard's marks couldn't be read; its text goes back marked {marks:?}"
                );
                marks
            }
        };
        if marks.is_empty() {
            return SavedClipboard::Text(text);
        }
        info!("The clipboard's text is marked {marks:?}; it goes back with these marks");
        return SavedClipboard::MarkedText { text, marks };
    }
    // Only probe for an image when there is no text to restore. Text is by far the
    // common case, and reading an image decodes the full bitmap, so this keeps the
    // text path exactly as cheap as it was before.
    if let Ok(image) = host.clipboard_read_image() {
        return SavedClipboard::Image(image);
    }
    // DanyWhere: the plugin reads only text and images, and says the same for
    // an empty clipboard and for one holding anything else.
    match host.clipboard_is_empty() {
        Ok(true) => SavedClipboard::Empty,
        Ok(false) => {
            info!("The clipboard holds something DanyWhere can't put back; the dictation stays on it after the paste");
            SavedClipboard::Unsaved
        }
        Err(e) => {
            info!("Can't tell whether the clipboard is empty ({e}); the dictation stays on it after the paste");
            SavedClipboard::Unsaved
        }
    }
}

/// Puts back what [`save_clipboard`] found, after a paste.
pub(crate) fn restore_clipboard(host: &dyn PlatformHost, saved: &SavedClipboard) {
    crate::clipboard_copy::own_write_as(host, crate::clipboard_copy::OwnWrite::PutBack, || {
        restore_now(host, saved)
    });
}

fn restore_now(host: &dyn PlatformHost, saved: &SavedClipboard) {
    match saved {
        SavedClipboard::Full(snapshot) => {
            if let Err(e) = host.clipboard_restore_snapshot(snapshot) {
                log::warn!("Could not put the whole clipboard back ({e})");
            }
        }
        // Noted once, as the restore it is (`restore_clipboard`), not as
        // a write of DanyWhere's own text inside it.
        SavedClipboard::Text(text) => {
            let _ = write_text_now(host, text, false);
        }
        SavedClipboard::MarkedText { text, marks } => {
            if let Err(e) = host.clipboard_write_marked_text(text, marks) {
                // Never put a password back unmarked.
                log::warn!(
                    "Could not put the marked text back on the clipboard ({e}); emptying it"
                );
                let _ = host.clipboard_clear();
            }
        }
        SavedClipboard::Image(image) => {
            info!("Restoring image to clipboard");
            let _ = host.clipboard_write_image(image);
        }
        // Nothing was there to begin with — don't leave the transcription behind.
        SavedClipboard::Empty => {
            let _ = host.clipboard_clear();
        }
        SavedClipboard::Unsaved => {}
    }
}

/// Pastes text using the clipboard: saves current content, writes text, sends paste keystroke, restores clipboard.
///
/// DanyWhere: where the platform counts the clipboard's changes (macOS,
/// Windows, Linux where DanyWhere holds the clipboard itself), the old
/// content comes back in the background once the app in front could pick
/// up the dictation (`clipboard_restore`), and the paste returns as soon as
/// the keys are out; elsewhere (GNOME on Wayland) after
/// `paste_delay_after_ms`, as before.
///
/// DanyWhere: `false` where the person's key would take the paste's keys
/// ([`text_held`]), gone down since the text was put on the clipboard: nothing
/// went out, and the clipboard holds the old content again.
fn paste_via_clipboard(
    text: &str,
    host: &Host,
    paste_method: &PasteMethod,
    paste_delay_ms: u64,
    paste_delay_after_ms: u64,
) -> Result<bool, InsertError> {
    // DanyWhere: whether the paste keys broke inside DanyWhere, which the
    // clipboard's steps around them never do.
    let mut keys_ours = false;
    let mut kept_back = false;
    let pasted = paste_via_clipboard_with(
        text,
        host,
        paste_method,
        paste_delay_ms,
        paste_delay_after_ms,
        crate::clipboard_restore::PICKUP_WINDOW,
        |method| {
            kept_back = text_held(host);
            if kept_back {
                return Err("the person holds a key now".to_string());
            }
            send_paste_keys(host, method).map_err(|error| {
                keys_ours = error.ours;
                error.message
            })
        },
    );
    if kept_back {
        return Ok(false);
    }
    pasted.map(|()| true).map_err(|message| InsertError {
        message,
        ours: keys_ours,
    })
}

/// Sends the paste key combination: on Linux through the first of the
/// host's ways that takes it (`PlatformHost::key_ways`,
/// `linux_tools::key_ways`), the tools first and Enigo last; elsewhere
/// with Enigo.
fn send_paste_keys(host: &Host, paste_method: &PasteMethod) -> Result<(), InsertError> {
    let enigo = |paste_method: PasteMethod| {
        // The legacy path cannot detect a mistimed chord, so it keeps the
        // conservative 100ms modifier hold.
        let send: fn(&mut Enigo, u64) -> Result<(), String> = match paste_method {
            PasteMethod::CtrlV => input::send_paste_ctrl_v,
            PasteMethod::CtrlShiftV => input::send_paste_ctrl_shift_v,
            PasteMethod::ShiftInsert => input::send_paste_shift_insert,
            _ => {
                return Err(InsertError::ours(
                    "Invalid paste method for clipboard paste",
                ))
            }
        };
        with_enigo(host, move |enigo| send(enigo, 100))
    };

    #[cfg(target_os = "linux")]
    {
        use danywhere_core::own_keys::KeyWay;
        use linux_tools::WayFailure;
        let ways = host.key_ways();
        let chord = linux_tools::Chord::paste(paste_method);
        let own = host.own_keys();
        let modifiers = chord
            .as_ref()
            .map(linux_tools::Chord::held_modifiers)
            .unwrap_or_else(|_| danywhere_core::key_combo::Modifiers::empty());
        let mut aside = host.step_aside();
        // DanyWhere: whether each way that failed broke inside DanyWhere,
        // so a tool that failed first keeps the failure the person's.
        let mut failed = Vec::new();
        let sent = send_paste_chord(
            own.as_ref(),
            |way| host.own_modifiers_heard(&[way]),
            aside.as_mut(),
            &ways,
            modifiers,
            |way| {
                let (sent, ours) = match way {
                    KeyWay::Enigo => match enigo(*paste_method) {
                        Ok(()) => (Ok(()), false),
                        Err(error) => (Err(WayFailure::Failed(error.message)), error.ours),
                    },
                    tool => (
                        chord
                            .clone()
                            .map_err(WayFailure::from)
                            .and_then(|chord| linux_tools::send_chord_via(tool, chord, true)),
                        false,
                    ),
                };
                if sent.is_err() {
                    failed.push(ours);
                }
                sent
            },
        );
        sent.map(|_| ())
            .map_err(|message| InsertError::of_ways(message, &failed))
    }

    #[cfg(not(target_os = "linux"))]
    enigo(*paste_method)
}

/// [`paste_via_clipboard`] with the paste keys sent by `send_paste_keys`
/// and the time the app in front gets to pick up the dictation
/// (`pickup_window`), so tests need neither keys nor a second's wait.
pub(crate) fn paste_via_clipboard_with(
    text: &str,
    host: &Host,
    paste_method: &PasteMethod,
    paste_delay_ms: u64,
    paste_delay_after_ms: u64,
    pickup_window: Duration,
    send_paste_keys: impl FnOnce(&PasteMethod) -> Result<(), String>,
) -> Result<(), String> {
    // DanyWhere: while an earlier paste's restore is still pending, the
    // clipboard holds that dictation; the user's content is the pending one.
    // DanyWhere: a copy that stops waiting for this paste is what stays,
    // also one that goes on the clipboard while it is being saved: then
    // the copy is what goes back.
    let copies_before = crate::clipboard_restore::copied_over(&**host);
    let crate::clipboard_restore::Saved {
        clipboard: mut saved,
        mut taken_over,
    } = crate::clipboard_restore::take_saved(&**host);
    let copies = crate::clipboard_restore::copied_over(&**host);
    if copies != copies_before {
        info!("A copy went on the clipboard while the paste saved it; the copy goes back");
        saved = save_clipboard(&**host);
        taken_over = false;
    }
    let copy_came = || crate::clipboard_restore::copied_over(&**host) != copies;

    // Shift+Insert reads PRIMARY in many terminals and the clipboard in GUI
    // apps, so put the transcript on both. Only for Shift+Insert: Ctrl+V never
    // reads PRIMARY, and writing it replaces the user's highlighted text.
    #[cfg(target_os = "linux")]
    let primary = host.primary_selection().unwrap_or_default();
    #[cfg(target_os = "linux")]
    let saved_primary = if *paste_method == PasteMethod::ShiftInsert {
        let saved = primary.save();
        match primary.write(text) {
            Ok(()) => Some(saved),
            Err(e) => {
                log::warn!("Could not put the transcript on the primary selection: {e}");
                None
            }
        }
    } else {
        None
    };

    // Write text to clipboard first; on Linux, a failure gives the primary
    // selection back first.
    let written = write_inserted_text_to_clipboard(
        &**host,
        text,
        if taken_over {
            crate::clipboard_copy::OwnWrite::PastedOver
        } else {
            crate::clipboard_copy::OwnWrite::Pasted
        },
    );
    #[cfg(target_os = "linux")]
    if let Err(e) = written {
        if let Some(saved) = saved_primary {
            primary.restore(saved);
        }
        return Err(e);
    }
    #[cfg(not(target_os = "linux"))]
    written?;
    // DanyWhere: the change count with the dictation on the clipboard; a
    // different one later means something else was put there since.
    let change_count = host.clipboard_change_count();

    std::thread::sleep(Duration::from_millis(paste_delay_ms));

    // Capture key injection errors so the original clipboard is restored before
    // propagating them to the caller.
    let paste_result = send_paste_keys(paste_method);

    // DanyWhere: the keys are out, and the app in front reads the clipboard
    // whenever it gets to them; put the old content back once it could
    // have. Keys that failed are never read: that restore comes at once.
    #[cfg(target_os = "linux")]
    let primary_untouched = saved_primary.is_none();
    #[cfg(not(target_os = "linux"))]
    let primary_untouched = true;
    let saved = if paste_result.is_ok() && primary_untouched && !copy_came() {
        let wait = crate::clipboard_restore::wait_after_keys(
            Duration::from_millis(paste_delay_after_ms),
            pickup_window,
        );
        match crate::clipboard_restore::schedule(host, saved, change_count, wait) {
            Ok(()) => return Ok(()),
            Err(saved) => saved,
        }
    } else {
        saved
    };

    finish_clipboard_paste(paste_result, paste_delay_after_ms, || {
        // Restore original clipboard content even when key injection failed.
        // Text takes priority so this path stays identical to the previous behavior;
        // an image is only restored when the clipboard held no text at all, which is
        // the case that used to silently wipe screenshots.
        // DanyWhere: the whole clipboard only where nobody wrote since the
        // dictation did (the scheduled restore asks the same).
        if copy_came()
            || matches!(saved, SavedClipboard::Full(_))
                && host.clipboard_change_count() != change_count
        {
            info!("The clipboard changed since the paste; leaving it as it is");
        } else {
            restore_clipboard(&**host, &saved);
        }
        #[cfg(target_os = "linux")]
        if let Some(saved) = saved_primary {
            primary.restore(saved);
        }
    })
}

/// Types text directly by simulating individual key presses: by which way,
/// for the keys after it.
fn paste_direct(
    text: &str,
    host: &Host,
    #[cfg(target_os = "linux")] typing_tool: TypingTool,
) -> Result<TextWay, InsertError> {
    #[cfg(target_os = "linux")]
    {
        let own = host.own_keys();
        let mut aside = host.step_aside();
        let mut typed = |way, typing: &mut dyn FnMut() -> Result<(), String>| {
            type_through(
                own.as_ref(),
                host.own_modifiers_heard(&[way]),
                aside.as_mut(),
                way,
                typing,
            )
        };
        if let Some(way) = try_direct_typing_linux(text, typing_tool, &mut typed)? {
            return Ok(way);
        }
        info!("Falling back to enigo for direct text input");
    }

    let text = text.to_string();
    with_enigo(host, move |enigo| input::paste_text_direct(enigo, &text))?;
    Ok(TextWay::Other)
}

/// DanyWhere: `append_text::keys_after_paste` for a dictation's `settings`: their paste method,
/// and whether DanyWhere may simulate key presses (`accessibility`).
fn keys_after_paste_for(
    append: &danywhere_core::append_text::Append,
    settings: &AppSettings,
) -> Vec<danywhere_core::append_text::AppendKey> {
    danywhere_core::append_text::keys_after_paste(
        append,
        settings.paste_method,
        !crate::accessibility::state(settings).can_simulate_input(),
    )
}

/// Sends the "Append" field's `keys` in their order (DanyWhere,
/// `append_text`), each the way the host's reach lets it reach the
/// application in front past the shortcuts (`own_keys_out`), only into
/// `place`, the window in front before the text went in; `after` is what went
/// in before them. Call from a worker thread, with [`PASTE_LOCK`] held, so it
/// can't fall into the next text's paste.
fn send_keys(
    host: &Host,
    keys: &[danywhere_core::append_text::AppendKey],
    place: danywhere_core::own_keys::Place,
    text: TextWay,
    after: After,
    caller: &dyn PasteCaller,
) -> Result<(), danywhere_core::own_keys::Unsent> {
    if let Some(own) = host.own_keys() {
        own.go_after(after);
    }
    crate::own_keys_out::send(host, keys, place, text, caller)
}

fn should_send_auto_submit(auto_submit: bool, paste_method: PasteMethod) -> bool {
    auto_submit && paste_method != PasteMethod::None
}

// DanyWhere: what [`paste_with_values`] did with the text, and whether a
// paste method sends keystrokes; in the core since the dictation ports were
// cleaned (`insertion`).
use danywhere_core::insertion::{sends_keys, PasteOutcome};

/// Pastes `text` into the focused app. Call from a worker thread, never the main
/// thread: it sleeps between steps (input injection hops via `with_enigo`).
///
/// DanyWhere: with the profile values of the dictation whose text it is,
/// taken while it ran (its profile ends when the transcription task
/// returns, which can be before this paste reads the settings), and the
/// "Append" text of the end shortcut it ended with (`end_keys`). `caller`
/// hears of its waits and may cancel it (`held_key`).
pub fn paste_with_values(
    text: String,
    host: Host,
    values: Option<danywhere_core::profiles::ProfileValues>,
    append_text: &str,
    caller: &dyn PasteCaller,
) -> Result<PasteOutcome, InsertError> {
    paste_into(
        text,
        host,
        values,
        append_text,
        KeyWindow::BeforeThePaste,
        caller,
    )
}

/// DanyWhere: where the "Append" value's key presses after a text go only
/// (`own_keys_out`): the place in front right before the paste, or the one
/// the caller took before, for what an end appends before the dictation's text
/// or after it.
#[derive(Clone)]
enum KeyWindow {
    BeforeThePaste,
    Taken(Option<danywhere_core::own_keys::FrontWindow>, After),
}

/// [`paste_with_values`] with the place its key presses go to.
fn paste_into(
    text: String,
    host: Host,
    values: Option<danywhere_core::profiles::ProfileValues>,
    append_text: &str,
    key_window: KeyWindow,
    caller: &dyn PasteCaller,
) -> Result<PasteOutcome, InsertError> {
    let settings = || {
        danywhere_core::app_profiles::with_values(
            &danywhere_core::settings_access::read(&*host),
            values.as_ref(),
        )
    };
    loop {
        // DanyWhere: before its turn, since the person may hold the key for a
        // whole dictation: they can copy meanwhile.
        if text_held(&host)
            && settings().paste_method != PasteMethod::None
            && !text_can_go(&host, caller)
        {
            return Ok(PasteOutcome::Cancelled);
        }
        let _paste = paste_turn(
            danywhere_core::delivery::insert_limit(&text, append_text),
            &|limit| caller.waits(limit),
        )?;
        let settings = settings();
        if settings.paste_method != PasteMethod::None && text_held(&host) {
            continue;
        }

        // Windows drops the keystrokes Handy sends to an elevated window and may
        // not say so, so ask before pasting instead of trusting the result. The
        // paste still runs as usual; only what Handy reports changes.
        let blocked =
            sends_keys(settings.paste_method) && crate::utils::foreground_window_is_elevated();
        let (text, host, window) = (text.clone(), host.clone(), key_window.clone());
        let result = paste_as_configured(text, host, settings, append_text, window, caller);
        if result == Ok(false) {
            continue;
        }
        if !blocked {
            return result.map(|_| PasteOutcome::Pasted);
        }
        if let Err(e) = result {
            log::warn!("Paste into an elevated window failed: {e}");
        }
        return Ok(PasteOutcome::Blocked);
    }
}

/// DanyWhere: pastes only what an end appends (`append_text`, its text and
/// then its key presses), before a dictation's text or after it went in on its
/// own, as `after` says (a freer order of the end's steps,
/// `dictation_flow::by_steps`). An "Append" value without text only presses its
/// keys: an empty paste would put nothing on the clipboard. The keys go only
/// into `window`, the place taken before; since then the person could switch
/// windows (`own_keys::Place`).
pub fn paste_append_with_values(
    host: Host,
    values: Option<danywhere_core::profiles::ProfileValues>,
    append_text: &str,
    window: Option<danywhere_core::own_keys::FrontWindow>,
    after: After,
    caller: &dyn PasteCaller,
) -> Result<PasteOutcome, InsertError> {
    let append = danywhere_core::append_text::for_value(append_text);
    if !append.text.is_empty() {
        return paste_into(
            String::new(),
            host,
            values,
            append_text,
            KeyWindow::Taken(window, after),
            caller,
        );
    }
    let _paste = paste_turn(
        danywhere_core::delivery::insert_limit("", append_text),
        &|limit| caller.waits(limit),
    )?;
    let settings = danywhere_core::app_profiles::with_values(
        &danywhere_core::settings_access::read(&*host),
        values.as_ref(),
    );
    let keys = keys_after_paste_for(&append, &settings);
    if should_send_auto_submit(!keys.is_empty(), settings.paste_method) {
        std::thread::sleep(Duration::from_millis(50));
        // DanyWhere: a key that isn't sent is told as such
        // (`own_keys_out::send`, `KeyNotSent`), not as a failed paste.
        let place = danywhere_core::own_keys::Place::before_a_pause(window);
        if let Err(unsent) = send_keys(&host, &keys, place, TextWay::Other, after, caller) {
            log::warn!("The appended key presses weren't sent: {unsent}");
            if unsent.why == danywhere_core::own_keys::Why::Cancelled {
                return Ok(PasteOutcome::Cancelled);
            }
        }
    }
    Ok(PasteOutcome::Pasted)
}

/// DanyWhere: puts a dictation's `text`, its "Append" text included, on the
/// clipboard without pasting it, where DanyWhere doesn't paste
/// (`delivery::delivery_for`): what a paste with method "None" does when
/// the text is to be copied. Takes its turn with pastes, so a paste running
/// meanwhile doesn't put its saved clipboard back over it, nor does an
/// earlier paste's restore still due (`clipboard_restore::forget`).
pub fn leave_on_clipboard(
    host: &dyn PlatformHost,
    text: &str,
    told: &dyn Fn(Duration),
) -> Result<(), String> {
    let _paste =
        paste_turn(danywhere_core::delivery::insert_limit("", ""), told).map_err(|e| e.message)?;
    write_text_to_clipboard(host, text)?;
    crate::clipboard_restore::forget(host);
    Ok(())
}

/// DanyWhere: sends `keys` as `paste_as_configured` sends them after a paste,
/// and takes its turn with pastes as they do: an "Append" value's key presses
/// after a text was inserted through DanyWhere's input method, or a
/// workflow's without a text, as `after` says. They go only into `window`, the
/// place taken before; the input method's wait for its answer came since, a
/// pause the person could switch windows in (`own_keys::Place`). Needs
/// Accessibility (Enigo). Call from a worker thread.
pub fn press_keys(
    host: &Host,
    keys: Vec<danywhere_core::append_text::AppendKey>,
    window: Option<danywhere_core::own_keys::FrontWindow>,
    after: After,
    caller: &dyn PasteCaller,
) -> Result<(), String> {
    if keys.is_empty() {
        return Ok(());
    }
    let may_take = danywhere_core::delivery::insert_limit("", "");
    let _paste = paste_turn(may_take, &|limit| caller.waits(limit)).map_err(|e| e.message)?;
    std::thread::sleep(Duration::from_millis(50));
    send_keys(
        host,
        &keys,
        danywhere_core::own_keys::Place::before_a_pause(window),
        TextWay::Other,
        after,
        caller,
    )
    .map_err(|unsent| unsent.to_string())
}

/// DanyWhere: `false` as [`paste_via_clipboard`] says it.
fn paste_as_configured(
    text: String,
    host: Host,
    settings: AppSettings,
    append_text: &str,
    key_window: KeyWindow,
    caller: &dyn PasteCaller,
) -> Result<bool, InsertError> {
    let paste_method = settings.paste_method;
    let paste_delay_ms = settings.paste_delay_ms;
    let paste_delay_after_ms = settings.paste_delay_after_ms;

    // DanyWhere: the "Append" field instead of the trailing space; its key
    // presses replace auto submit (below).
    let append = danywhere_core::append_text::for_value(append_text);
    let append_keys = keys_after_paste_for(&append, &settings);
    let text = text + &append.text;

    info!(
        "Using paste method: {:?}, delay before: {}ms, delay after: {}ms",
        paste_method, paste_delay_ms, paste_delay_after_ms
    );

    let after = match &key_window {
        KeyWindow::BeforeThePaste => After::Text,
        KeyWindow::Taken(_, after) => *after,
    };

    // DanyWhere: the place the text goes into, taken right before the
    // paste, the typing or the script, unless the caller took it before an
    // earlier part of the text went in, a pause since; the keys go only
    // there after a wait or a pause (`own_keys_out`, `own_keys::Place`).
    // The person's own script is such a pause: it runs as long as it takes.
    let place = match key_window {
        _ if append_keys.is_empty() => danywhere_core::own_keys::Place::default(),
        KeyWindow::BeforeThePaste if paste_method == PasteMethod::ExternalScript => {
            danywhere_core::own_keys::Place::before_a_script(host.front_window())
        }
        KeyWindow::BeforeThePaste => {
            danywhere_core::own_keys::Place::right_before(host.front_window())
        }
        KeyWindow::Taken(window, _) => danywhere_core::own_keys::Place::before_a_pause(window),
    };

    // DanyWhere: a copy that stops waiting for this paste meanwhile is what
    // stays (`clipboard_copy`), also over "Copy to Clipboard" below.
    let copies = crate::clipboard_restore::copied_over(&*host);

    // Perform the paste operation
    let mut text_way = TextWay::Other;
    match paste_method {
        PasteMethod::None => {
            info!("PasteMethod::None selected - skipping paste action");
        }
        PasteMethod::Direct => {
            text_way = paste_direct(
                &text,
                &host,
                #[cfg(target_os = "linux")]
                settings.typing_tool,
            )?;
        }
        PasteMethod::CtrlV | PasteMethod::CtrlShiftV | PasteMethod::ShiftInsert => {
            // Debug-gated receipt-sequenced paste (#502): restore the clipboard
            // after the target actually reads the transcript, not on a timer.
            // On success it fully handles the paste (including auto-submit and
            // clipboard handling) asynchronously; on failure fall through to
            // the legacy path untouched.
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if settings.reliable_paste {
                // DanyWhere: it saves the clipboard itself, so an earlier
                // paste's pending restore comes first.
                crate::clipboard_restore::settle_now(&*host);
                // Runs entirely on the main thread, as it requires.
                let (text, app) = (text.clone(), host.clone());
                let (append_keys, clipboard_handling, window) = (
                    append_keys.clone(),
                    settings.clipboard_handling,
                    place.window.clone(),
                );
                let reliable_result = with_enigo(&host, move |enigo| {
                    crate::paste_tx::try_reliable_paste(
                        &text,
                        &app,
                        &paste_method,
                        enigo,
                        append_keys,
                        window,
                        clipboard_handling,
                    )
                });
                match reliable_result {
                    Ok(()) => return Ok(true),
                    Err(e) => {
                        log::warn!("Reliable paste unavailable ({e}); falling back to legacy paste")
                    }
                }
            }
            if !paste_via_clipboard(
                &text,
                &host,
                &paste_method,
                paste_delay_ms,
                paste_delay_after_ms,
            )? {
                return Ok(false);
            }
        }
        PasteMethod::ExternalScript => {
            let script_path = settings
                .external_script_path
                .as_ref()
                .filter(|p| !p.is_empty())
                .ok_or("External script path is not configured")?;
            // What the script puts on the clipboard is DanyWhere's doing.
            crate::clipboard_copy::own_write(&*host, || {
                paste_via_external_script(&text, script_path)
            })?;
        }
    }

    // DanyWhere: the "Append" field's key presses, in their order.
    if should_send_auto_submit(!append_keys.is_empty(), paste_method) {
        std::thread::sleep(Duration::from_millis(50));
        if let Err(error) = send_keys(&host, &append_keys, place, text_way, after, caller) {
            log::warn!("Paste succeeded, but the appended key presses failed: {error}");
        }
    }

    // After pasting, optionally copy to clipboard based on settings. DanyWhere:
    // not while the dictation waits for the "Insert Last Dictation" service.
    if danywhere_core::delivery::copies_dictation_to_clipboard(
        &settings,
        danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
    ) {
        if crate::clipboard_restore::copied_over(&*host) == copies {
            write_text_to_clipboard(&*host, &text)?;
        } else {
            info!(
                "A copy went on the clipboard during the paste; it stays instead of the dictation"
            );
        }
    }

    Ok(true)
}

#[cfg(test)]
mod held_key_tests;
#[cfg(test)]
mod tests {

    use super::*;
    use std::cell::Cell;

    // DanyWhere: moved here from `append_text` with `keys_after_paste_for`.
    #[test]
    fn a_dictation_sends_its_key_presses_unless_the_user_chose_to_go_without() {
        let append = danywhere_core::append_text::for_value(r"\s{Enter}");
        for (skipped, trusted) in danywhere_core::accessibility_choice::testing::STATES {
            let mut settings = danywhere_core::accessibility_choice::testing::with_choice(
                danywhere_core::settings::get_default_settings(),
                skipped,
            );
            settings.paste_method = PasteMethod::CtrlV;
            let expected = if skipped {
                vec![]
            } else {
                vec![danywhere_core::append_text::AppendKey::Enter]
            };
            assert_eq!(
                danywhere_core::accessibility_choice::testing::with_system_trusted(trusted, || {
                    keys_after_paste_for(&append, &settings)
                }),
                expected,
                "skipped {skipped}, trusted {trusted}"
            );
        }
        let mut settings = danywhere_core::settings::get_default_settings();
        settings.paste_method = PasteMethod::None;
        assert!(keys_after_paste_for(&append, &settings).is_empty());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_clipboard_tool_that_fails_hands_the_text_to_the_plugin() {
        let plugin = Cell::new(0);
        let written = through_tool_else_host(
            || Err("wl-copy failed".into()),
            || {
                plugin.set(plugin.get() + 1);
                Ok(())
            },
        );
        assert_eq!(written, Ok(()));
        assert_eq!(plugin.get(), 1, "the plugin wrote it");

        // A tool that works is all there is.
        let written = through_tool_else_host(
            || Ok(()),
            || {
                plugin.set(plugin.get() + 1);
                Ok(())
            },
        );
        assert_eq!(written, Ok(()));
        assert_eq!(plugin.get(), 1);

        // Where both fail, the plugin's error says why.
        let written = through_tool_else_host(
            || Err("wl-copy failed".into()),
            || Err("no clipboard".into()),
        );
        assert!(written.is_err());
    }

    #[test]
    fn auto_submit_requires_setting_enabled() {
        assert!(!should_send_auto_submit(false, PasteMethod::CtrlV));
        assert!(!should_send_auto_submit(false, PasteMethod::Direct));
    }

    #[test]
    fn auto_submit_skips_none_paste_method() {
        assert!(!should_send_auto_submit(true, PasteMethod::None));
    }

    #[test]
    fn auto_submit_runs_for_active_paste_methods() {
        assert!(should_send_auto_submit(true, PasteMethod::CtrlV));
        assert!(should_send_auto_submit(true, PasteMethod::Direct));
        assert!(should_send_auto_submit(true, PasteMethod::CtrlShiftV));
        assert!(should_send_auto_submit(true, PasteMethod::ShiftInsert));
    }

    #[test]
    fn clipboard_is_restored_before_key_injection_error_is_returned() {
        let restored = Cell::new(false);
        let result = finish_clipboard_paste(Err("input failed".into()), 0, || {
            restored.set(true);
        });

        assert_eq!(result.unwrap_err(), "input failed");
        assert!(restored.get());
    }

    /// The script leaves a child behind that holds its standard output and
    /// runs until the test lets it go, so the paste can only return while
    /// that child still runs: an implementation that waits for the script's
    /// inherited output until it ends never returns before the test gives
    /// up, however busy the machine, and one that doesn't returns whenever
    /// the machine gets to it. One that waits for that output for a while
    /// only would return too, later; it needs the output as a pipe or a
    /// socket, which the script notes, so the test finds it without a time
    /// limit. The child also ends once the test's folder is gone, so a test
    /// that fails leaves nothing running.
    #[cfg(unix)]
    #[test]
    fn external_script_does_not_wait_for_inherited_stdio() {
        use std::sync::mpsc;
        use std::thread;

        let dir = tempfile::tempdir().expect("a folder of the test's own");
        let script_path = dir.path().join("paste.sh");
        let let_go = dir.path().join("let-go");
        let ran = dir.path().join("ran");
        let ended = dir.path().join("ended");
        let read = dir.path().join("read");
        danywhere_core::test_program::write(
            &script_path,
            &format!(
                "#!/bin/sh\n\
                 for out in /dev/stdout /dev/stderr; do \
                 if [ -p \"$out\" ] || [ -S \"$out\" ]; then : > '{read}'; fi; done\n\
                 (while [ -d '{dir}' ] && [ ! -e '{let_go}' ]; do sleep 0.05; done; \
                 : > '{ended}') &\n\
                 : > '{ran}'\n\
                 exit 0\n",
                dir = dir.path().display(),
                let_go = let_go.display(),
                ended = ended.display(),
                ran = ran.display(),
                read = read.display(),
            ),
        );

        let (sender, receiver) = mpsc::channel();
        let script = script_path.to_str().unwrap().to_string();
        thread::spawn(move || {
            sender
                .send(paste_via_external_script("test", &script))
                .expect("send script result");
        });

        // Only a test that fails waits this long.
        let result = receiver.recv_timeout(Duration::from_secs(30));
        std::fs::write(&let_go, b"").expect("let the script's child go");
        let result = result.expect("external script should return without waiting for its child");
        assert!(result.is_ok(), "{result:?}");
        assert!(ran.exists(), "the script ran");
        assert!(
            !read.exists(),
            "the script's output is no pipe or socket the paste could wait on"
        );
        // The child has gone before its folder does.
        let let_go_at = std::time::Instant::now();
        while !ended.exists() {
            assert!(
                let_go_at.elapsed() < Duration::from_secs(30),
                "the script's child ends once it is let go"
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    // A4: the clipboard and the shared Enigo come from the app's host
    // (`platform_host`), not from the `AppHandle`.
    mod through_the_host {
        #[cfg(not(target_os = "linux"))]
        use super::super::paste_via_clipboard;
        use super::super::{
            leave_on_clipboard, paste_with_values, press_keys, restore_clipboard, save_clipboard,
            SavedClipboard,
        };
        use crate::platform_host::testing::{Clip, FakeHost};
        use crate::platform_host::{ClipboardImage, Host};
        use danywhere_core::append_text::AppendKey;
        use danywhere_core::insertion::PasteOutcome;
        use danywhere_core::own_keys::After;
        use danywhere_core::settings::{get_default_settings, ClipboardHandling, PasteMethod};
        use std::sync::{Arc, Mutex};

        #[test]
        fn a_text_left_on_the_clipboard_goes_through_the_host() {
            let (fake, host) = FakeHost::with_settings(&get_default_settings()).host();
            leave_on_clipboard(&*host, "Hallo", &|_| {}).unwrap();
            assert_eq!(fake.clip(), Clip::Text("Hallo".into()));
        }

        #[test]
        fn a_dictation_without_paste_is_copied_with_its_append_text_only_when_wanted() {
            for (handling, expected) in [
                (
                    ClipboardHandling::CopyToClipboard,
                    Clip::Text("Hallo Welt ".into()),
                ),
                (ClipboardHandling::DontModify, Clip::Empty),
            ] {
                let mut settings = get_default_settings();
                settings.paste_method = PasteMethod::None;
                settings.clipboard_handling = handling;
                let (fake, host) = FakeHost::with_settings(&settings).host();
                let outcome =
                    paste_with_values("Hallo Welt".into(), host, None, r"\s", &|_| {}).unwrap();
                assert_eq!(outcome, PasteOutcome::Pasted, "{handling:?}");
                assert_eq!(fake.clip(), expected, "{handling:?}");
            }
        }

        /// A fake host whose clipboard holds `clip`, telling an empty one or
        /// not (`tells_empty`, as macOS and Windows do and GNOME's Wayland
        /// doesn't).
        fn host_holding(clip: Clip, tells_empty: bool) -> (Arc<FakeHost>, Host) {
            FakeHost {
                clipboard: Mutex::new(clip),
                tells_empty,
                ..FakeHost::with_settings(&get_default_settings())
            }
            .host()
        }

        /// What the clipboard holds after a paste of "Hallo Welt" through
        /// it, when it held `clip` before. The fake host has no Enigo, so
        /// the paste keys fail and only the save and the restore run. Not
        /// on Linux, where the paste keys go to the desktop's own tools
        /// before Enigo.
        #[cfg(not(target_os = "linux"))]
        fn after_a_paste(clip: Clip, tells_empty: bool) -> Clip {
            let (fake, host) = host_holding(clip, tells_empty);
            let result = paste_via_clipboard("Hallo Welt", &host, &PasteMethod::CtrlV, 0, 0);
            assert_eq!(result, Err("Enigo state not initialized".into()));
            fake.clip()
        }

        // Review finding 28: the user copied something DanyWhere can't read
        // back (a file in the Finder, an app's own format). It is gone once
        // the dictation is on the clipboard; emptying the clipboard
        // afterwards would lose the dictation too.
        #[cfg(not(target_os = "linux"))]
        #[test]
        fn a_clipboard_holding_what_danywhere_cannot_read_keeps_the_dictation() {
            assert_eq!(
                after_a_paste(Clip::Unreadable("a file copied in the Finder".into()), true),
                Clip::Text("Hallo Welt".into())
            );
        }

        // Where the platform can't tell an empty clipboard (GNOME's Wayland), an
        // unreadable one may have held something: don't empty it.
        #[cfg(not(target_os = "linux"))]
        #[test]
        fn a_clipboard_that_may_not_have_been_empty_keeps_the_dictation() {
            assert_eq!(
                after_a_paste(Clip::Empty, false),
                Clip::Text("Hallo Welt".into())
            );
        }

        #[cfg(not(target_os = "linux"))]
        #[test]
        fn an_empty_clipboard_is_empty_again_after_the_paste() {
            assert_eq!(after_a_paste(Clip::Empty, true), Clip::Empty);
        }

        #[cfg(not(target_os = "linux"))]
        #[test]
        fn a_text_or_an_image_comes_back_after_the_paste() {
            let image = ClipboardImage {
                rgba: vec![0, 0, 0, 255],
                width: 1,
                height: 1,
            };
            for clip in [Clip::Text("vorher".into()), Clip::Image(image)] {
                for tells_empty in [true, false] {
                    assert_eq!(
                        after_a_paste(clip.clone(), tells_empty),
                        clip,
                        "tells empty: {tells_empty}"
                    );
                }
            }
        }

        // The same on every platform, Linux included, without the paste
        // keys: what a paste saves, and what is on the clipboard once it
        // put that back over the dictation.
        #[test]
        fn a_paste_puts_back_what_it_saved_and_empties_only_an_empty_clipboard() {
            let image = ClipboardImage {
                rgba: vec![0, 0, 0, 255],
                width: 1,
                height: 1,
            };
            let dictation = Clip::Text("Hallo Welt".into());
            let unreadable = Clip::Unreadable("a file copied in Explorer".into());
            for (before, tells_empty, saved, after) in [
                (
                    Clip::Text("vorher".into()),
                    true,
                    SavedClipboard::Text("vorher".into()),
                    Clip::Text("vorher".into()),
                ),
                (
                    Clip::Image(image.clone()),
                    true,
                    SavedClipboard::Image(image.clone()),
                    Clip::Image(image.clone()),
                ),
                (Clip::Empty, true, SavedClipboard::Empty, Clip::Empty),
                (
                    Clip::Empty,
                    false,
                    SavedClipboard::Unsaved,
                    dictation.clone(),
                ),
                (
                    unreadable.clone(),
                    true,
                    SavedClipboard::Unsaved,
                    dictation.clone(),
                ),
                (
                    unreadable,
                    false,
                    SavedClipboard::Unsaved,
                    dictation.clone(),
                ),
            ] {
                let label = format!("{before:?}, tells empty: {tells_empty}");
                let (fake, host) = host_holding(before, tells_empty);
                assert_eq!(save_clipboard(&*host), saved, "{label}");
                host.clipboard_write_text("Hallo Welt").unwrap();
                restore_clipboard(&*host, &saved);
                assert_eq!(fake.clip(), after, "{label}");
            }
        }

        /// A password as a password manager copies it: concealed from
        /// clipboard managers (nspasteboard.org).
        fn concealed_password() -> Clip {
            Clip::MarkedText {
                text: "geheim".into(),
                marks: vec!["org.nspasteboard.ConcealedType".into()],
            }
        }

        // Task Z: put back unmarked, clipboard managers would keep the
        // password, and the password manager wouldn't clear it any more.
        #[cfg(not(target_os = "linux"))]
        #[test]
        fn a_concealed_password_comes_back_concealed_after_a_paste() {
            assert_eq!(
                after_a_paste(concealed_password(), true),
                concealed_password()
            );
        }

        #[test]
        fn a_concealed_password_keeps_its_marks_when_it_is_put_back() {
            let (fake, host) = host_holding(concealed_password(), true);
            let saved = save_clipboard(&*host);
            host.clipboard_write_text("Hallo Welt").unwrap();
            restore_clipboard(&*host, &saved);
            assert_eq!(fake.clip(), concealed_password());
        }

        // A password whose marks couldn't be read (AppKit raised, Windows'
        // clipboard was held open) is never put back as unmarked text:
        // clipboard managers would keep it.
        #[test]
        fn a_text_whose_marks_cant_be_read_comes_back_kept_out_of_clipboard_managers() {
            let (fake, host) = FakeHost {
                clipboard: Mutex::new(concealed_password()),
                marks_readable: false,
                ..FakeHost::with_settings(&get_default_settings())
            }
            .host();
            let saved = save_clipboard(&*host);
            assert_eq!(
                saved,
                SavedClipboard::MarkedText {
                    text: "geheim".into(),
                    marks: FakeHost::KEEP_OUT.iter().map(|m| m.to_string()).collect(),
                }
            );
            host.clipboard_write_text("Hallo Welt").unwrap();
            restore_clipboard(&*host, &saved);
            assert_eq!(
                fake.clip(),
                Clip::MarkedText {
                    text: "geheim".into(),
                    marks: FakeHost::KEEP_OUT.iter().map(|m| m.to_string()).collect(),
                }
            );
        }

        // The receipt-sequenced paste saves on the main thread, which waits
        // for no program: behind a whole read that was given up and still
        // waits for a promised type, it saves nothing, and saves as ever
        // once that read is over.
        #[cfg(target_os = "macos")]
        #[test]
        fn the_main_thread_saves_nothing_while_a_given_up_read_waits_for_a_promise() {
            use crate::clipboard::save_clipboard_on_main_thread;
            let _alone = crate::pasteboard_turn::alone();
            let (_, host) = FakeHost {
                clipboard: Mutex::new(Clip::Text("Mein Text".into())),
                ..FakeHost::with_settings(&get_default_settings())
            }
            .host();
            let (held, holding) = std::sync::mpsc::channel();
            let (release, released) = std::sync::mpsc::channel::<()>();
            let read = std::thread::spawn(move || {
                let until = std::time::Instant::now() + Duration::from_secs(1);
                crate::pasteboard_turn::in_turn_until("the test's whole read", until, || {
                    crate::pasteboard_turn::asking_a_program(until, || {
                        held.send(()).unwrap();
                        let _ = released.recv_timeout(Duration::from_secs(10));
                    })
                })
            });
            holding.recv().unwrap();
            let behind = save_clipboard_on_main_thread(&*host);
            release.send(()).unwrap();
            read.join().unwrap().unwrap();
            assert!(behind.is_err(), "{behind:?}");
            assert_eq!(
                save_clipboard_on_main_thread(&*host),
                Ok(SavedClipboard::Text("Mein Text".into()))
            );
        }

        // Where the platform saves the whole clipboard (macOS, Windows, X11,
        // Wayland with data-control), a
        // paste puts it back as it was, and marks the dictation it inserts.

        use crate::clipboard_snapshot::ClipboardSnapshot;

        fn formatted() -> Clip {
            Clip::Items(ClipboardSnapshot {
                items: vec![
                    vec![
                        ("public.rtf".into(), b"{\\rtf1 \\b fett}".to_vec()),
                        ("public.html".into(), b"<b>fett</b>".to_vec()),
                        ("public.utf8-plain-text".into(), b"fett".to_vec()),
                    ],
                    vec![("public.file-url".into(), b"file:///tmp/a.txt".to_vec())],
                ],
            })
        }

        fn host_saving(clip: Clip) -> (Arc<FakeHost>, Host) {
            FakeHost {
                clipboard: Mutex::new(clip),
                snapshots: true,
                ..FakeHost::with_settings(&get_default_settings())
            }
            .host()
        }

        #[test]
        fn formatted_text_and_files_come_back_after_the_paste() {
            let (fake, host) = host_saving(formatted());
            paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
            assert_eq!(settled(&fake), formatted());
        }

        #[test]
        fn an_empty_clipboard_is_empty_again_with_the_whole_clipboard_saved() {
            let (fake, host) = host_saving(Clip::Empty);
            paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
            assert_eq!(settled(&fake), Clip::Empty);
        }

        #[test]
        fn what_is_copied_after_the_dictation_stays_with_the_whole_clipboard_saved() {
            let (fake, host) = host_saving(formatted());
            paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
            fake.copy(Clip::Text("neu kopiert".into()));
            assert_eq!(settled(&fake), Clip::Text("neu kopiert".into()));
        }

        #[test]
        fn what_is_copied_while_the_keys_fail_stays_with_the_whole_clipboard_saved() {
            let (fake, host) = host_saving(formatted());
            let copier = fake.clone();
            let result = paste_via_clipboard_with(
                "Hallo Welt",
                &host,
                &PasteMethod::CtrlV,
                0,
                0,
                WINDOW,
                |_| {
                    copier.copy(Clip::Text("neu kopiert".into()));
                    Err("keys failed".into())
                },
            );
            assert_eq!(result, Err("keys failed".to_string()));
            assert_eq!(fake.clip(), Clip::Text("neu kopiert".into()));
        }

        #[test]
        fn the_whole_clipboard_comes_back_when_the_keys_fail() {
            let (fake, host) = host_saving(formatted());
            let result = paste_via_clipboard_with(
                "Hallo Welt",
                &host,
                &PasteMethod::CtrlV,
                0,
                0,
                WINDOW,
                |_| Err("keys failed".into()),
            );
            assert_eq!(result, Err("keys failed".to_string()));
            assert_eq!(fake.clip(), formatted());
        }

        #[test]
        fn a_read_that_passes_its_limits_falls_back_to_the_text_and_never_empties() {
            let (fake, host) = host_saving(Clip::Text("vorher".into()));
            fake.snapshot_hangs
                .store(true, std::sync::atomic::Ordering::SeqCst);
            paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
            assert_eq!(settled(&fake), Clip::Text("vorher".into()));
        }

        // The ways in which a text ends up on the clipboard, and whether it
        // carries the mark: the paste (marked, while it is inserted),
        // `leave_on_clipboard` (plain: a dictation that isn't pasted),
        // "Copy to Clipboard" after a paste (plain), and the reliable
        // paste's `preserve_transcript` (plain, `paste_tx/macos.rs`, which a
        // test here can't reach: it needs the main thread's Enigo).
        #[test]
        fn the_dictation_is_marked_while_it_is_inserted() {
            let (fake, host) = host_saving(formatted());
            let seen = Mutex::new(None);
            paste_via_clipboard_with(
                "Hallo Welt",
                &host,
                &PasteMethod::CtrlV,
                0,
                0,
                WINDOW,
                |_| {
                    *seen.lock().unwrap() = Some(fake.clip());
                    Ok(())
                },
            )
            .unwrap();
            assert_eq!(
                seen.into_inner().unwrap(),
                Some(Clip::TransientText("Hallo Welt".into()))
            );
            settled(&fake);
        }

        #[test]
        fn a_dictation_meant_to_stay_is_plain() {
            let (fake, host) = host_saving(Clip::Empty);
            leave_on_clipboard(&*host, "Hallo", &|_| {}).unwrap();
            assert_eq!(fake.clip(), Clip::Text("Hallo".into()));

            let mut settings = get_default_settings();
            settings.paste_method = PasteMethod::None;
            settings.clipboard_handling = ClipboardHandling::CopyToClipboard;
            let (fake, host) = FakeHost {
                snapshots: true,
                ..FakeHost::with_settings(&settings)
            }
            .host();
            paste_with_values("Hallo Welt".into(), host, None, r"\s", &|_| {}).unwrap();
            assert_eq!(fake.clip(), Clip::Text("Hallo Welt ".into()));
        }

        // ROADMAP 0.9.2, point 5: the old clipboard comes back once the
        // app in front could pick up the dictation, not after a fixed delay.

        use super::super::paste_via_clipboard_with;
        use crate::clipboard_restore::{settle_now, wait_after_keys, PICKUP_WINDOW};
        use std::time::{Duration, Instant};

        /// The time a test's app in front gets to pick up the dictation.
        const WINDOW: Duration = Duration::from_millis(800);

        /// Pastes `text` and sends its keys without fail, with `window` for
        /// the pickup and "Paste Delay (After)" at `delay_after_ms`.
        fn paste_whose_keys_go_out(host: &Host, text: &str, delay_after_ms: u64, window: Duration) {
            paste_via_clipboard_with(
                text,
                host,
                &PasteMethod::CtrlV,
                0,
                delay_after_ms,
                window,
                |_| Ok(()),
            )
            .unwrap();
        }

        /// What the clipboard holds once no restore is pending any more
        /// (at most 5 s).
        fn settled(fake: &FakeHost) -> Clip {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !fake.pending.is_idle() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(fake.pending.is_idle(), "a restore is still pending");
            fake.clip()
        }

        // Under load (TextEdit, a load of 70, 2026-12-05) the app in front
        // got to the paste keys after the old content was back, and pasted
        // that instead of the dictation.
        #[test]
        fn the_old_clipboard_stays_away_until_the_app_in_front_could_pick_up_the_dictation() {
            let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
            paste_whose_keys_go_out(&host, "Hallo Welt", 60, WINDOW);
            // The app in front picks the dictation up late, within the window.
            std::thread::sleep(WINDOW / 4);
            assert_eq!(fake.clip(), Clip::Text("Hallo Welt".into()));
            assert_eq!(settled(&fake), Clip::Text("vorher".into()));
        }

        // Waiting longer must not hold up the dictation: the keys of the
        // end shortcut and the next dictation follow at once.
        #[test]
        fn the_paste_returns_once_its_keys_are_out() {
            let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
            let started = Instant::now();
            paste_whose_keys_go_out(&host, "Hallo Welt", 1000, WINDOW);
            let took = started.elapsed();
            assert!(took < Duration::from_millis(500), "the paste took {took:?}");
            assert_eq!(settled(&fake), Clip::Text("vorher".into()));
        }

        #[test]
        fn what_the_user_copies_meanwhile_stays_on_the_clipboard() {
            let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
            paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
            fake.copy(Clip::Text("neu kopiert".into()));
            assert_eq!(settled(&fake), Clip::Text("neu kopiert".into()));
        }

        #[test]
        fn a_second_dictation_within_the_window_brings_back_the_user_s_clipboard() {
            let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
            paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
            paste_whose_keys_go_out(&host, "Zweites Diktat", 0, WINDOW);
            assert_eq!(settled(&fake), Clip::Text("vorher".into()));
        }

        // The restore of a text is noted as the restore it is: the copy it
        // puts back is the user's, the program's that copied it.
        #[test]
        fn after_a_dictation_the_copy_put_back_is_another_programs() {
            use crate::clipboard_copy::own_changes::Since;
            use crate::platform_host::PlatformHost;
            let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
            let own = &fake.pending.own;
            let mark = own.ask(|| fake.clipboard_change_count());
            fake.copy(Clip::Text("kopiert".into()));
            own.follow(mark);
            paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
            assert_eq!(settled(&fake), Clip::Text("kopiert".into()));
            assert_eq!(
                own.since_followed(fake.clipboard_change_count()),
                Since::Others
            );
            own.done();
        }

        // The selection's way out through the clipboard follows whose
        // content is there: the user's copy, put back after two pastes in
        // a row, is still the user's.
        #[test]
        fn after_two_dictations_within_the_window_the_copy_put_back_is_another_programs() {
            use crate::clipboard_copy::own_changes::Since;
            use crate::platform_host::PlatformHost;
            let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
            let own = &fake.pending.own;
            let mark = own.ask(|| fake.clipboard_change_count());
            fake.copy(Clip::Text("kopiert".into()));
            own.follow(mark);
            paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
            paste_whose_keys_go_out(&host, "Zweites Diktat", 0, WINDOW);
            assert_eq!(settled(&fake), Clip::Text("kopiert".into()));
            assert_eq!(
                own.since_followed(fake.clipboard_change_count()),
                Since::Others
            );
            own.done();
        }

        #[test]
        fn an_empty_clipboard_is_empty_again_once_the_window_is_over() {
            let (fake, host) = host_holding(Clip::Empty, true);
            paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
            assert_eq!(settled(&fake), Clip::Empty);
        }

        // GNOME's Wayland counts no changes: a later restore couldn't tell whether the
        // user copied something since, so it stays as it was.
        #[test]
        fn without_a_change_count_the_clipboard_is_back_when_the_paste_returns() {
            let (fake, host) = FakeHost {
                clipboard: Mutex::new(Clip::Text("vorher".into())),
                counts_changes: false,
                ..FakeHost::with_settings(&get_default_settings())
            }
            .host();
            paste_whose_keys_go_out(&host, "Hallo Welt", 0, WINDOW);
            assert_eq!(fake.clip(), Clip::Text("vorher".into()));
            assert!(fake.pending.is_idle());
        }

        #[test]
        fn keys_that_failed_bring_the_clipboard_back_at_once() {
            let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
            let result = paste_via_clipboard_with(
                "Hallo Welt",
                &host,
                &PasteMethod::CtrlV,
                0,
                0,
                WINDOW,
                |_| Err("no keys".into()),
            );
            assert_eq!(result, Err("no keys".to_string()));
            assert_eq!(fake.clip(), Clip::Text("vorher".into()));
            assert!(fake.pending.is_idle());
        }

        // When DanyWhere quits.
        #[test]
        fn a_pending_restore_can_be_brought_forward() {
            let (fake, host) = host_holding(Clip::Text("vorher".into()), true);
            paste_whose_keys_go_out(&host, "Hallo Welt", 0, Duration::from_secs(30));
            settle_now(&*host);
            assert_eq!(fake.clip(), Clip::Text("vorher".into()));
            assert!(fake.pending.is_idle());
        }

        #[test]
        fn the_window_is_never_shorter_than_the_paste_delay_after_and_a_second_at_least() {
            assert!(PICKUP_WINDOW >= Duration::from_secs(1));
            let ms = Duration::from_millis;
            assert_eq!(wait_after_keys(ms(60), PICKUP_WINDOW), PICKUP_WINDOW);
            assert_eq!(wait_after_keys(ms(2500), PICKUP_WINDOW), ms(2500));
        }

        #[test]
        fn key_presses_need_the_shared_enigo() {
            // No shortcuts, and the window the text went into still in
            // front, so the key goes straight to Enigo.
            let (_, host, _) = host_in_front_of(&get_default_settings(), "chat");
            assert_eq!(
                press_keys(&host, Vec::new(), chat(), After::Text, &|_| {}),
                Ok(())
            );
            assert_eq!(
                press_keys(&host, vec![AppendKey::Enter], chat(), After::Text, &|_| {}),
                Err("1 key not sent: Enigo state not initialized".to_string())
            );
        }

        /// The notice of one that wasn't sent says that the text is in only
        /// where it is.
        #[test]
        fn a_key_that_isnt_sent_is_told_without_a_text_where_none_went_in() {
            use danywhere_core::notices::NoticeCode::{KeyNotSent, KeyNotSentWithoutText};
            let mut settings = get_default_settings();
            settings.paste_method = PasteMethod::CtrlV;
            let (_, host, _) = host_in_front_of(&settings, "chat");
            let own = host.own_keys().unwrap();
            for (after, code) in [
                (After::Text, KeyNotSent),
                (After::Nothing, KeyNotSentWithoutText),
                (After::Text, KeyNotSent),
            ] {
                let pressed = press_keys(&host, vec![AppendKey::Enter], chat(), after, &|_| {});
                assert!(pressed.is_err());
                assert_eq!(own.code_not_sent(), code, "{after:?}, by itself");
            }
            danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
                let append = |after| {
                    super::super::paste_append_with_values(
                        host.clone(),
                        None,
                        "{Tab}",
                        chat(),
                        after,
                        &|_| {},
                    )
                };
                assert_eq!(append(After::Nothing), Ok(PasteOutcome::Pasted));
                assert_eq!(
                    own.code_not_sent(),
                    KeyNotSentWithoutText,
                    "before the text"
                );
                assert_eq!(append(After::Text), Ok(PasteOutcome::Pasted));
                assert_eq!(own.code_not_sent(), KeyNotSent, "after it");
            });
        }

        #[test]
        fn keys_appended_alone_that_arent_sent_leave_the_paste_done_and_are_told() {
            // The text went in before; only the end shortcut's Enter is left,
            // and it can't go out (no Enigo). That isn't a failed paste.
            let mut settings = get_default_settings();
            settings.paste_method = PasteMethod::CtrlV;
            let (fake, host, _) = host_in_front_of(&settings, "chat");
            let pasted =
                danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
                    super::super::paste_append_with_values(
                        host.clone(),
                        None,
                        "{Enter}",
                        chat(),
                        After::Text,
                        &|_| {},
                    )
                });
            assert_eq!(pasted, Ok(PasteOutcome::Pasted));
            assert_eq!(
                *fake.keys_told.lock().unwrap(),
                vec![Err(danywhere_core::own_keys::Unsent {
                    keys: vec![AppendKey::Enter],
                    why: danywhere_core::own_keys::Why::Failed(
                        "Enigo state not initialized".into()
                    )
                })]
            );
        }

        /// A host without shortcuts whose window in front is `front`
        /// each time it is asked, with every answer written down.
        fn host_in_front_of(
            settings: &danywhere_core::settings::AppSettings,
            front: &'static str,
        ) -> (Arc<FakeHost>, Host, Arc<Mutex<Vec<String>>>) {
            let asked = Arc::new(Mutex::new(Vec::new()));
            let noted = asked.clone();
            let mut settings = settings.clone();
            settings.keyboard_implementation =
                danywhere_core::settings::KeyboardImplementation::None;
            let fake = FakeHost::with_settings(&settings);
            *fake.front.lock().unwrap() = Some(Box::new(move || {
                noted.lock().unwrap().push(front.to_string());
                Some(danywhere_core::own_keys::FrontWindow::named(front))
            }));
            let (fake, host) = fake.host();
            (fake, host, asked)
        }

        fn chat() -> Option<danywhere_core::own_keys::FrontWindow> {
            Some(danywhere_core::own_keys::FrontWindow::named("chat"))
        }

        const WINDOW_CHANGED: &str = "1 key not sent: another window came to the front meanwhile";

        #[test]
        fn after_the_input_method_a_key_goes_only_into_the_window_the_text_went_into() {
            // The input method waited for its answer: the person switched
            // to the mail meanwhile.
            let (_, host, asked) = host_in_front_of(&get_default_settings(), "mail");
            assert_eq!(
                press_keys(&host, vec![AppendKey::Enter], chat(), After::Text, &|_| {}),
                Err(WINDOW_CHANGED.to_string())
            );
            assert_eq!(*asked.lock().unwrap(), ["mail"]);
        }

        #[test]
        fn after_the_typed_keys_a_key_goes_only_into_the_window_the_text_went_into() {
            // "Forward Typed Keys": the text and the keys typed meanwhile
            // went in since the place was taken.
            let mut settings = get_default_settings();
            settings.paste_method = PasteMethod::CtrlV;
            let (fake, host, _) = host_in_front_of(&settings, "mail");
            let pasted =
                danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
                    super::super::paste_append_with_values(
                        host.clone(),
                        None,
                        "{Enter}",
                        chat(),
                        After::Text,
                        &|_| {},
                    )
                });
            assert_eq!(pasted, Ok(PasteOutcome::Pasted));
            assert_eq!(
                *fake.keys_told.lock().unwrap(),
                vec![Err(danywhere_core::own_keys::Unsent {
                    keys: vec![AppendKey::Enter],
                    why: danywhere_core::own_keys::Why::WindowChanged
                })]
            );
        }

        #[test]
        fn after_the_input_method_the_same_window_gets_the_key() {
            // Same window: past the look at it, on to the key, which the
            // fake host's missing Enigo refuses.
            let (_, host, asked) = host_in_front_of(&get_default_settings(), "chat");
            assert_eq!(
                press_keys(&host, vec![AppendKey::Enter], chat(), After::Text, &|_| {}),
                Err("1 key not sent: Enigo state not initialized".to_string())
            );
            assert_eq!(*asked.lock().unwrap(), ["chat"]);
        }

        /// The place a paste's keys go to is taken before the text goes in:
        /// the script that pastes marks a file, and the host's window in
        /// front says whether the mark was there when it was asked.
        #[cfg(unix)]
        #[test]
        fn the_place_is_taken_before_the_paste() {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let mark = dir.path().join("pasted");
            let script = dir.path().join("paste.sh");
            danywhere_core::test_program::write(
                &script,
                &format!("#!/bin/sh\ntouch '{}'\n", mark.display()),
            );
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

            let mut settings = get_default_settings();
            settings.paste_method = PasteMethod::ExternalScript;
            settings.external_script_path = Some(script.display().to_string());
            settings.keyboard_implementation =
                danywhere_core::settings::KeyboardImplementation::None;
            let fake = FakeHost::with_settings(&settings);
            let asked = Arc::new(Mutex::new(Vec::new()));
            let (noted, seen) = (asked.clone(), mark.clone());
            *fake.front.lock().unwrap() = Some(Box::new(move || {
                let when = if seen.exists() { "after" } else { "before" };
                noted.lock().unwrap().push(when);
                Some(danywhere_core::own_keys::FrontWindow::named("chat"))
            }));
            let (_, host) = fake.host();
            let pasted =
                danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
                    paste_with_values("Hallo".into(), host.clone(), None, "{Enter}", &|_| {})
                });
            assert_eq!(pasted, Ok(PasteOutcome::Pasted));
            assert!(mark.exists(), "the script ran");
            // Taken before the script, and looked at again after it: the
            // script's time was a pause (see below).
            assert_eq!(*asked.lock().unwrap(), ["before", "after"]);
        }

        /// Pastes "Hallo" with `{Enter}` through a script of the person's
        /// own that marks a file, with `before` in front until the mark is
        /// there and `after` from then on (`None`: the system names no
        /// window), and gives what the host was told of the key.
        #[cfg(unix)]
        fn enter_after_a_script(
            before: Option<&'static str>,
            after: Option<&'static str>,
        ) -> Vec<Result<(), danywhere_core::own_keys::Unsent>> {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            let mark = dir.path().join("pasted");
            let script = dir.path().join("paste.sh");
            danywhere_core::test_program::write(
                &script,
                &format!("#!/bin/sh\ntouch '{}'\n", mark.display()),
            );
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

            let mut settings = get_default_settings();
            settings.paste_method = PasteMethod::ExternalScript;
            settings.external_script_path = Some(script.display().to_string());
            settings.keyboard_implementation =
                danywhere_core::settings::KeyboardImplementation::None;
            let fake = FakeHost::with_settings(&settings);
            let seen = mark.clone();
            *fake.front.lock().unwrap() = Some(Box::new(move || {
                let front = if seen.exists() { after } else { before };
                front.map(danywhere_core::own_keys::FrontWindow::named)
            }));
            let (fake, host) = fake.host();
            let pasted =
                danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
                    paste_with_values("Hallo".into(), host.clone(), None, "{Enter}", &|_| {})
                });
            assert_eq!(pasted, Ok(PasteOutcome::Pasted));
            assert!(mark.exists(), "the script ran");
            let told = fake.keys_told.lock().unwrap().clone();
            told
        }

        /// The fake host has no Enigo: a key that got past the look at the
        /// window fails there.
        #[cfg(unix)]
        fn reached_enigo() -> Vec<Result<(), danywhere_core::own_keys::Unsent>> {
            vec![Err(danywhere_core::own_keys::Unsent {
                keys: vec![AppendKey::Enter],
                why: danywhere_core::own_keys::Why::Failed("Enigo state not initialized".into()),
            })]
        }

        #[cfg(unix)]
        #[test]
        fn after_an_own_script_a_key_goes_only_into_the_window_the_text_went_into() {
            // The person switched to the mail while their script pasted.
            assert_eq!(
                enter_after_a_script(Some("chat"), Some("mail")),
                vec![Err(danywhere_core::own_keys::Unsent {
                    keys: vec![AppendKey::Enter],
                    why: danywhere_core::own_keys::Why::WindowChanged
                })]
            );
        }

        #[cfg(unix)]
        #[test]
        fn after_an_own_script_the_same_window_gets_the_key() {
            assert_eq!(
                enter_after_a_script(Some("chat"), Some("chat")),
                reached_enigo()
            );
        }

        #[cfg(unix)]
        #[test]
        fn after_an_own_script_a_system_that_names_no_window_gets_the_key_as_before() {
            // Wayland names no window in front: the key goes out at once
            // after the script, as before, rather than never.
            assert_eq!(enter_after_a_script(None, None), reached_enigo());
        }

        #[test]
        fn a_key_whose_shortcuts_cant_step_aside_is_not_pressed() {
            // Tauri's shortcuts and a host that can't take them off: the
            // key never reaches Enigo.
            let mut settings = get_default_settings();
            settings.keyboard_implementation =
                danywhere_core::settings::KeyboardImplementation::Tauri;
            let (_, host) = FakeHost::with_settings(&settings).host();
            assert_eq!(
                press_keys(&host, vec![AppendKey::Enter], None, After::Text, &|_| {}),
                Err("1 key not sent: the shortcuts on it couldn't step aside \
                     (no shortcuts to step aside)"
                    .to_string())
            );
        }
    }
}
