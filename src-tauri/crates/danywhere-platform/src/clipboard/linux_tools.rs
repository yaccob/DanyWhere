//! Typing and the paste keys through the tools Linux has for it (wtype,
//! kwtype, dotool, ydotool, xdotool) and wl-copy: which tool is there, which
//! one goes first, and how each is called.
//!
//! Every call of a typing or key tool has a time limit ([`run`]): one that
//! hangs is ended and counts as failed, so the paste's lock and the
//! shortcuts that stepped aside for a key don't wait for it. A key tool that
//! hung may have sent its keys already, and no other way sends them again
//! then ([`WayFailure::MaybeSent`]); only where it surely sent nothing does
//! the next way go ([`Tools::send_chord`] says how each tool tells).

use crate::own_keys_out::TextWay;
use crate::tool_lookup::is_installed;
use crate::typing_tool_failure::typing_tool_failure;
use crate::utils::{is_gnome_wayland, is_kde_wayland, is_wayland};
use danywhere_core::append_text::{AppendKey, PressedKey};
use danywhere_core::own_keys::KeyWay;
use danywhere_core::settings::{PasteMethod, TypingTool};
use log::info;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

pub(crate) mod pressed_key;
mod run;
use run::Ran;

#[cfg(test)]
mod wtype_tests;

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

/// Why a way didn't send a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WayFailure {
    /// It sent nothing: the next way may.
    Failed(String),
    /// It may have sent the keys, in part or whole (a tool that hung and
    /// was ended after it got them): no other way sends them again.
    MaybeSent(String),
}

impl From<String> for WayFailure {
    fn from(error: String) -> Self {
        WayFailure::Failed(error)
    }
}

