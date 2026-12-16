//! Typing and the paste keys through the tools Linux has for it (wtype,
//! kwtype, dotool, ydotool, xdotool) and wl-copy: which tool is there, which
//! one goes first, and how each is called.

use crate::tool_lookup::is_installed;
use crate::typing_tool_failure::typing_tool_failure;
use crate::utils::{is_gnome_wayland, is_kde_wayland, is_wayland};
use danywhere_core::append_text::AppendKey;
use danywhere_core::own_keys::KeyWay;
use danywhere_core::settings::{PasteMethod, TypingTool};
use log::info;
use std::process::Command;
use std::sync::OnceLock;

/// The desktop as the choice of a key's way sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Desktop {
    pub wayland: bool,
    pub kde: bool,
    pub gnome: bool,
}

impl Desktop {
    /// This session's.
    pub(crate) fn now() -> Self {
        Self {
            wayland: is_wayland(),
            kde: is_kde_wayland(),
            gnome: is_gnome_wayland(),
        }
    }
}

/// The ways a key press leaves the app on `desktop`, in the order they are
/// tried, with the tools `installed` names: one list for the paste keys and
/// for the keys DanyWhere sends after a text (`own_keys_out`), so a key
/// after the text goes wherever the paste's keys can.
///
/// - Wayland: wtype (not on KDE or GNOME: neither KWin nor Mutter has the
///   virtual-keyboard-v1 protocol), then dotool, then ydotool;
/// - X11: xdotool, then ydotool;
/// - last Enigo, which is XTest: X11's windows, and under Wayland only
///   XWayland's.
pub(crate) fn key_ways(desktop: Desktop, installed: impl Fn(&str) -> bool) -> Vec<KeyWay> {
    let mut ways = Vec::new();
    if desktop.wayland {
        if !desktop.kde && !desktop.gnome && installed("wtype") {
            ways.push(KeyWay::Wtype);
        }
        if installed("dotool") {
            ways.push(KeyWay::Dotool);
        }
    } else if installed("xdotool") {
        ways.push(KeyWay::Xdotool);
    }
    if installed("ydotool") {
        ways.push(KeyWay::Ydotool);
    }
    ways.push(KeyWay::Enigo);
    ways
}

/// Sends a key press through the first of `ways` that takes it (`send`):
/// a way that fails (ydotool without its daemon, wtype on a compositor
/// without the virtual-keyboard protocol, Enigo without an X display)
/// hands over to the next one. The way that sent it, or every way's error.
pub(crate) fn send_through(
    ways: &[KeyWay],
    mut send: impl FnMut(KeyWay) -> Result<(), String>,
) -> Result<KeyWay, String> {
    let mut errors = Vec::new();
    for &way in ways {
        info!("Using {:?} for key press", way);
        match send(way) {
            Ok(()) => return Ok(way),
            Err(error) => {
                log::warn!("{:?} could not send the key press: {}", way, error);
                errors.push((way, error));
            }
        }
    }
    // One way alone (Enigo, where no tool is installed) says its own
    // error, as before there were others.
    Err(match errors.as_slice() {
        [] => "no way to send a key press".to_string(),
        [(_, error)] => error.clone(),
        _ => format!(
            "no way sent the key press ({})",
            errors
                .iter()
                .map(|(way, error)| format!("{way:?}: {error}"))
                .collect::<Vec<_>>()
                .join("; ")
        ),
    })
}

/// A modifier of a [`Chord`], the left one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Modifier {
    Ctrl,
    Shift,
    /// Super, the Windows key; `AppendKey::CmdEnter`'s on Linux.
    Super,
}

/// The key of a [`Chord`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChordKey {
    V,
    Insert,
    Return,
    Tab,
}

/// A key press with its modifiers, pressed in their order and released in
/// the reverse order: a paste's keys or one of DanyWhere's own keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Chord {
    pub modifiers: &'static [Modifier],
    pub key: ChordKey,
}

