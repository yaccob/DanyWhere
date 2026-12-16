use crate::clipboard_snapshot::ClipboardSnapshot;
use crate::input;
use crate::platform_host::{ClipboardImage, Host, PlatformHost};
#[cfg(target_os = "linux")]
use danywhere_core::settings::TypingTool;
use danywhere_core::settings::{AppSettings, PasteMethod};
use enigo::Enigo;
use log::info;
use std::process::Command;
#[cfg(target_os = "linux")]
use std::sync::OnceLock;
use std::sync::{mpsc, Mutex, PoisonError};
use std::time::Duration;

#[cfg(target_os = "linux")]
use crate::tool_lookup::is_installed;
#[cfg(target_os = "linux")]
use crate::utils::{is_gnome_wayland, is_kde_wayland, is_wayland};

/// Serializes pastes: overlapping ones would restore each other's transcript as
/// the user's clipboard. Only taken by `paste` and, DanyWhere, by
/// `leave_on_clipboard`, the copy that reads a selection and the person's
/// copies (`selected_text`, `clipboard_copy`, both with a time limit) and a
/// paste's restore (`clipboard_restore`), which never run on the main thread.
static PASTE_LOCK: Mutex<()> = Mutex::new(());

/// DanyWhere: the lock pastes hold, for the copy with ⌘C that reads a
/// selection (`selected_text`): it must not save, change and put back the
/// clipboard while a paste has the transcript on it; and for a paste's
/// restore in the background (`clipboard_restore`).
pub fn paste_lock() -> &'static Mutex<()> {
    &PASTE_LOCK
}

/// Runs `f` with the shared Enigo on the main thread (macOS TIS APIs require it)
/// and waits for the result. Runs inline if already on the main thread, so no deadlock.
pub(crate) fn with_enigo<T: Send + 'static>(
    host: &Host,
    f: impl FnOnce(&mut Enigo) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let (tx, rx) = mpsc::sync_channel(1);
    let app = host.clone();
    host.run_on_main_thread(Box::new(move || {
        let result = (|| {
            let enigo_state = app.enigo().ok_or("Enigo state not initialized")?;
            let mut enigo = enigo_state
                .0
                .lock()
                .map_err(|e| format!("Failed to lock Enigo: {}", e))?;
            f(&mut enigo)
        })();
        let _ = tx.send(result);
    }))
    .map_err(|e| format!("Failed to run input on the main thread: {}", e))?;
    // A dropped closure (event loop shutting down) closes the channel.
    rx.recv()
        .map_err(|_| "Main thread dropped the input request".to_string())?
}

pub(crate) fn write_text_to_clipboard(host: &dyn PlatformHost, text: &str) -> Result<(), String> {
    write_text(host, text, false)
}

/// DanyWhere: the text of a paste, which is only on the clipboard to be
/// inserted: marked as transient and kept on this computer where the
/// platform can ([`PlatformHost::clipboard_write_transient_text`]).
fn write_inserted_text_to_clipboard(host: &dyn PlatformHost, text: &str) -> Result<(), String> {
    write_text(host, text, true)
}

fn write_text(host: &dyn PlatformHost, text: &str, transient: bool) -> Result<(), String> {
    crate::clipboard_copy::own_write(host, || write_text_now(host, text, transient))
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
        return write_clipboard_via_wl_copy(text);
    }

    if transient {
        host.clipboard_write_transient_text(text)
    } else {
        host.clipboard_write_text(text)
    }
    .map_err(|e| format!("Failed to write to clipboard: {}", e))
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
    if let Some(snapshot) = host.clipboard_snapshot() {
        return if snapshot.is_empty() {
            SavedClipboard::Empty
        } else {
            SavedClipboard::Full(snapshot)
        };
    }
    if let Some(text) = host.clipboard_read_text().ok().filter(|t| !t.is_empty()) {
        let marks = host.clipboard_marks();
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
    crate::clipboard_copy::own_write(host, || restore_now(host, saved));
}