/// Sends a key press through the first of `ways` that takes it (`send`):
/// a way that fails (ydotool without its daemon, wtype on a compositor
/// without the virtual-keyboard protocol, Enigo without an X display)
/// hands over to the next one; one that may have sent it already
/// ([`WayFailure::MaybeSent`]) hands over to none, so no key goes twice.
/// The way that sent it, or every way's error.
pub(crate) fn send_through(
    ways: &[KeyWay],
    mut send: impl FnMut(KeyWay) -> Result<(), WayFailure>,
) -> Result<KeyWay, String> {
    let mut errors = Vec::new();
    for &way in ways {
        info!("Using {:?} for key press", way);
        match send(way) {
            Ok(()) => return Ok(way),
            Err(WayFailure::Failed(error)) => {
                log::warn!("{:?} could not send the key press: {}", way, error);
                errors.push((way, error));
            }
            Err(WayFailure::MaybeSent(error)) => {
                log::warn!(
                    "{:?} may have sent the key press already, so no other way sends it: {}",
                    way,
                    error
                );
                return Err(format!(
                    "{way:?} may have sent the key press already, and no other way sent it \
                     again ({error})"
                ));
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
    /// The key that ended a recording, with its own modifiers
    /// (`AppendKey::Pressed`): [`pressed_key`] writes it for each tool.
    Pressed(PressedKey),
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

    /// Its modifiers as the shortcuts name them: the left ones.
    pub(crate) fn held_modifiers(&self) -> danywhere_core::key_combo::Modifiers {
        use danywhere_core::key_combo::Modifiers;
        if let ChordKey::Pressed(key) = self.key {
            return key.combination().modifiers;
        }
        self.modifiers
            .iter()
            .fold(Modifiers::empty(), |all, modifier| {
                all | match modifier {
                    Modifier::Ctrl => Modifiers::CTRL_LEFT,
                    Modifier::Shift => Modifiers::SHIFT_LEFT,
                    Modifier::Super => Modifiers::CMD_LEFT,
                }
            })
    }

    /// DanyWhere's own key press `key` after a text (`append_text`).
    pub(crate) fn of(key: AppendKey) -> Chord {
        let (modifiers, key): (&'static [Modifier], ChordKey) = match key {
            AppendKey::Enter => (&[], ChordKey::Return),
            AppendKey::Tab => (&[], ChordKey::Tab),
            AppendKey::ShiftEnter => (&[Modifier::Shift], ChordKey::Return),
            AppendKey::CtrlEnter => (&[Modifier::Ctrl], ChordKey::Return),
            AppendKey::CmdEnter => (&[Modifier::Super], ChordKey::Return),
            AppendKey::Pressed(key) => (&[], ChordKey::Pressed(key)),
        };
        Chord { modifiers, key }
    }
}

/// Sends `chord` through the tool `way` (not Enigo, which the caller
/// holds) as [`Tools::send_chord`] does with the system's tools.
pub(crate) fn send_chord_via(
    way: KeyWay,
    chord: Chord,
    clear_modifiers: bool,
) -> Result<(), WayFailure> {
    Tools::system().send_chord(way, chord, clear_modifiers)
}

/// The typing and key tools as DanyWhere calls them: where they are found
/// and how long each call may take.
#[derive(Debug, Clone)]
pub(crate) struct Tools {
    /// The folder they are in; `None` for the search path.
    dir: Option<PathBuf>,
    /// A key press with its modifiers ([`run::KEY_LIMIT`]).
    key: Duration,
    /// ydotool's `key --help` ([`run::PROBE_LIMIT`]).
    probe: Duration,
    /// Letting go of keys a hung tool may have left down
    /// ([`run::RELEASE_LIMIT`]).
    release: Duration,
    /// Typing a text ([`run::typing_limit`]).
    typing: fn(&str) -> Duration,
    /// Tests: where the stand-ins say that they hang
    /// ([`run::Limit::hangs_in`]).
    #[cfg(test)]
    marks: Option<PathBuf>,
}

impl Tools {
    /// The tools on the search path, with their limits.
    pub(crate) fn system() -> Self {
        Self {
            dir: None,
            key: run::KEY_LIMIT,
            probe: run::PROBE_LIMIT,
            release: run::RELEASE_LIMIT,
            typing: run::typing_limit,
            #[cfg(test)]
            marks: None,
        }
    }

    /// The run's limit of `after`.
    fn limit(&self, after: Duration) -> run::Limit {
        #[cfg(test)]
        if let Some(marks) = &self.marks {
            return run::Limit::hangs_in(after, marks);
        }
        after.into()
    }

    /// The tool `name`.
    fn command(&self, name: &str) -> Command {
        match &self.dir {
            Some(dir) => Command::new(dir.join(name)),
            None => Command::new(name),
        }
    }

    /// Sends `chord` through the tool `way` (not Enigo, which the caller
    /// holds). `clear_modifiers` has xdotool let go of the modifier keys
    /// held meanwhile, as the paste keys always did; a key of DanyWhere's
    /// own waits for them to go up instead (`own_keys`).
    ///
    /// A tool that still runs after [`run::KEY_LIMIT`] is ended. Whether it
    /// may have sent the keys by then ([`WayFailure::MaybeSent`]) each tool
    /// tells its own way:
    ///
    /// - wtype has the keys in its arguments and may have sent them before
    ///   it hung: maybe sent. Its virtual keyboard goes with it, and the
    ///   compositor lets go of what it held (wlroots' `wlr_keyboard_finish`);
    /// - dotool reads them on its standard input: where all of it was still
    ///   unread, it sent nothing, else maybe. Its uinput device goes with
    ///   it, and the kernel lets go of its keys;
    /// - ydotool and xdotool have them in their arguments: maybe sent. The
    ///   keys they may have left down are let go of by a call of their own
    ///   (ydotoold's device and XTest's outlive the tool), which sends no
    ///   press. A `ydotool key --help` that hangs before them sent nothing.
    pub(crate) fn send_chord(
        &self,
        way: KeyWay,
        chord: Chord,
        clear_modifiers: bool,
    ) -> Result<(), WayFailure> {
        match way {
            KeyWay::Wtype => {
                let args = match chord.key {
                    ChordKey::Pressed(key) => pressed_key::wtype_args(key)?,
                    _ => wtype_args(chord),
                };
                let ran = self.run_key(self.command("wtype").args(args), None)?;
                ended_well(ran, "wtype", |output| {
                    format!("wtype failed: {}", String::from_utf8_lossy(&output.stderr))
                })
            }
            KeyWay::Dotool => {
                let line = dotool_line(chord);
                let ran = self.run_key(&mut self.command("dotool"), Some(line.as_bytes()))?;
                match ran {
                    Ran::Hung {
                        unread: Some(unread),
                    } if unread >= line.len() => Err(WayFailure::Failed(format!(
                        "dotool didn't end within {:?} and had read nothing; it was ended",
                        self.key
                    ))),
                    ran => ended_well(ran, "dotool", |_| "dotool failed".to_string()),
                }
            }
            KeyWay::Ydotool => {
                let syntax = self.ydotool_key_syntax()?;
                let args = ydotool_args(chord, syntax)?;
                let ran = self.run_key(self.ydotool_command().args(&args), None)?;
                if matches!(ran, Ran::Hung { .. }) {
                    self.let_go_ydotool(chord, syntax);
                }
                ended_well(ran, "ydotool", ydotool_error)
            }
            KeyWay::Xdotool => {
                let ran = self.run_key(
                    self.command("xdotool")
                        .args(xdotool_args(chord, clear_modifiers)),
                    None,
                )?;
                if matches!(ran, Ran::Hung { .. }) {
                    self.let_go_xdotool(chord);
                }
                ended_well(ran, "xdotool", |output| {
                    format!(
                        "xdotool failed: {}",
                        String::from_utf8_lossy(&output.stderr)
                    )
                })
            }
            KeyWay::Enigo => Err(WayFailure::Failed("Enigo is not a tool".into())),
        }
    }

    /// Runs a key tool within [`Tools::key`]; a tool that can't be started
    /// sent nothing.
    fn run_key(&self, command: &mut Command, input: Option<&[u8]>) -> Result<Ran, WayFailure> {
        let program = command.get_program().to_string_lossy().into_owned();
        run::run(command, input, self.limit(self.key))
            .map_err(|e| WayFailure::Failed(format!("Failed to execute {program}: {e}")))
    }

    /// A `ydotool` command that can reach ydotoold ([`with_ydotool_socket`]).
    fn ydotool_command(&self) -> Command {
        with_ydotool_socket(self.command("ydotool"))
    }

    /// ydotool's key syntax: the system's tool's is asked once and kept
    /// ([`YDOTOOL_KEY_SYNTAX`]); a probe that hangs is an error,
    /// before anything was sent.
    fn ydotool_key_syntax(&self) -> Result<YdotoolKeySyntax, String> {
        let cached = self.dir.is_none();
        if cached {
            if let Some(syntax) = YDOTOOL_KEY_SYNTAX.get() {
                return Ok(*syntax);
            }
        }
        let ran = run::run(
            self.ydotool_command().args(["key", "--help"]),
            None,
            self.limit(self.probe),
        );
        let output = match ran {
            Ok(Ran::Ended(output)) => output,
            Ok(Ran::Hung { .. }) => {
                return Err(format!(
                    "ydotool key --help didn't end within {:?}; it was ended",
                    self.probe
                ))
            }
            Err(error) => {
                log::warn!(
                    "Could not query ydotool key syntax: {}; using raw-keycode syntax",
                    error
                );
                return Ok(YDOTOOL_UNKNOWN_HELP_FALLBACK);
            }
        };
        // ydotool 0.x writes help to stderr and its exit status varies by build.
        let mut help = String::from_utf8_lossy(&output.stdout).into_owned();
        if !help.is_empty() && !output.stderr.is_empty() {
            help.push('\n');
        }
        help.push_str(&String::from_utf8_lossy(&output.stderr));
        match classify_ydotool_key_syntax(&help) {
            Some(syntax) if cached => Ok(*YDOTOOL_KEY_SYNTAX.get_or_init(|| {
                info!("Detected ydotool key syntax: {:?}", syntax);
                syntax
            })),
            Some(syntax) => Ok(syntax),
            None => {
                // Preserve Handy's existing behavior and compatibility with current ydotool.
                log::warn!(
                    "Could not recognize ydotool key --help output (exit status {:?}); using raw-keycode syntax",
                    output.status.code()
                );
                Ok(YDOTOOL_UNKNOWN_HELP_FALLBACK)
            }
        }
    }

    /// Lets go of `chord`'s keys on ydotoold's device after a ydotool that
    /// hung: releases only, in 1.x's key codes. ydotool 0.1.x's names press
    /// and release together, so there's nothing to send there.
    fn let_go_ydotool(&self, chord: Chord, syntax: YdotoolKeySyntax) {
        if syntax != YdotoolKeySyntax::RawKeycodes {
            log::warn!("ydotool 0.1.x can't let go of keys alone; nothing to release");
            return;
        }
        let args = ydotool_release_args(chord);
        self.let_go("ydotool", self.ydotool_command().args(&args));
    }

    /// Lets go of `chord`'s keys on XTest's keyboard after an xdotool that
    /// hung.
    fn let_go_xdotool(&self, chord: Chord) {
        let mut args = vec!["keyup".to_string()];
        args.extend(xdotool_names(chord));
        self.let_go("xdotool", self.command("xdotool").args(&args));
    }

    /// Runs a call that lets go of keys, within [`Tools::release`].
    fn let_go(&self, name: &str, command: &mut Command) {
        match run::run(command, None, self.limit(self.release)) {
            Ok(Ran::Ended(output)) if output.status.success() => {
                info!("{name} let go of the keys it may have left down")
            }
            Ok(Ran::Ended(output)) => log::warn!(
                "{name} could not let go of the keys it may have left down: {:?}",
                output.status.code()
            ),
            Ok(Ran::Hung { .. }) => {
                log::warn!("{name} hung again while letting go of the keys; it was ended")
            }
            Err(error) => log::warn!("{name} could not let go of the keys: {error}"),
        }
    }

    /// Runs a typing tool within [`Tools::typing`] for `text`; one that
    /// hung is ended and is an error.
    fn run_typing(
        &self,
        command: &mut Command,
        input: Option<&[u8]>,
        name: &str,
        text: &str,
    ) -> Result<std::process::Output, String> {
        let limit = (self.typing)(text);
        match run::run(command, input, self.limit(limit)) {
            Ok(Ran::Ended(output)) => Ok(output),
            Ok(Ran::Hung { .. }) => Err(format!(
                "{name} didn't finish typing within {limit:?} and was ended"
            )),
            Err(e) => Err(format!("Failed to execute {name}: {e}")),
        }
    }
}

/// A key tool's run that ended: well, or an error `failed` describes; one
/// that hung may have sent its keys.
fn ended_well(
    ran: Ran,
    name: &str,
    failed: impl FnOnce(&std::process::Output) -> String,
) -> Result<(), WayFailure> {
    match ran {
        Ran::Ended(output) if output.status.success() => Ok(()),
        Ran::Ended(output) => Err(WayFailure::Failed(failed(&output))),
        Ran::Hung { .. } => Err(WayFailure::MaybeSent(format!(
            "{name} didn't end within its time and was ended; it may have sent the keys"
        ))),
    }
}

/// The last arguments of every call of wtype: one more key in its keymap,
/// which is only let go of, never pressed.
///
/// wtype makes a keymap of its own for each call, with the keys that call
/// names in their order. GTK 3 leaves a keymap's last key out when it looks
/// for the keys of its shortcuts (`keycode < max_keycode` in its
/// gdkkeys-wayland.c), so a paste's only key did nothing in a GTK 3 window
/// and a WebKitGTK page, Shift+Insert nothing in Firefox, and an Enter didn't
/// send a one-line field. With this key behind it, the key meant isn't the
/// last.
///
/// `VoidSymbol` is XKB's name for a key that means nothing: no character
/// and no modifier. `-p` sends its release alone. sway hands no window the
/// release of a key whose press it didn't send; a compositor that hands it
/// on (labwc) gives a window the release of a key it never saw go down.
/// wtype knows `-p` since its first version, 0.1.
const WTYPE_SPARE_KEY: [&str; 2] = ["-p", "VoidSymbol"];

/// wtype's arguments for `chord`: `-M` presses a modifier, `-k` taps an
/// XKB keysym, `-m` releases a modifier (wtype's `mod_names`: `ctrl`,
/// `shift`, `logo`), and [`WTYPE_SPARE_KEY`].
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
        ChordKey::Pressed(key) => return pressed_key::wtype_args(key).unwrap_or_default(),
    };
    let mut args = Vec::new();
    for modifier in chord.modifiers {
        args.extend(["-M", name(modifier)]);
    }
    args.extend(["-k", key]);
    for modifier in chord.modifiers.iter().rev() {
        args.extend(["-m", name(modifier)]);
    }
    args.extend(WTYPE_SPARE_KEY);
    args
}

/// wtype's arguments that type `text`, and [`WTYPE_SPARE_KEY`], since a
/// text may end in an Enter or a Tab. An option can't follow wtype's `--`,
/// so the hyphens a text begins with, which would make it an option, are
/// typed as keys.
fn wtype_text_args(text: &str) -> Vec<&str> {
    let rest = text.trim_start_matches('-');
    let mut args = ["-k", "minus"].repeat(text.len() - rest.len());
    if !rest.is_empty() {
        args.push(rest);
    }
    args.extend(WTYPE_SPARE_KEY);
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
    if let ChordKey::Pressed(key) = chord.key {
        return pressed_key::dotool_line(key);
    }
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
            // Written above.
            ChordKey::Pressed(_) => "",
        },
    );
    format!("key {chord}\n")
}