impl Chord {
    /// The keys of `paste_method`.
    pub(crate) fn paste(paste_method: &PasteMethod) -> Result<Chord, String> {
        let (modifiers, key): (&'static [Modifier], ChordKey) = match paste_method {
            PasteMethod::CtrlV => (&[Modifier::Ctrl], ChordKey::V),
            PasteMethod::CtrlShiftV => (&[Modifier::Ctrl, Modifier::Shift], ChordKey::V),
            PasteMethod::ShiftInsert => (&[Modifier::Shift], ChordKey::Insert),
            _ => return Err("Unsupported paste method".into()),
        };
        Ok(Chord { modifiers, key })
    }

    /// DanyWhere's own key press `key` after a text (`append_text`).
    pub(crate) fn of(key: AppendKey) -> Chord {
        let (modifiers, key): (&'static [Modifier], ChordKey) = match key {
            AppendKey::Enter => (&[], ChordKey::Return),
            AppendKey::Tab => (&[], ChordKey::Tab),
            AppendKey::ShiftEnter => (&[Modifier::Shift], ChordKey::Return),
            AppendKey::CtrlEnter => (&[Modifier::Ctrl], ChordKey::Return),
            AppendKey::CmdEnter => (&[Modifier::Super], ChordKey::Return),
        };
        Chord { modifiers, key }
    }
}

/// Sends `chord` through the tool `way` (not Enigo, which the caller
/// holds). `clear_modifiers` has xdotool let go of the modifier keys held
/// meanwhile, as the paste keys always did; a key of DanyWhere's own waits
/// for them to go up instead (`own_keys`).
pub(crate) fn send_chord_via(
    way: KeyWay,
    chord: Chord,
    clear_modifiers: bool,
) -> Result<(), String> {
    match way {
        KeyWay::Wtype => run_key_tool(Command::new("wtype").args(wtype_args(chord)), "wtype"),
        KeyWay::Dotool => send_via_dotool(&dotool_line(chord)),
        KeyWay::Ydotool => {
            let args = ydotool_args(chord, detect_ydotool_key_syntax())?;
            let output = ydotool_command()
                .args(&args)
                .output()
                .map_err(|e| format!("Failed to execute ydotool: {}", e))?;
            if !output.status.success() {
                return Err(ydotool_error(&output));
            }
            Ok(())
        }
        KeyWay::Xdotool => run_key_tool(
            Command::new("xdotool").args(xdotool_args(chord, clear_modifiers)),
            "xdotool",
        ),
        KeyWay::Enigo => Err("Enigo is not a tool".into()),
    }
}

/// Runs a key tool to its end: an error with its output where it failed.
fn run_key_tool(command: &mut Command, name: &str) -> Result<(), String> {
    let output = command
        .output()
        .map_err(|e| format!("Failed to execute {}: {}", name, e))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("{} failed: {}", name, stderr));
    }
    Ok(())
}

/// wtype's arguments for `chord`: `-M` presses a modifier, `-k` taps an
/// XKB keysym, `-m` releases a modifier (wtype's `mod_names`: `ctrl`,
/// `shift`, `logo`).
pub(crate) fn wtype_args(chord: Chord) -> Vec<&'static str> {
    let name = |modifier: &Modifier| match modifier {
        Modifier::Ctrl => "ctrl",
        Modifier::Shift => "shift",
        Modifier::Super => "logo",
    };
    let key = match chord.key {
        ChordKey::V => "v",
        ChordKey::Insert => "Insert",
        ChordKey::Return => "Return",
        ChordKey::Tab => "Tab",
    };
    let mut args = Vec::new();
    for modifier in chord.modifiers {
        args.extend(["-M", name(modifier)]);
    }
    args.extend(["-k", key]);
    for modifier in chord.modifiers.iter().rev() {
        args.extend(["-m", name(modifier)]);
    }
    args
}