fn restore_now(host: &dyn PlatformHost, saved: &SavedClipboard) {
    match saved {
        SavedClipboard::Full(snapshot) => {
            if let Err(e) = host.clipboard_restore_snapshot(snapshot) {
                log::warn!("Could not put the whole clipboard back ({e})");
            }
        }
        SavedClipboard::Text(text) => {
            let _ = write_text_to_clipboard(host, text);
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
fn paste_via_clipboard(
    text: &str,
    host: &Host,
    paste_method: &PasteMethod,
    paste_delay_ms: u64,
    paste_delay_after_ms: u64,
) -> Result<(), String> {
    paste_via_clipboard_with(
        text,
        host,
        paste_method,
        paste_delay_ms,
        paste_delay_after_ms,
        crate::clipboard_restore::PICKUP_WINDOW,
        |method| send_paste_keys(host, method),
    )
}

/// Sends the paste key combination: with a Linux-native tool where one
/// works, else with Enigo.
fn send_paste_keys(host: &Host, paste_method: &PasteMethod) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let key_combo_sent = try_send_key_combo_linux(paste_method);

    #[cfg(not(target_os = "linux"))]
    let key_combo_sent = false;

    // Fall back to enigo if no native tool handled it
    if !key_combo_sent {
        let paste_method = *paste_method;
        with_enigo(host, move |enigo| match paste_method {
            // The legacy path cannot detect a mistimed chord, so it keeps the
            // conservative 100ms modifier hold.
            PasteMethod::CtrlV => input::send_paste_ctrl_v(enigo, 100),
            PasteMethod::CtrlShiftV => input::send_paste_ctrl_shift_v(enigo, 100),
            PasteMethod::ShiftInsert => input::send_paste_shift_insert(enigo, 100),
            _ => Err("Invalid paste method for clipboard paste".into()),
        })?;
    }

    Ok(())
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
    let saved = crate::clipboard_restore::take_saved(&**host);
    // DanyWhere: a copy that stops waiting for this paste is what stays.
    let copies = crate::clipboard_restore::copied_over(&**host);
    let copy_came = || crate::clipboard_restore::copied_over(&**host) != copies;

    // Shift+Insert reads PRIMARY in many terminals and the clipboard in GUI
    // apps, so put the transcript on both. Only for Shift+Insert: Ctrl+V never
    // reads PRIMARY, and writing it replaces the user's highlighted text.
    #[cfg(target_os = "linux")]
    let saved_primary = if *paste_method == PasteMethod::ShiftInsert {
        let saved = crate::primary_selection::read();
        match crate::primary_selection::write(text) {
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
    let written = write_inserted_text_to_clipboard(&**host, text);
    #[cfg(target_os = "linux")]
    if let Err(e) = written {
        if let Some(saved) = saved_primary {
            crate::primary_selection::restore(saved);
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
            crate::primary_selection::restore(saved);
        }
    })
}

/// Sends the paste key combination with the first Linux-native tool that works.
/// A tool that is installed but fails (ydotool without its daemon, wtype on a
/// compositor without the virtual-keyboard protocol) hands over to the next one.
/// Returns `false` when none of them sent it, so the caller falls back to enigo.
#[cfg(target_os = "linux")]
fn try_send_key_combo_linux(paste_method: &PasteMethod) -> bool {
    type SendKeyCombo = fn(&PasteMethod) -> Result<(), String>;
    let mut tools: Vec<(&str, SendKeyCombo)> = Vec::new();
    if is_wayland() {
        // Wayland: prefer wtype (but not on KDE or GNOME), then dotool, then ydotool
        // Note: wtype doesn't work on KDE (no zwp_virtual_keyboard_manager_v1 support)
        // or on GNOME/Mutter (same reason — Mutter deliberately does not implement
        // the virtual-keyboard-v1 protocol).
        if !is_kde_wayland() && !is_gnome_wayland() && is_wtype_available() {
            tools.push(("wtype", send_key_combo_via_wtype));
        }
        if is_dotool_available() {
            tools.push(("dotool", send_key_combo_via_dotool));
        }
    } else if is_xdotool_available() {
        // X11: prefer xdotool, then ydotool
        tools.push(("xdotool", send_key_combo_via_xdotool));
    }
    if is_ydotool_available() {
        tools.push(("ydotool", send_key_combo_via_ydotool));
    }

    for (name, send) in tools {
        info!("Using {} for key combo", name);
        match send(paste_method) {
            Ok(()) => return true,
            Err(e) => log::warn!("{} could not send the paste keys: {}", name, e),
        }
    }

    false
}

/// Attempts to type text directly using Linux-native tools.
/// Returns `Ok(true)` if a native tool handled it, `Ok(false)` to fall back to enigo.
#[cfg(target_os = "linux")]
fn try_direct_typing_linux(text: &str, preferred_tool: TypingTool) -> Result<bool, String> {
    // If user specified a tool, try only that one
    if preferred_tool != TypingTool::Auto {
        return match preferred_tool {
            TypingTool::Wtype if is_wtype_available() => {
                info!("Using user-specified wtype");
                type_text_via_wtype(text)?;
                Ok(true)
            }
            TypingTool::Kwtype if is_kwtype_available() => {
                info!("Using user-specified kwtype");
                type_text_via_kwtype(text)?;
                Ok(true)
            }
            TypingTool::Dotool if is_dotool_available() => {
                info!("Using user-specified dotool");
                type_text_via_dotool(text)?;
                Ok(true)
            }
            TypingTool::Ydotool if is_ydotool_available() => {
                info!("Using user-specified ydotool");
                type_text_via_ydotool(text)?;
                Ok(true)
            }
            TypingTool::Xdotool if is_xdotool_available() => {
                info!("Using user-specified xdotool");
                type_text_via_xdotool(text)?;
                Ok(true)
            }
            _ => Err(format!(
                "Typing tool {:?} is not available on this system",
                preferred_tool
            )),
        };
    }

    // Auto mode - existing fallback chain
    if is_wayland() {
        // KDE Wayland: prefer kwtype (uses KDE Fake Input protocol, supports umlauts)
        if is_kde_wayland() && is_kwtype_available() {
            info!("Using kwtype for direct text input on KDE Wayland");
            type_text_via_kwtype(text)?;
            return Ok(true);
        }
        // Wayland: prefer wtype, then dotool, then ydotool
        // Note: wtype doesn't work on KDE (no zwp_virtual_keyboard_manager_v1 support)
        // or on GNOME/Mutter (same reason — Mutter deliberately does not implement
        // the virtual-keyboard-v1 protocol).
        if !is_kde_wayland() && !is_gnome_wayland() && is_wtype_available() {
            info!("Using wtype for direct text input");
            type_text_via_wtype(text)?;
            return Ok(true);
        }
        if is_dotool_available() {
            info!("Using dotool for direct text input");
            type_text_via_dotool(text)?;
            return Ok(true);
        }
        if is_ydotool_available() {
            info!("Using ydotool for direct text input");
            type_text_via_ydotool(text)?;
            return Ok(true);
        }
    } else {
        // X11: prefer xdotool, then ydotool
        if is_xdotool_available() {
            info!("Using xdotool for direct text input");
            type_text_via_xdotool(text)?;
            return Ok(true);
        }
        if is_ydotool_available() {
            info!("Using ydotool for direct text input");
            type_text_via_ydotool(text)?;
            return Ok(true);
        }
    }

    Ok(false)
}

/// Returns the list of available typing tools on this system.
/// Always includes "auto" as the first entry.
#[cfg(target_os = "linux")]
pub fn get_available_typing_tools() -> Vec<String> {
    let mut tools = vec!["auto".to_string()];
    if is_wtype_available() {
        tools.push("wtype".to_string());
    }
    if is_kwtype_available() {
        tools.push("kwtype".to_string());
    }
    if is_dotool_available() {
        tools.push("dotool".to_string());
    }
    if is_ydotool_available() {
        tools.push("ydotool".to_string());
    }
    if is_xdotool_available() {
        tools.push("xdotool".to_string());
    }
    tools
}

/// Check if wtype is available (Wayland text input tool)
#[cfg(target_os = "linux")]
fn is_wtype_available() -> bool {
    is_installed("wtype")
}

/// Check if dotool is available (another Wayland text input tool)
#[cfg(target_os = "linux")]
fn is_dotool_available() -> bool {
    is_installed("dotool")
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum YdotoolKeySyntax {
    Symbolic,
    RawKeycodes,
}

#[cfg(target_os = "linux")]
const YDOTOOL_UNKNOWN_HELP_FALLBACK: YdotoolKeySyntax = YdotoolKeySyntax::RawKeycodes;

#[cfg(target_os = "linux")]
static YDOTOOL_KEY_SYNTAX: OnceLock<YdotoolKeySyntax> = OnceLock::new();

/// Classifies `ydotool key --help` output without relying on version or distro metadata.
#[cfg(target_os = "linux")]
fn classify_ydotool_key_syntax(help: &str) -> Option<YdotoolKeySyntax> {
    let help = help.to_ascii_lowercase();

    // Check modern markers first in case a future help message mentions the legacy syntax.
    if help.contains("syntax: <keycode>:<pressed>")
        || help.contains("[keycodes]")
        || help.contains("using raw keycodes")
    {
        Some(YdotoolKeySyntax::RawKeycodes)
    } else if help.contains("separated by plus (+)")
        || (help.contains("<key sequence>") && help.contains("alt+r"))
    {
        Some(YdotoolKeySyntax::Symbolic)
    } else {
        None
    }
}

/// A `ydotool` command that can reach ydotoold when `YDOTOOL_SOCKET` is not set
/// (autostart, desktop launcher): distro packages put the socket in different
/// places, such as /tmp on Fedora and /run/ydotoold on NixOS.
#[cfg(target_os = "linux")]
fn ydotool_command() -> Command {
    let mut command = Command::new("ydotool");
    if std::env::var_os("YDOTOOL_SOCKET").is_none_or(|v| v.is_empty()) {
        let runtime_dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        let candidates = [
            format!("{runtime_dir}/.ydotool_socket"),
            "/tmp/.ydotool_socket".to_string(),
            "/run/ydotoold/socket".to_string(),
        ];
        // Only trust sockets owned by root or by us: /tmp is world-writable.
        use std::os::unix::fs::MetadataExt;
        let uid = unsafe { libc::getuid() };
        if let Some(socket) = candidates
            .iter()
            .find(|p| std::fs::metadata(p).is_ok_and(|m| m.uid() == 0 || m.uid() == uid))
        {
            command.env("YDOTOOL_SOCKET", socket);
        }
    }
    command
}

/// Detects and caches a recognized ydotool key syntax. Unknown or failed probes are not cached,
/// allowing a transient daemon or PATH problem to recover on a later paste attempt.
#[cfg(target_os = "linux")]
fn detect_ydotool_key_syntax() -> YdotoolKeySyntax {
    if let Some(syntax) = YDOTOOL_KEY_SYNTAX.get() {
        return *syntax;
    }

    match ydotool_command().args(["key", "--help"]).output() {
        Ok(output) => {
            // ydotool 0.x writes help to stderr and its exit status varies by build.
            let mut help = String::from_utf8_lossy(&output.stdout).into_owned();
            if !help.is_empty() && !output.stderr.is_empty() {
                help.push('\n');
            }
            help.push_str(&String::from_utf8_lossy(&output.stderr));

            if let Some(syntax) = classify_ydotool_key_syntax(&help) {
                *YDOTOOL_KEY_SYNTAX.get_or_init(|| {
                    info!("Detected ydotool key syntax: {:?}", syntax);
                    syntax
                })
            } else {
                // Preserve Handy's existing behavior and compatibility with current ydotool.
                log::warn!(
                    "Could not recognize ydotool key --help output (exit status {:?}); using raw-keycode syntax",
                    output.status.code()
                );
                YDOTOOL_UNKNOWN_HELP_FALLBACK
            }
        }
        Err(error) => {
            log::warn!(
                "Could not query ydotool key syntax: {}; using raw-keycode syntax",
                error
            );
            YDOTOOL_UNKNOWN_HELP_FALLBACK
        }
    }
}

/// ydotool prints its errors, such as a missing ydotoold, on stdout rather than stderr.
#[cfg(target_os = "linux")]
fn ydotool_error(output: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let message = [stderr.trim(), stdout.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    format!("ydotool failed ({}): {}", output.status, message)
}

/// Check if ydotool is available (uinput-based, works on both Wayland and X11)
#[cfg(target_os = "linux")]
fn is_ydotool_available() -> bool {
    is_installed("ydotool")
}

#[cfg(target_os = "linux")]
fn is_xdotool_available() -> bool {
    is_installed("xdotool")
}

/// Check if kwtype is available (KDE Wayland virtual keyboard input tool)
#[cfg(target_os = "linux")]
fn is_kwtype_available() -> bool {
    is_installed("kwtype")
}

/// Check if wl-copy is available (Wayland clipboard tool)
#[cfg(target_os = "linux")]
fn is_wl_copy_available() -> bool {
    is_installed("wl-copy")
}

/// Type text directly via wtype on Wayland.
#[cfg(target_os = "linux")]
fn type_text_via_wtype(text: &str) -> Result<(), String> {
    let output = Command::new("wtype")
        .arg("--") // Protect against text starting with -
        .arg(text)
        .output()
        .map_err(|e| format!("Failed to execute wtype: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("wtype failed: {}", stderr));
    }

    Ok(())
}

/// Type text directly via xdotool on X11.
#[cfg(target_os = "linux")]
fn type_text_via_xdotool(text: &str) -> Result<(), String> {
    let output = Command::new("xdotool")
        .arg("type")
        .arg("--clearmodifiers")
        .arg("--")
        .arg(text)
        .output()
        .map_err(|e| format!("Failed to execute xdotool: {}", e))?;

    // `--clearmodifiers` restores the modifiers that were held when xdotool
    // started. If the user releases one while xdotool is typing, that synthetic
    // restore can leave the modifier latched on the XTEST keyboard (#1817).
    // Release both sides of Handy's supported push-style modifiers to clear any
    // stale restore. Lock keys are intentionally excluded because key events
    // toggle them.
    //
    // The release is unconditional, so it can make a modifier that is still
    // physically held appear released until the next physical event. This is
    // preferable to leaving a synthetic modifier latched system-wide.
    //
    // Clean up before checking the typing status because xdotool may have
    // changed modifier state before returning an error. Cleanup remains
    // best-effort because the text may already have been partially or fully
    // typed, but failures are logged so they can be diagnosed.
    match Command::new("xdotool")
        .arg("keyup")
        .args([
            "Control_L",
            "Control_R",
            "Shift_L",
            "Shift_R",
            "Alt_L",
            "Alt_R",
            "Super_L",
            "Super_R",
        ])
        .output()
    {
        Ok(cleanup_output) if !cleanup_output.status.success() => {
            let stderr = String::from_utf8_lossy(&cleanup_output.stderr);
            // log-words: xdotool's complaint about key names it was given
            // here, never a text.
            log::warn!(
                "xdotool modifier cleanup failed with status {:?}: {}",
                cleanup_output.status.code(),
                stderr.trim()
            );
        }
        Err(error) => log::warn!("Failed to execute xdotool modifier cleanup: {}", error),
        _ => {}
    }

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("xdotool failed: {}", stderr));
    }

    Ok(())
}

/// Builds the dotool stdin script that types `text`.
///
/// dotool reads one command per line, so each line of `text` gets its own
/// `type` command and line breaks are sent as `key enter`, like the other
/// typing tools do. Otherwise everything after the first newline would be run
/// as dotool commands instead of being typed.
#[cfg(target_os = "linux")]
fn dotool_type_script(text: &str) -> String {
    let mut script = String::new();
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            script.push_str("key enter\n");
        }
        let line = line.strip_suffix('\r').unwrap_or(line);
        if !line.is_empty() {
            script.push_str("type ");
            script.push_str(line);
            script.push('\n');
        }
    }
    script
}

/// Type text directly via dotool (works on both Wayland and X11 via uinput).
#[cfg(target_os = "linux")]
fn type_text_via_dotool(text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::Stdio;

    let mut child = Command::new("dotool")
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to spawn dotool: {}", e))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(dotool_type_script(text).as_bytes())
            .map_err(|e| format!("Failed to write to dotool stdin: {}", e))?;
    }

    let output = child
        .wait_with_output()
        .map_err(|e| format!("Failed to wait for dotool: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("dotool failed: {}", stderr));
    }

    Ok(())
}

/// Type text directly via ydotool (uinput-based, requires ydotoold daemon).
#[cfg(target_os = "linux")]
fn type_text_via_ydotool(text: &str) -> Result<(), String> {
    let output = ydotool_command()
        .arg("type")
        .arg("--")
        .arg(text)
        .output()
        .map_err(|e| format!("Failed to execute ydotool: {}", e))?;

    if !output.status.success() {
        return Err(ydotool_error(&output));
    }

    Ok(())
}

/// Type text directly via kwtype (KDE Wayland virtual keyboard, uses KDE Fake Input protocol).
#[cfg(target_os = "linux")]
fn type_text_via_kwtype(text: &str) -> Result<(), String> {
    let output = Command::new("kwtype")
        .arg("--")
        .arg(text)
        .output()
        .map_err(|e| format!("Failed to execute kwtype: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("kwtype failed: {}", stderr));
    }

    Ok(())
}

/// Write text to clipboard via wl-copy (Wayland clipboard tool).
/// Uses Stdio::null() to avoid blocking on repeated calls — wl-copy forks a
/// daemon that inherits piped fds, causing read_to_end to hang indefinitely.
#[cfg(target_os = "linux")]
fn write_clipboard_via_wl_copy(text: &str) -> Result<(), String> {
    use std::process::Stdio;
    let status = Command::new("wl-copy")
        .arg("--")
        .arg(text)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Failed to execute wl-copy: {}", e))?;

    if !status.success() {
        return Err("wl-copy failed".into());
    }

    Ok(())
}

/// Send a key combination (e.g., Ctrl+V) via wtype on Wayland.
#[cfg(target_os = "linux")]
fn send_key_combo_via_wtype(paste_method: &PasteMethod) -> Result<(), String> {
    let args: Vec<&str> = match paste_method {
        PasteMethod::CtrlV => vec!["-M", "ctrl", "-k", "v", "-m", "ctrl"],
        PasteMethod::ShiftInsert => vec!["-M", "shift", "-k", "Insert", "-m", "shift"],
        PasteMethod::CtrlShiftV => vec![
            "-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl",
        ],
        _ => return Err("Unsupported paste method".into()),
    };

    let output = Command::new("wtype")
        .args(&args)
        .output()
        .map_err(|e| format!("Failed to execute wtype: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("wtype failed: {}", stderr));
    }

    Ok(())
}

/// Send a key combination (e.g., Ctrl+V) via dotool.
#[cfg(target_os = "linux")]
fn send_key_combo_via_dotool(paste_method: &PasteMethod) -> Result<(), String> {
    let command = match paste_method {
        PasteMethod::CtrlV => "echo key ctrl+v | dotool",
        PasteMethod::ShiftInsert => "echo key shift+insert | dotool",
        PasteMethod::CtrlShiftV => "echo key ctrl+shift+v | dotool",
        _ => return Err("Unsupported paste method".into()),
    };
    use std::process::Stdio;
    let status = Command::new("sh")
        .arg("-c")
        .arg(command)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Failed to execute dotool: {}", e))?;
    if !status.success() {
        return Err("dotool failed".into());
    }

    Ok(())
}

#[cfg(target_os = "linux")]
fn ydotool_key_args(
    paste_method: &PasteMethod,
    syntax: YdotoolKeySyntax,
) -> Result<&'static [&'static str], String> {
    let args = match (paste_method, syntax) {
        (PasteMethod::CtrlV, YdotoolKeySyntax::Symbolic) => &["key", "ctrl+v"][..],
        (PasteMethod::CtrlShiftV, YdotoolKeySyntax::Symbolic) => &["key", "ctrl+shift+v"][..],
        (PasteMethod::ShiftInsert, YdotoolKeySyntax::Symbolic) => &["key", "shift+insert"][..],
        (PasteMethod::CtrlV, YdotoolKeySyntax::RawKeycodes) => {
            &["key", "29:1", "47:1", "47:0", "29:0"][..]
        }
        (PasteMethod::CtrlShiftV, YdotoolKeySyntax::RawKeycodes) => {
            &["key", "29:1", "42:1", "47:1", "47:0", "42:0", "29:0"][..]
        }
        (PasteMethod::ShiftInsert, YdotoolKeySyntax::RawKeycodes) => {
            &["key", "42:1", "110:1", "110:0", "42:0"][..]
        }
        _ => return Err("Unsupported paste method".into()),
    };

    Ok(args)
}

/// Send a key combination (e.g., Ctrl+V) via ydotool (requires ydotoold daemon).
#[cfg(target_os = "linux")]
fn send_key_combo_via_ydotool(paste_method: &PasteMethod) -> Result<(), String> {
    let syntax = detect_ydotool_key_syntax();
    let args = ydotool_key_args(paste_method, syntax)?;

    let output = ydotool_command()
        .args(args)
        .output()
        .map_err(|e| format!("Failed to execute ydotool: {}", e))?;

    if !output.status.success() {
        return Err(ydotool_error(&output));
    }

    Ok(())
}

/// Send a key combination (e.g., Ctrl+V) via xdotool on X11.
#[cfg(target_os = "linux")]
fn send_key_combo_via_xdotool(paste_method: &PasteMethod) -> Result<(), String> {
    let key_combo = match paste_method {
        PasteMethod::CtrlV => "ctrl+v",
        PasteMethod::CtrlShiftV => "ctrl+shift+v",
        PasteMethod::ShiftInsert => "shift+Insert",
        _ => return Err("Unsupported paste method".into()),
    };

    let output = Command::new("xdotool")
        .arg("key")
        .arg("--clearmodifiers")
        .arg(key_combo)
        .output()
        .map_err(|e| format!("Failed to execute xdotool: {}", e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("xdotool failed: {}", stderr));
    }

    Ok(())
}

/// Pastes text by invoking an external script.
/// The script receives the text to paste as a single argument.
fn paste_via_external_script(text: &str, script_path: &str) -> Result<(), String> {
    info!("Pasting via external script: {}", script_path);

    // Do not capture the script's stdio. Wayland clipboard helpers such as
    // wl-copy may fork a background selection daemon that inherits those file
    // descriptors; waiting for captured output would then block until the
    // clipboard selection is replaced instead of returning after the script
    // itself exits.
    use std::process::Stdio;
    let status = Command::new(script_path)
        .arg(text)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Failed to execute external script '{}': {}", script_path, e))?;

    if !status.success() {
        return Err(format!(
            "External script '{}' failed with exit code {:?}",
            script_path,
            status.code()
        ));
    }

    Ok(())
}

/// Types text directly by simulating individual key presses.
fn paste_direct(
    text: &str,
    host: &Host,
    #[cfg(target_os = "linux")] typing_tool: TypingTool,
) -> Result<(), String> {
    #[cfg(target_os = "linux")]
    {
        if try_direct_typing_linux(text, typing_tool)? {
            return Ok(());
        }
        info!("Falling back to enigo for direct text input");
    }

    let text = text.to_string();
    with_enigo(host, move |enigo| input::paste_text_direct(enigo, &text))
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
/// `window`, the one in front right before the text went in. Call from a
/// worker thread, with [`PASTE_LOCK`] held, so it can't fall into the next
/// text's paste.
fn send_keys(
    host: &Host,
    keys: &[danywhere_core::append_text::AppendKey],
    window: Option<danywhere_core::own_keys::FrontWindow>,
) -> Result<(), String> {
    crate::own_keys_out::send(host, keys, window).map_err(|unsent| unsent.to_string())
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
/// "Append" text of the end shortcut it ended with (`end_keys`).
pub fn paste_with_values(
    text: String,
    host: Host,
    values: Option<danywhere_core::profiles::ProfileValues>,
    append_text: &str,
) -> Result<PasteOutcome, String> {
    paste_into(text, host, values, append_text, KeyWindow::BeforeThePaste)
}

/// DanyWhere: where the "Append" value's key presses after a text go only
/// (`own_keys_out`): the place in front right before the paste, or the one
/// the caller took before an earlier part of the same text went in.
enum KeyWindow {
    BeforeThePaste,
    Taken(Option<danywhere_core::own_keys::FrontWindow>),
}

/// [`paste_with_values`] with the place its key presses go to.
fn paste_into(
    text: String,
    host: Host,
    values: Option<danywhere_core::profiles::ProfileValues>,
    append_text: &str,
    key_window: KeyWindow,
) -> Result<PasteOutcome, String> {
    let _paste = PASTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let settings = danywhere_core::app_profiles::with_values(
        &danywhere_core::settings_access::read(&*host),
        values.as_ref(),
    );

    // Windows drops the keystrokes Handy sends to an elevated window and may
    // not say so, so ask before pasting instead of trusting the result. The
    // paste still runs as usual; only what Handy reports changes.
    let blocked =
        sends_keys(settings.paste_method) && crate::utils::foreground_window_is_elevated();
    let result = paste_as_configured(text, host, settings, append_text, key_window);
    if !blocked {
        return result.map(|()| PasteOutcome::Pasted);
    }
    if let Err(e) = result {
        log::warn!("Paste into an elevated window failed: {e}");
    }
    Ok(PasteOutcome::Blocked)
}

/// DanyWhere: pastes only what an end shortcut appends (`append_text`, its
/// text and then its key presses), after a dictation's text went in on its
/// own and the keys typed before the end shortcut followed it
/// (`typed_keys::paste_around_typed`). An "Append" value without text only
/// presses its keys: an empty paste would put nothing on the clipboard.
/// The keys go only into `window`, the place taken before the dictation's
/// text went in.
pub fn paste_append_with_values(
    host: Host,
    values: Option<danywhere_core::profiles::ProfileValues>,
    append_text: &str,
    window: Option<danywhere_core::own_keys::FrontWindow>,
) -> Result<PasteOutcome, String> {
    let append = danywhere_core::append_text::for_value(append_text);
    if !append.text.is_empty() {
        return paste_into(
            String::new(),
            host,
            values,
            append_text,
            KeyWindow::Taken(window),
        );
    }
    let _paste = PASTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    let settings = danywhere_core::app_profiles::with_values(
        &danywhere_core::settings_access::read(&*host),
        values.as_ref(),
    );
    let keys = keys_after_paste_for(&append, &settings);
    if should_send_auto_submit(!keys.is_empty(), settings.paste_method) {
        std::thread::sleep(Duration::from_millis(50));
        // DanyWhere: the text is in; a key that isn't sent is told as such
        // (`own_keys_out::send`, `KeyNotSent`), not as a failed paste.
        if let Err(error) = send_keys(&host, &keys, window) {
            log::warn!("The text is in, but the appended key presses weren't sent: {error}");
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
pub fn leave_on_clipboard(host: &dyn PlatformHost, text: &str) -> Result<(), String> {
    let _paste = PASTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    write_text_to_clipboard(host, text)?;
    crate::clipboard_restore::forget(host);
    Ok(())
}

/// DanyWhere: sends `keys`, an "Append" value's key presses, after a text
/// was inserted through DanyWhere's input method, as `paste_as_configured`
/// sends them after a paste, and takes its turn with pastes as they do.
/// They go only into `window`, the place taken before the text went in.
/// Needs Accessibility (Enigo). Call from a worker thread.
pub fn press_keys(
    host: &Host,
    keys: Vec<danywhere_core::append_text::AppendKey>,
    window: Option<danywhere_core::own_keys::FrontWindow>,
) -> Result<(), String> {
    if keys.is_empty() {
        return Ok(());
    }
    let _paste = PASTE_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    std::thread::sleep(Duration::from_millis(50));
    send_keys(host, &keys, window)
}

fn paste_as_configured(
    text: String,
    host: Host,
    settings: AppSettings,
    append_text: &str,
    key_window: KeyWindow,
) -> Result<(), String> {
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

    // DanyWhere: the place the text goes into, taken right before the
    // paste, the typing or the script, unless the caller took it before an
    // earlier part of the text; the keys go only there after a wait
    // (`own_keys_out`).
    let window = match key_window {
        _ if append_keys.is_empty() => None,
        KeyWindow::BeforeThePaste => crate::own_keys_out::front_window(),
        KeyWindow::Taken(window) => window,
    };

    // Perform the paste operation
    match paste_method {
        PasteMethod::None => {
            info!("PasteMethod::None selected - skipping paste action");
        }
        PasteMethod::Direct => {
            paste_direct(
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
                    window.clone(),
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
                    Ok(()) => return Ok(()),
                    Err(e) => {
                        log::warn!("Reliable paste unavailable ({e}); falling back to legacy paste")
                    }
                }
            }
            paste_via_clipboard(
                &text,
                &host,
                &paste_method,
                paste_delay_ms,
                paste_delay_after_ms,
            )?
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
        if let Err(error) = send_keys(&host, &append_keys, window) {
            log::warn!("Paste succeeded, but the appended key presses failed: {error}");
        }
    }

    // After pasting, optionally copy to clipboard based on settings. DanyWhere:
    // not while the dictation waits for the "Insert Last Dictation" service.
    if danywhere_core::delivery::copies_dictation_to_clipboard(
        &settings,
        danywhere_core::delivery::INSERT_SERVICE_AVAILABLE,
    ) {
        write_text_to_clipboard(&*host, &text)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[cfg(target_os = "linux")]
    const YDOTOOL_0_1_8_HELP: &str = r#"
Usage: key [--delay <ms>] [--key-delay <ms>] [--repeat <times>] [--repeat-delay <ms>] <key sequence> ...
Each key sequence can be any number of modifiers and keys, separated by plus (+)
For example: alt+r Alt+F4 CTRL+alt+f3 aLT+1+2+3 ctrl+Backspace
"#;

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
    const YDOTOOL_1_0_4_HELP: &str = r#"
Usage: key [OPTION]... [KEYCODES]...
Since there's no way to know how many keyboard layouts are there in the world,
we're using raw keycodes now.
Syntax: <keycode>:<pressed>
e.g. 28:1 28:0 means pressing on the Enter button on a standard US keyboard.
"#;

    #[cfg(target_os = "linux")]
    #[test]
    fn classifies_ydotool_0_1_8_symbolic_help() {
        assert_eq!(
            classify_ydotool_key_syntax(YDOTOOL_0_1_8_HELP),
            Some(YdotoolKeySyntax::Symbolic)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn classifies_ydotool_1_0_4_raw_keycode_help() {
        assert_eq!(
            classify_ydotool_key_syntax(YDOTOOL_1_0_4_HELP),
            Some(YdotoolKeySyntax::RawKeycodes)
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn unknown_ydotool_help_falls_back_to_raw_keycodes() {
        let syntax = classify_ydotool_key_syntax("unrecognized help output")
            .unwrap_or(YDOTOOL_UNKNOWN_HELP_FALLBACK);

        assert_eq!(syntax, YdotoolKeySyntax::RawKeycodes);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn generates_symbolic_ydotool_arguments_for_all_paste_methods() {
        assert_eq!(
            ydotool_key_args(&PasteMethod::CtrlV, YdotoolKeySyntax::Symbolic).unwrap(),
            ["key", "ctrl+v"]
        );
        assert_eq!(
            ydotool_key_args(&PasteMethod::CtrlShiftV, YdotoolKeySyntax::Symbolic).unwrap(),
            ["key", "ctrl+shift+v"]
        );
        assert_eq!(
            ydotool_key_args(&PasteMethod::ShiftInsert, YdotoolKeySyntax::Symbolic).unwrap(),
            ["key", "shift+insert"]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn generates_raw_ydotool_arguments_for_all_paste_methods() {
        assert_eq!(
            ydotool_key_args(&PasteMethod::CtrlV, YdotoolKeySyntax::RawKeycodes).unwrap(),
            ["key", "29:1", "47:1", "47:0", "29:0"]
        );
        assert_eq!(
            ydotool_key_args(&PasteMethod::CtrlShiftV, YdotoolKeySyntax::RawKeycodes).unwrap(),
            ["key", "29:1", "42:1", "47:1", "47:0", "42:0", "29:0"]
        );
        assert_eq!(
            ydotool_key_args(&PasteMethod::ShiftInsert, YdotoolKeySyntax::RawKeycodes).unwrap(),
            ["key", "42:1", "110:1", "110:0", "42:0"]
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn dotool_script_types_single_line_text_unchanged() {
        assert_eq!(dotool_type_script("hello world"), "type hello world\n");
        assert_eq!(dotool_type_script(" indented"), "type  indented\n");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn dotool_script_does_not_run_lines_of_text_as_commands() {
        // dotool reads one command per line; text after a line break must still
        // be typed, not executed as `key`/`click` commands.
        assert_eq!(
            dotool_type_script("first line\nkey super+l\r\nclick left\n"),
            "type first line\nkey enter\ntype key super+l\nkey enter\ntype click left\nkey enter\n"
        );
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

    #[cfg(unix)]
    #[test]
    fn external_script_does_not_wait_for_inherited_stdio() {
        use std::fs;
        use std::os::unix::fs::PermissionsExt;
        use std::sync::mpsc;
        use std::thread;

        let script_path = std::env::temp_dir().join(format!(
            "handy-external-script-{}-{}.sh",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("system clock should be after UNIX_EPOCH")
                .as_nanos()
        ));
        fs::write(&script_path, "#!/bin/sh\nsleep 3 &\nexit 0\n").expect("write external script");
        let mut permissions = fs::metadata(&script_path)
            .expect("read external script metadata")
            .permissions();
        permissions.set_mode(0o700);
        fs::set_permissions(&script_path, permissions).expect("make external script executable");

        let (sender, receiver) = mpsc::channel();
        let script_path_for_thread = script_path.clone();
        thread::spawn(move || {
            let result =
                paste_via_external_script("test", script_path_for_thread.to_str().unwrap());
            sender.send(result).expect("send script result");
        });

        let result = receiver
            .recv_timeout(Duration::from_secs(1))
            .expect("external script should return without waiting for its child");
        fs::remove_file(script_path).expect("remove external script");
        assert!(result.is_ok());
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
        use danywhere_core::settings::{get_default_settings, ClipboardHandling, PasteMethod};
        use std::sync::{Arc, Mutex};

        #[test]
        fn a_text_left_on_the_clipboard_goes_through_the_host() {
            let (fake, host) = FakeHost::with_settings(&get_default_settings()).host();
            leave_on_clipboard(&*host, "Hallo").unwrap();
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
                let outcome = paste_with_values("Hallo Welt".into(), host, None, r"\s").unwrap();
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
            assert_eq!(result, Err("Enigo state not initialized".to_string()));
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
            leave_on_clipboard(&*host, "Hallo").unwrap();
            assert_eq!(fake.clip(), Clip::Text("Hallo".into()));

            let mut settings = get_default_settings();
            settings.paste_method = PasteMethod::None;
            settings.clipboard_handling = ClipboardHandling::CopyToClipboard;
            let (fake, host) = FakeHost {
                snapshots: true,
                ..FakeHost::with_settings(&settings)
            }
            .host();
            paste_with_values("Hallo Welt".into(), host, None, r"\s").unwrap();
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

        // Before a copy with ⌘C reads a selection, and when DanyWhere quits.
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
            // No shortcuts, so the key goes straight to Enigo.
            let mut settings = get_default_settings();
            settings.keyboard_implementation =
                danywhere_core::settings::KeyboardImplementation::None;
            let (_, host) = FakeHost::with_settings(&settings).host();
            assert_eq!(press_keys(&host, Vec::new(), None), Ok(()));
            assert_eq!(
                press_keys(&host, vec![AppendKey::Enter], None),
                Err("[Enter] not sent: Enigo state not initialized".to_string())
            );
        }

        #[test]
        fn keys_appended_alone_that_arent_sent_leave_the_paste_done_and_are_told() {
            // The text went in before; only the end shortcut's Enter is left,
            // and it can't go out (no Enigo). That isn't a failed paste.
            let mut settings = get_default_settings();
            settings.keyboard_implementation =
                danywhere_core::settings::KeyboardImplementation::None;
            settings.paste_method = PasteMethod::CtrlV;
            let (fake, host) = FakeHost::with_settings(&settings).host();
            let pasted =
                danywhere_core::accessibility_choice::testing::with_system_trusted(true, || {
                    super::super::paste_append_with_values(host.clone(), None, "{Enter}", None)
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

        #[test]
        fn a_key_whose_shortcuts_cant_step_aside_is_not_pressed() {
            // Tauri's shortcuts and a host that can't take them off: the
            // key never reaches Enigo.
            let mut settings = get_default_settings();
            settings.keyboard_implementation =
                danywhere_core::settings::KeyboardImplementation::Tauri;
            let (_, host) = FakeHost::with_settings(&settings).host();
            assert_eq!(
                press_keys(&host, vec![AppendKey::Enter], None),
                Err("[Enter] not sent: the shortcuts on it couldn't step aside \
                     (no shortcuts to step aside)"
                    .to_string())
            );
        }
    }
}