/// ydotool's arguments for `chord` in its `syntax`: ydotool 0.1.x's names
/// (`ctrl+shift+v`), or 1.x's key codes of linux/input-event-codes.h, each
/// pressed (`:1`) and released (`:0`). ydotool 0.1.x has no name for Super
/// that this code can rely on (an unknown name may type its first letter),
/// so a chord with it is refused there and goes the next way.
pub(crate) fn ydotool_args(chord: Chord, syntax: YdotoolKeySyntax) -> Result<Vec<String>, String> {
    if let ChordKey::Pressed(key) = chord.key {
        return pressed_key::ydotool_args(key, syntax);
    }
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
                    // Written above.
                    ChordKey::Pressed(_) => "",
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
                ChordKey::Pressed(_) => return Err("written above".into()),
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
    args.push(xdotool_names(chord).join("+"));
    args
}

/// xdotool's keysyms of `chord`, its modifiers first.
fn xdotool_names(chord: Chord) -> Vec<String> {
    if let ChordKey::Pressed(key) = chord.key {
        return pressed_key::xdotool_names(key);
    }
    chord
        .modifiers
        .iter()
        .map(|modifier| match modifier {
            Modifier::Ctrl => "ctrl",
            Modifier::Shift => "shift",
            Modifier::Super => "super",
        })
        .chain([match chord.key {
            ChordKey::V => "v",
            ChordKey::Insert => "Insert",
            ChordKey::Return => "Return",
            ChordKey::Tab => "Tab",
            // Written above.
            ChordKey::Pressed(_) => "",
        }])
        .map(str::to_string)
        .collect()
}