/// `chord` as the `+`-joined names `names` gives its modifiers and key.
fn joined(
    chord: Chord,
    modifier: impl Fn(Modifier) -> &'static str,
    key: impl Fn(ChordKey) -> &'static str,
) -> String {
    chord
        .modifiers
        .iter()
        .map(|m| modifier(*m))
        .chain([key(chord.key)])
        .collect::<Vec<_>>()
        .join("+")
}

/// dotool's command for `chord`: `key` with Linux key names and the
/// modifiers `ctrl`, `shift`, `super` (dotool(1)), one line.
pub(crate) fn dotool_line(chord: Chord) -> String {
    let chord = joined(
        chord,
        |modifier| match modifier {
            Modifier::Ctrl => "ctrl",
            Modifier::Shift => "shift",
            Modifier::Super => "super",
        },
        |key| match key {
            ChordKey::V => "v",
            ChordKey::Insert => "insert",
            ChordKey::Return => "enter",
            ChordKey::Tab => "tab",
        },
    );
    format!("key {chord}\n")
}

/// Sends `line` to dotool on its standard input.
fn send_via_dotool(line: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::Stdio;
    let mut child = Command::new("dotool")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Failed to execute dotool: {}", e))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(line.as_bytes())
            .map_err(|e| format!("Failed to write to dotool: {}", e))?;
    }
    let status = child
        .wait()
        .map_err(|e| format!("Failed to wait for dotool: {}", e))?;
    if !status.success() {
        return Err("dotool failed".into());
    }
    Ok(())
}

/// ydotool's arguments for `chord` in its `syntax`: ydotool 0.1.x's names
/// (`ctrl+shift+v`), or 1.x's key codes of linux/input-event-codes.h, each
/// pressed (`:1`) and released (`:0`). ydotool 0.1.x has no name for Super
/// that this code can rely on (an unknown name may type its first letter),
/// so a chord with it is refused there and goes the next way.
pub(crate) fn ydotool_args(chord: Chord, syntax: YdotoolKeySyntax) -> Result<Vec<String>, String> {
    match syntax {
        YdotoolKeySyntax::Symbolic => {
            if chord.modifiers.contains(&Modifier::Super) {
                return Err("ydotool 0.1.x has no reliable name for Super".into());
            }
            let chord = joined(
                chord,
                |modifier| match modifier {
                    Modifier::Ctrl => "ctrl",
                    Modifier::Shift => "shift",
                    // Refused above.
                    Modifier::Super => "super",
                },
                |key| match key {
                    ChordKey::V => "v",
                    ChordKey::Insert => "insert",
                    ChordKey::Return => "enter",
                    ChordKey::Tab => "tab",
                },
            );
            Ok(vec!["key".to_string(), chord])
        }
        YdotoolKeySyntax::RawKeycodes => {
            let code = |modifier: &Modifier| match modifier {
                Modifier::Ctrl => 29,   // KEY_LEFTCTRL
                Modifier::Shift => 42,  // KEY_LEFTSHIFT
                Modifier::Super => 125, // KEY_LEFTMETA
            };
            let key = match chord.key {
                ChordKey::V => 47,
                ChordKey::Insert => 110,
                ChordKey::Return => 28,
                ChordKey::Tab => 15,
            };
            let mut args = vec!["key".to_string()];
            args.extend(chord.modifiers.iter().map(|m| format!("{}:1", code(m))));
            args.extend([format!("{key}:1"), format!("{key}:0")]);
            args.extend(
                chord
                    .modifiers
                    .iter()
                    .rev()
                    .map(|m| format!("{}:0", code(m))),
            );
            Ok(args)
        }
    }
}

/// xdotool's arguments for `chord`: `key`, with `--clearmodifiers` where
/// asked, and the keysyms `+`-joined.
pub(crate) fn xdotool_args(chord: Chord, clear_modifiers: bool) -> Vec<String> {
    let mut args = vec!["key".to_string()];
    if clear_modifiers {
        args.push("--clearmodifiers".to_string());
    }
    args.push(joined(
        chord,
        |modifier| match modifier {
            Modifier::Ctrl => "ctrl",
            Modifier::Shift => "shift",
            Modifier::Super => "super",
        },
        |key| match key {
            ChordKey::V => "v",
            ChordKey::Insert => "Insert",
            ChordKey::Return => "Return",
            ChordKey::Tab => "Tab",
        },
    ));
    args
}

/// Attempts to type text directly using Linux-native tools.
/// Returns `Ok(true)` if a native tool handled it, `Ok(false)` to fall back to enigo.
pub(super) fn try_direct_typing_linux(
    text: &str,
    preferred_tool: TypingTool,
) -> Result<bool, String> {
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
pub(super) fn is_wtype_available() -> bool {
    is_installed("wtype")
}

/// Check if dotool is available (another Wayland text input tool)
pub(super) fn is_dotool_available() -> bool {
    is_installed("dotool")
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum YdotoolKeySyntax {
    Symbolic,
    RawKeycodes,
}

pub(super) const YDOTOOL_UNKNOWN_HELP_FALLBACK: YdotoolKeySyntax = YdotoolKeySyntax::RawKeycodes;

pub(super) static YDOTOOL_KEY_SYNTAX: OnceLock<YdotoolKeySyntax> = OnceLock::new();

/// Classifies `ydotool key --help` output without relying on version or distro metadata.
pub(super) fn classify_ydotool_key_syntax(help: &str) -> Option<YdotoolKeySyntax> {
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
pub(super) fn ydotool_command() -> Command {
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
pub(super) fn detect_ydotool_key_syntax() -> YdotoolKeySyntax {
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
pub(super) fn ydotool_error(output: &std::process::Output) -> String {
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
pub(super) fn is_ydotool_available() -> bool {
    is_installed("ydotool")
}

pub(super) fn is_xdotool_available() -> bool {
    is_installed("xdotool")
}

/// Check if kwtype is available (KDE Wayland virtual keyboard input tool)
pub(super) fn is_kwtype_available() -> bool {
    is_installed("kwtype")
}

/// Check if wl-copy is available (Wayland clipboard tool)
pub(super) fn is_wl_copy_available() -> bool {
    is_installed("wl-copy")
}

/// Type text directly via wtype on Wayland.
pub(super) fn type_text_via_wtype(text: &str) -> Result<(), String> {
    let output = Command::new("wtype")
        .arg("--") // Protect against text starting with -
        .arg(text)
        .output()
        .map_err(|e| format!("Failed to execute wtype: {}", e))?;

    if !output.status.success() {
        return Err(typing_tool_failure(
            "wtype",
            output.status.code(),
            &output.stderr,
            &output.stdout,
            text,
        ));
    }

    Ok(())
}

/// Type text directly via xdotool on X11.
pub(super) fn type_text_via_xdotool(text: &str) -> Result<(), String> {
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
        return Err(typing_tool_failure(
            "xdotool",
            output.status.code(),
            &output.stderr,
            &output.stdout,
            text,
        ));
    }

    Ok(())
}

/// Builds the dotool stdin script that types `text`.
///
/// dotool reads one command per line, so each line of `text` gets its own
/// `type` command and line breaks are sent as `key enter`, like the other
/// typing tools do. Otherwise everything after the first newline would be run
/// as dotool commands instead of being typed.
pub(super) fn dotool_type_script(text: &str) -> String {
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
pub(super) fn type_text_via_dotool(text: &str) -> Result<(), String> {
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
        return Err(typing_tool_failure(
            "dotool",
            output.status.code(),
            &output.stderr,
            &output.stdout,
            text,
        ));
    }

    Ok(())
}

/// Type text directly via ydotool (uinput-based, requires ydotoold daemon).
pub(super) fn type_text_via_ydotool(text: &str) -> Result<(), String> {
    let output = ydotool_command()
        .arg("type")
        .arg("--")
        .arg(text)
        .output()
        .map_err(|e| format!("Failed to execute ydotool: {}", e))?;

    if !output.status.success() {
        return Err(typing_tool_failure(
            "ydotool",
            output.status.code(),
            &output.stderr,
            &output.stdout,
            text,
        ));
    }

    Ok(())
}

/// Type text directly via kwtype (KDE Wayland virtual keyboard, uses KDE Fake Input protocol).
pub(super) fn type_text_via_kwtype(text: &str) -> Result<(), String> {
    let output = Command::new("kwtype")
        .arg("--")
        .arg(text)
        .output()
        .map_err(|e| format!("Failed to execute kwtype: {}", e))?;

    if !output.status.success() {
        return Err(typing_tool_failure(
            "kwtype",
            output.status.code(),
            &output.stderr,
            &output.stdout,
            text,
        ));
    }

    Ok(())
}

/// Write text to clipboard via wl-copy (Wayland clipboard tool), the text
/// on its standard input (`crate::wl_copy`).
pub(super) fn write_clipboard_via_wl_copy(text: &str) -> Result<(), String> {
    crate::wl_copy::write(&[], text)
}

#[cfg(test)]
mod tests {
    use super::*;

    const YDOTOOL_0_1_8_HELP: &str = r#"
Usage: key [--delay <ms>] [--key-delay <ms>] [--repeat <times>] [--repeat-delay <ms>] <key sequence> ...
Each key sequence can be any number of modifiers and keys, separated by plus (+)
For example: alt+r Alt+F4 CTRL+alt+f3 aLT+1+2+3 ctrl+Backspace
"#;

    const YDOTOOL_1_0_4_HELP: &str = r#"
Usage: key [OPTION]... [KEYCODES]...
Since there's no way to know how many keyboard layouts are there in the world,
we're using raw keycodes now.
Syntax: <keycode>:<pressed>
e.g. 28:1 28:0 means pressing on the Enter button on a standard US keyboard.
"#;

    #[test]
    fn classifies_ydotool_0_1_8_symbolic_help() {
        assert_eq!(
            classify_ydotool_key_syntax(YDOTOOL_0_1_8_HELP),
            Some(YdotoolKeySyntax::Symbolic)
        );
    }

    #[test]
    fn classifies_ydotool_1_0_4_raw_keycode_help() {
        assert_eq!(
            classify_ydotool_key_syntax(YDOTOOL_1_0_4_HELP),
            Some(YdotoolKeySyntax::RawKeycodes)
        );
    }

    #[test]
    fn unknown_ydotool_help_falls_back_to_raw_keycodes() {
        let syntax = classify_ydotool_key_syntax("unrecognized help output")
            .unwrap_or(YDOTOOL_UNKNOWN_HELP_FALLBACK);

        assert_eq!(syntax, YdotoolKeySyntax::RawKeycodes);
    }

    fn paste(method: PasteMethod) -> Chord {
        Chord::paste(&method).unwrap()
    }

    #[test]
    fn generates_symbolic_ydotool_arguments_for_all_paste_methods() {
        let symbolic = |method| ydotool_args(paste(method), YdotoolKeySyntax::Symbolic).unwrap();
        assert_eq!(symbolic(PasteMethod::CtrlV), ["key", "ctrl+v"]);
        assert_eq!(symbolic(PasteMethod::CtrlShiftV), ["key", "ctrl+shift+v"]);
        assert_eq!(symbolic(PasteMethod::ShiftInsert), ["key", "shift+insert"]);
    }

    #[test]
    fn generates_raw_ydotool_arguments_for_all_paste_methods() {
        let raw = |method| ydotool_args(paste(method), YdotoolKeySyntax::RawKeycodes).unwrap();
        assert_eq!(
            raw(PasteMethod::CtrlV),
            ["key", "29:1", "47:1", "47:0", "29:0"]
        );
        assert_eq!(
            raw(PasteMethod::CtrlShiftV),
            ["key", "29:1", "42:1", "47:1", "47:0", "42:0", "29:0"]
        );
        assert_eq!(
            raw(PasteMethod::ShiftInsert),
            ["key", "42:1", "110:1", "110:0", "42:0"]
        );
    }

    #[test]
    fn only_the_three_paste_methods_with_keys_have_a_chord() {
        for method in [
            PasteMethod::None,
            PasteMethod::Direct,
            PasteMethod::ExternalScript,
        ] {
            assert!(Chord::paste(&method).is_err(), "{method:?}");
        }
    }

    /// The paste keys are written as before the keys after the text
    /// shared their tools.
    #[test]
    fn the_paste_keys_are_written_as_before() {
        assert_eq!(
            wtype_args(paste(PasteMethod::CtrlV)),
            ["-M", "ctrl", "-k", "v", "-m", "ctrl"]
        );
        assert_eq!(
            wtype_args(paste(PasteMethod::ShiftInsert)),
            ["-M", "shift", "-k", "Insert", "-m", "shift"]
        );
        assert_eq!(
            wtype_args(paste(PasteMethod::CtrlShiftV)),
            ["-M", "ctrl", "-M", "shift", "-k", "v", "-m", "shift", "-m", "ctrl"]
        );
        assert_eq!(dotool_line(paste(PasteMethod::CtrlV)), "key ctrl+v\n");
        assert_eq!(
            dotool_line(paste(PasteMethod::ShiftInsert)),
            "key shift+insert\n"
        );
        assert_eq!(
            dotool_line(paste(PasteMethod::CtrlShiftV)),
            "key ctrl+shift+v\n"
        );
        assert_eq!(
            xdotool_args(paste(PasteMethod::CtrlV), true),
            ["key", "--clearmodifiers", "ctrl+v"]
        );
        assert_eq!(
            xdotool_args(paste(PasteMethod::CtrlShiftV), true),
            ["key", "--clearmodifiers", "ctrl+shift+v"]
        );
        assert_eq!(
            xdotool_args(paste(PasteMethod::ShiftInsert), true),
            ["key", "--clearmodifiers", "shift+Insert"]
        );
    }

    /// Every key DanyWhere sends after a text, as each tool wants it.
    #[test]
    fn each_own_key_is_written_the_way_each_tool_wants_it() {
        use AppendKey::{CmdEnter, CtrlEnter, Enter, ShiftEnter, Tab};
        let wtype: &[(AppendKey, &[&str])] = &[
            (Enter, &["-k", "Return"]),
            (Tab, &["-k", "Tab"]),
            (ShiftEnter, &["-M", "shift", "-k", "Return", "-m", "shift"]),
            (CtrlEnter, &["-M", "ctrl", "-k", "Return", "-m", "ctrl"]),
            (CmdEnter, &["-M", "logo", "-k", "Return", "-m", "logo"]),
        ];
        for (key, args) in wtype {
            assert_eq!(wtype_args(Chord::of(*key)), *args, "wtype {key:?}");
        }
        let dotool = [
            (Enter, "key enter\n"),
            (Tab, "key tab\n"),
            (ShiftEnter, "key shift+enter\n"),
            (CtrlEnter, "key ctrl+enter\n"),
            (CmdEnter, "key super+enter\n"),
        ];
        for (key, line) in dotool {
            assert_eq!(dotool_line(Chord::of(key)), line, "dotool {key:?}");
        }
        let raw: &[(AppendKey, &[&str])] = &[
            (Enter, &["key", "28:1", "28:0"]),
            (Tab, &["key", "15:1", "15:0"]),
            (ShiftEnter, &["key", "42:1", "28:1", "28:0", "42:0"]),
            (CtrlEnter, &["key", "29:1", "28:1", "28:0", "29:0"]),
            (CmdEnter, &["key", "125:1", "28:1", "28:0", "125:0"]),
        ];
        for (key, args) in raw {
            assert_eq!(
                ydotool_args(Chord::of(*key), YdotoolKeySyntax::RawKeycodes).unwrap(),
                *args,
                "ydotool 1.x {key:?}"
            );
        }
        let symbolic = [
            (Enter, "enter"),
            (Tab, "tab"),
            (ShiftEnter, "shift+enter"),
            (CtrlEnter, "ctrl+enter"),
        ];
        for (key, chord) in symbolic {
            assert_eq!(
                ydotool_args(Chord::of(key), YdotoolKeySyntax::Symbolic).unwrap(),
                ["key", chord],
                "ydotool 0.1.x {key:?}"
            );
        }
        // No name for Super that 0.1.x surely knows: the next way sends it.
        assert!(ydotool_args(Chord::of(CmdEnter), YdotoolKeySyntax::Symbolic).is_err());
        // xdotool's keysyms; a key of DanyWhere's own clears no modifier,
        // it waited for them to go up (`own_keys`).
        let xdotool = [
            (Enter, "Return"),
            (Tab, "Tab"),
            (ShiftEnter, "shift+Return"),
            (CtrlEnter, "ctrl+Return"),
            (CmdEnter, "super+Return"),
        ];
        for (key, chord) in xdotool {
            assert_eq!(
                xdotool_args(Chord::of(key), false),
                ["key", chord],
                "xdotool {key:?}"
            );
        }
    }

    const SWAY: Desktop = Desktop {
        wayland: true,
        kde: false,
        gnome: false,
    };
    const GNOME: Desktop = Desktop {
        wayland: true,
        kde: false,
        gnome: true,
    };
    const KDE: Desktop = Desktop {
        wayland: true,
        kde: true,
        gnome: false,
    };
    const X11: Desktop = Desktop {
        wayland: false,
        kde: false,
        gnome: false,
    };

    fn every_tool(_: &str) -> bool {
        true
    }

    #[test]
    fn the_paste_keys_take_the_ways_they_took_before() {
        use KeyWay::{Dotool, Enigo, Wtype, Xdotool, Ydotool};
        // Sway and Hyprland (wlroots) have the virtual-keyboard protocol.
        assert_eq!(key_ways(SWAY, every_tool), [Wtype, Dotool, Ydotool, Enigo]);
        assert_eq!(key_ways(GNOME, every_tool), [Dotool, Ydotool, Enigo]);
        assert_eq!(key_ways(KDE, every_tool), [Dotool, Ydotool, Enigo]);
        assert_eq!(key_ways(X11, every_tool), [Xdotool, Ydotool, Enigo]);
        for desktop in [SWAY, GNOME, KDE, X11] {
            assert_eq!(key_ways(desktop, |_| false), [Enigo], "{desktop:?}");
        }
        assert_eq!(key_ways(SWAY, |tool| tool == "ydotool"), [Ydotool, Enigo]);
        assert_eq!(key_ways(X11, |tool| tool == "wtype"), [Enigo]);
    }

    #[test]
    fn a_way_that_fails_hands_over_to_the_next() {
        use KeyWay::{Dotool, Enigo, Wtype, Ydotool};
        let mut tried = Vec::new();
        let sent = send_through(&[Wtype, Dotool, Ydotool, Enigo], |way| {
            tried.push(way);
            if way == Ydotool {
                Ok(())
            } else {
                Err(format!("{way:?} refused"))
            }
        });
        assert_eq!(sent, Ok(Ydotool));
        assert_eq!(tried, [Wtype, Dotool, Ydotool]);

        let error =
            send_through(&[Dotool, Enigo], |way| Err(format!("{way:?} refused"))).unwrap_err();
        assert!(
            error.contains("Dotool refused") && error.contains("Enigo refused"),
            "{error}"
        );
    }

    #[test]
    fn dotool_script_types_single_line_text_unchanged() {
        assert_eq!(dotool_type_script("hello world"), "type hello world\n");
        assert_eq!(dotool_type_script(" indented"), "type  indented\n");
    }

    #[test]
    fn dotool_script_does_not_run_lines_of_text_as_commands() {
        // dotool reads one command per line; text after a line break must still
        // be typed, not executed as `key`/`click` commands.
        assert_eq!(
            dotool_type_script("first line\nkey super+l\r\nclick left\n"),
            "type first line\nkey enter\ntype key super+l\nkey enter\ntype click left\nkey enter\n"
        );
    }
}