/// ydotool 1.x's arguments that let go of `chord`'s keys: the key and its
/// modifiers, each released (`:0`), none pressed.
pub(crate) fn ydotool_release_args(chord: Chord) -> Vec<String> {
    let pressed = ydotool_args(chord, YdotoolKeySyntax::RawKeycodes).unwrap_or_default();
    pressed
        .into_iter()
        .filter(|arg| arg == "key" || arg.ends_with(":0"))
        .collect()
}

/// Runs a typing tool that types through a uinput device (its way, and
/// the run itself), for the text's modifiers (`clipboard::type_through`).
pub(super) type Typed<'a> =
    dyn FnMut(KeyWay, &mut dyn FnMut() -> Result<(), String>) -> Result<(), String> + 'a;

/// Attempts to type text directly using Linux-native tools.
/// Returns how the text went in if a native tool handled it (kwtype or
/// another, for the keys after it), `Ok(None)` to fall back to enigo.
///
/// dotool and ydotool type through a uinput device, which handy-keys reads
/// like a keyboard: they type inside `typed`, which says that their
/// modifiers are DanyWhere's (`clipboard::type_through`).
pub(super) fn try_direct_typing_linux(
    text: &str,
    preferred_tool: TypingTool,
    typed: &mut Typed<'_>,
) -> Result<Option<TextWay>, String> {
    // If user specified a tool, try only that one
    if preferred_tool != TypingTool::Auto {
        return match preferred_tool {
            TypingTool::Wtype if is_wtype_available() => {
                info!("Using user-specified wtype");
                type_text_via_wtype(text)?;
                Ok(Some(TextWay::Other))
            }
            TypingTool::Kwtype if is_kwtype_available() => {
                info!("Using user-specified kwtype");
                type_text_via_kwtype(text)?;
                Ok(Some(TextWay::Kwtype))
            }
            TypingTool::Dotool if is_dotool_available() => {
                info!("Using user-specified dotool");
                typed(KeyWay::Dotool, &mut || type_text_via_dotool(text))?;
                Ok(Some(TextWay::Other))
            }
            TypingTool::Ydotool if is_ydotool_available() => {
                info!("Using user-specified ydotool");
                typed(KeyWay::Ydotool, &mut || type_text_via_ydotool(text))?;
                Ok(Some(TextWay::Other))
            }
            TypingTool::Xdotool if is_xdotool_available() => {
                info!("Using user-specified xdotool");
                type_text_via_xdotool(text)?;
                Ok(Some(TextWay::Other))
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
            return Ok(Some(TextWay::Kwtype));
        }
        // Wayland: prefer wtype, then dotool, then ydotool
        // Note: wtype doesn't work on KDE (no zwp_virtual_keyboard_manager_v1 support)
        // or on GNOME/Mutter (same reason — Mutter deliberately does not implement
        // the virtual-keyboard-v1 protocol).
        if !is_kde_wayland() && !is_gnome_wayland() && is_wtype_available() {
            info!("Using wtype for direct text input");
            type_text_via_wtype(text)?;
            return Ok(Some(TextWay::Other));
        }
        if is_dotool_available() {
            info!("Using dotool for direct text input");
            typed(KeyWay::Dotool, &mut || type_text_via_dotool(text))?;
            return Ok(Some(TextWay::Other));
        }
        if is_ydotool_available() {
            info!("Using ydotool for direct text input");
            typed(KeyWay::Ydotool, &mut || type_text_via_ydotool(text))?;
            return Ok(Some(TextWay::Other));
        }
    } else {
        // X11: prefer xdotool, then ydotool
        if is_xdotool_available() {
            info!("Using xdotool for direct text input");
            type_text_via_xdotool(text)?;
            return Ok(Some(TextWay::Other));
        }
        if is_ydotool_available() {
            info!("Using ydotool for direct text input");
            typed(KeyWay::Ydotool, &mut || type_text_via_ydotool(text))?;
            return Ok(Some(TextWay::Other));
        }
    }

    Ok(None)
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

/// `command`, a ydotool, that can reach ydotoold when `YDOTOOL_SOCKET` is
/// not set (autostart, desktop launcher): distro packages put the socket in
/// different places, such as /tmp on Fedora and /run/ydotoold on NixOS.
fn with_ydotool_socket(mut command: Command) -> Command {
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
    type_with_wtype(&Tools::system(), text)
}

fn type_with_wtype(tools: &Tools, text: &str) -> Result<(), String> {
    let output = tools.run_typing(
        tools.command("wtype").args(wtype_text_args(text)),
        None,
        "wtype",
        text,
    )?;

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
    type_with_xdotool(&Tools::system(), text)
}

fn type_with_xdotool(tools: &Tools, text: &str) -> Result<(), String> {
    // A typing that hung is ended; the modifiers are let go of below all
    // the same.
    let output = tools.run_typing(
        tools
            .command("xdotool")
            .arg("type")
            .arg("--clearmodifiers")
            .arg("--")
            .arg(text),
        None,
        "xdotool",
        text,
    );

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
    match run::run(
        tools.command("xdotool").arg("keyup").args([
            "Control_L",
            "Control_R",
            "Shift_L",
            "Shift_R",
            "Alt_L",
            "Alt_R",
            "Super_L",
            "Super_R",
        ]),
        None,
        tools.limit(tools.release),
    ) {
        Ok(Ran::Hung { .. }) => log::warn!("xdotool modifier cleanup hung and was ended"),
        Ok(Ran::Ended(cleanup_output)) if !cleanup_output.status.success() => {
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

    let output = output?;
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
    type_with_dotool(&Tools::system(), text)
}

fn type_with_dotool(tools: &Tools, text: &str) -> Result<(), String> {
    // Its uinput device goes with a dotool that hung and was ended, and the
    // kernel lets go of the keys it held.
    let script = dotool_type_script(text);
    let output = tools.run_typing(
        &mut tools.command("dotool"),
        Some(script.as_bytes()),
        "dotool",
        text,
    )?;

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
    type_with_ydotool(&Tools::system(), text)
}

fn type_with_ydotool(tools: &Tools, text: &str) -> Result<(), String> {
    let output = tools.run_typing(
        tools.ydotool_command().arg("type").arg("--").arg(text),
        None,
        "ydotool",
        text,
    );
    // ydotoold's device outlives a ydotool that hung: the Shift it types
    // capitals with is let go of (1.x; 0.1.x presses and releases at once).
    if output.is_err() {
        if let Ok(YdotoolKeySyntax::RawKeycodes) = tools.ydotool_key_syntax() {
            tools.let_go(
                "ydotool",
                tools
                    .ydotool_command()
                    .args(["key", "42:0", "54:0", "29:0", "125:0"]),
            );
        }
    }
    let output = output?;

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
    type_with_kwtype(&Tools::system(), text)
}

fn type_with_kwtype(tools: &Tools, text: &str) -> Result<(), String> {
    let output = tools.run_typing(
        tools.command("kwtype").arg("--").arg(text),
        None,
        "kwtype",
        text,
    )?;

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
            ["-M", "ctrl", "-k", "v", "-m", "ctrl", "-p", "VoidSymbol"]
        );
        assert_eq!(
            wtype_args(paste(PasteMethod::ShiftInsert)),
            [
                "-M",
                "shift",
                "-k",
                "Insert",
                "-m",
                "shift",
                "-p",
                "VoidSymbol"
            ]
        );
        assert_eq!(
            wtype_args(paste(PasteMethod::CtrlShiftV)),
            [
                "-M",
                "ctrl",
                "-M",
                "shift",
                "-k",
                "v",
                "-m",
                "shift",
                "-m",
                "ctrl",
                "-p",
                "VoidSymbol"
            ]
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
            let args = [*args, &["-p", "VoidSymbol"]].concat();
            assert_eq!(wtype_args(Chord::of(*key)), args, "wtype {key:?}");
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
                Err(format!("{way:?} refused").into())
            }
        });
        assert_eq!(sent, Ok(Ydotool));
        assert_eq!(tried, [Wtype, Dotool, Ydotool]);

        let error = send_through(&[Dotool, Enigo], |way| {
            Err(WayFailure::Failed(format!("{way:?} refused")))
        })
        .unwrap_err();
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

    #[test]
    fn a_way_that_may_have_sent_the_key_hands_over_to_none() {
        use KeyWay::{Dotool, Enigo, Wtype};
        let mut tried = Vec::new();
        let error = send_through(&[Wtype, Dotool, Enigo], |way| {
            tried.push(way);
            Err(WayFailure::MaybeSent(format!("{way:?} hung")))
        })
        .unwrap_err();
        assert_eq!(tried, [Wtype]);
        assert!(error.contains("may have sent"), "{error}");
    }

    #[test]
    fn the_paste_keys_modifiers_are_the_left_ones() {
        use danywhere_core::key_combo::Modifiers;
        assert_eq!(
            paste(PasteMethod::CtrlV).held_modifiers(),
            Modifiers::CTRL_LEFT
        );
        assert_eq!(
            paste(PasteMethod::CtrlShiftV).held_modifiers(),
            Modifiers::CTRL_LEFT | Modifiers::SHIFT_LEFT
        );
        assert_eq!(
            Chord::of(AppendKey::CmdEnter).held_modifiers(),
            Modifiers::CMD_LEFT
        );
        assert_eq!(
            Chord::of(AppendKey::Enter).held_modifiers(),
            Modifiers::empty()
        );
    }

    #[test]
    fn letting_go_of_a_chord_on_ydotoold_presses_nothing() {
        assert_eq!(
            ydotool_release_args(Chord::of(AppendKey::CtrlEnter)),
            ["key", "28:0", "29:0"]
        );
        assert_eq!(
            ydotool_release_args(paste(PasteMethod::CtrlShiftV)),
            ["key", "47:0", "42:0", "29:0"]
        );
    }

    /// The tools as stand-ins that hang or answer: each writes what it was
    /// asked into the log beside it.
    mod hanging_tools {
        use super::super::*;
        use danywhere_core::test_program;
        use std::path::Path;
        use std::time::Instant;

        /// What a stand-in that hangs is given: it says so in its folder
        /// (`run::Limit::hangs_in`), then waits far past each limit here,
        /// never waited for.
        const HANG: &str = "{ : > \"$marks/hangs.$$\"; exec sleep 30; }";

        /// The help text of ydotool 1.x.
        const RAW_HELP: &str = "echo 'Syntax: <keycode>:<pressed>'; exit 0";

        /// Tools in `dir` with limits of a few hundred milliseconds, which a
        /// stand-in reaches only once it says it hangs.
        fn tools_in(dir: &Path) -> Tools {
            Tools {
                dir: Some(dir.to_path_buf()),
                key: Duration::from_millis(400),
                probe: Duration::from_millis(400),
                release: Duration::from_secs(5),
                typing: |_| Duration::from_millis(400),
                marks: Some(dir.to_path_buf()),
            }
        }

        /// A stand-in `name` in `dir` that logs its arguments, then runs
        /// `body`.
        fn stand_in(dir: &Path, name: &str, body: &str) {
            let log = dir.join("log");
            test_program::write(
                &dir.join(name),
                &format!(
                    "#!/bin/sh\nmarks='{}'\necho \"{name} $*\" >> '{}'\n{body}\n",
                    dir.display(),
                    log.display()
                ),
            );
        }

        fn log(dir: &Path) -> String {
            std::fs::read_to_string(dir.join("log")).unwrap_or_default()
        }

        /// Sends `key` through `ways` with `tools`, Enigo a stand-in that
        /// logs: the result, and how long it took.
        fn send(
            tools: &Tools,
            dir: &Path,
            ways: &[KeyWay],
            key: AppendKey,
        ) -> (Result<KeyWay, String>, Duration) {
            let started = Instant::now();
            let sent = send_through(ways, |way| match way {
                KeyWay::Enigo => {
                    let mut log = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(dir.join("log"))
                        .unwrap();
                    std::io::Write::write_all(&mut log, b"enigo\n").unwrap();
                    Ok(())
                }
                tool => tools.send_chord(tool, Chord::of(key), false),
            });
            (sent, started.elapsed())
        }

        fn quick(took: Duration) {
            assert!(took < Duration::from_secs(5), "took {took:?}");
        }

        #[test]
        fn a_wtype_that_hangs_is_ended_and_no_way_sends_the_key_again() {
            let dir = tempfile::tempdir().unwrap();
            stand_in(dir.path(), "wtype", HANG);
            stand_in(dir.path(), "dotool", "cat > /dev/null");
            let (sent, took) = send(
                &tools_in(dir.path()),
                dir.path(),
                &[KeyWay::Wtype, KeyWay::Dotool, KeyWay::Enigo],
                AppendKey::Enter,
            );
            quick(took);
            let error = sent.unwrap_err();
            assert!(error.contains("may have sent"), "{error}");
            assert_eq!(log(dir.path()), "wtype -k Return -p VoidSymbol\n");
        }

        #[test]
        fn a_dotool_that_hung_before_reading_its_key_hands_it_on() {
            let dir = tempfile::tempdir().unwrap();
            stand_in(dir.path(), "dotool", HANG);
            stand_in(
                dir.path(),
                "ydotool",
                &format!("[ \"$2\" = --help ] && {{ {RAW_HELP}; }}\nexit 0"),
            );
            let (sent, took) = send(
                &tools_in(dir.path()),
                dir.path(),
                &[KeyWay::Dotool, KeyWay::Ydotool, KeyWay::Enigo],
                AppendKey::ShiftEnter,
            );
            quick(took);
            assert_eq!(sent, Ok(KeyWay::Ydotool));
            assert_eq!(
                log(dir.path()),
                "dotool \nydotool key --help\nydotool key 42:1 28:1 28:0 42:0\n"
            );
        }

        #[test]
        fn a_dotool_that_read_its_key_and_hung_sends_it_no_second_time() {
            let dir = tempfile::tempdir().unwrap();
            let log_file = dir.path().join("log");
            stand_in(
                dir.path(),
                "dotool",
                &format!(
                    "read line\necho \"read $line\" >> '{}'\n{HANG}",
                    log_file.display()
                ),
            );
            stand_in(dir.path(), "ydotool", "exit 0");
            let (sent, took) = send(
                &tools_in(dir.path()),
                dir.path(),
                &[KeyWay::Dotool, KeyWay::Ydotool, KeyWay::Enigo],
                AppendKey::Enter,
            );
            quick(took);
            assert!(sent.unwrap_err().contains("may have sent"));
            assert_eq!(log(dir.path()), "dotool \nread key enter\n");
        }

        /// ydotoold's device outlives the ydotool that hung: its Ctrl is let
        /// go of, by releases alone.
        #[test]
        fn a_ydotool_that_hangs_lets_go_of_its_keys_and_no_way_sends_again() {
            let dir = tempfile::tempdir().unwrap();
            stand_in(
                dir.path(),
                "ydotool",
                &format!(
                    "[ \"$2\" = --help ] && {{ {RAW_HELP}; }}\ncase \"$*\" in *:1*) {HANG};; esac\nexit 0"
                ),
            );
            let (sent, took) = send(
                &tools_in(dir.path()),
                dir.path(),
                &[KeyWay::Ydotool, KeyWay::Enigo],
                AppendKey::CtrlEnter,
            );
            quick(took);
            assert!(sent.unwrap_err().contains("may have sent"));
            assert_eq!(
                log(dir.path()),
                "ydotool key --help\nydotool key 29:1 28:1 28:0 29:0\nydotool key 28:0 29:0\n"
            );
        }

        #[test]
        fn a_ydotool_whose_help_hangs_sent_nothing_and_hands_the_key_on() {
            let dir = tempfile::tempdir().unwrap();
            stand_in(dir.path(), "ydotool", HANG);
            let (sent, took) = send(
                &tools_in(dir.path()),
                dir.path(),
                &[KeyWay::Ydotool, KeyWay::Enigo],
                AppendKey::Enter,
            );
            quick(took);
            assert_eq!(sent, Ok(KeyWay::Enigo));
            assert_eq!(log(dir.path()), "ydotool key --help\nenigo\n");
        }

        /// XTest's keyboard outlives the xdotool that hung: its keys are let
        /// go of.
        #[test]
        fn an_xdotool_that_hangs_lets_go_of_its_keys_and_no_way_sends_again() {
            let dir = tempfile::tempdir().unwrap();
            stand_in(
                dir.path(),
                "xdotool",
                &format!("[ \"$1\" = key ] && {HANG}\nexit 0"),
            );
            stand_in(dir.path(), "ydotool", "exit 0");
            let (sent, took) = send(
                &tools_in(dir.path()),
                dir.path(),
                &[KeyWay::Xdotool, KeyWay::Ydotool, KeyWay::Enigo],
                AppendKey::ShiftEnter,
            );
            quick(took);
            assert!(sent.unwrap_err().contains("may have sent"));
            assert_eq!(
                log(dir.path()),
                "xdotool key shift+Return\nxdotool keyup shift Return\n"
            );
        }

        /// A tool that ends by itself, well or not, goes as before.
        #[test]
        fn a_tool_that_fails_at_once_hands_the_key_on_as_before() {
            let dir = tempfile::tempdir().unwrap();
            stand_in(
                dir.path(),
                "wtype",
                "echo 'no virtual keyboard' >&2\nexit 1",
            );
            stand_in(dir.path(), "dotool", "cat > /dev/null\nexit 0");
            let (sent, _) = send(
                &tools_in(dir.path()),
                dir.path(),
                &[KeyWay::Wtype, KeyWay::Dotool, KeyWay::Enigo],
                AppendKey::Tab,
            );
            assert_eq!(sent, Ok(KeyWay::Dotool));
        }

        #[test]
        fn a_typing_tool_that_hangs_is_ended_and_the_typing_fails() {
            let dir = tempfile::tempdir().unwrap();
            let tools = tools_in(dir.path());
            stand_in(dir.path(), "wtype", HANG);
            stand_in(dir.path(), "kwtype", HANG);
            stand_in(dir.path(), "dotool", HANG);
            stand_in(
                dir.path(),
                "ydotool",
                &format!(
                    "[ \"$2\" = --help ] && {{ {RAW_HELP}; }}\n[ \"$1\" = type ] && {HANG}\nexit 0"
                ),
            );
            stand_in(
                dir.path(),
                "xdotool",
                &format!("[ \"$1\" = type ] && {HANG}\nexit 0"),
            );
            type Typer = fn(&Tools, &str) -> Result<(), String>;
            let typers: [(&str, Typer); 5] = [
                ("wtype", type_with_wtype),
                ("kwtype", type_with_kwtype),
                ("dotool", type_with_dotool),
                ("ydotool", type_with_ydotool),
                ("xdotool", type_with_xdotool),
            ];
            for (name, type_with) in typers {
                let started = Instant::now();
                let error = type_with(&tools, "Hallo").unwrap_err();
                quick(started.elapsed());
                assert!(error.contains("didn't finish typing"), "{name}: {error}");
            }
            let log = log(dir.path());
            // The Shift ydotool types capitals with, and xdotool's modifiers,
            // are let go of.
            assert!(log.contains("ydotool key 42:0 54:0 29:0 125:0\n"), "{log}");
            assert!(log.contains("xdotool keyup Control_L"), "{log}");
        }
    }
}
