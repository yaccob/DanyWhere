//! DanyWhere: the keys DanyWhere sends itself after a dictation's text, as
//! they leave through Enigo: the core's [`KeySender`]
//! (`danywhere_core::own_keys`, which decides how each key goes out).
//!
//! - The mark: handy-keys lets an event pass unjudged that carries the
//!   value [`HANDY_KEYS_PASS_MARK`], in `EventSourceUserData` on macOS and
//!   in `dwExtraInfo` on Windows. A marked key goes out through an Enigo of
//!   its own that sets it, so the paste chord and typed text keep Enigo's
//!   usual mark. Linux has no mark.
//! - The place a text went into ([`front_window`]), taken by the caller
//!   right before the text goes in and compared before a key after a wait,
//!   so such a key goes only where the text went: macOS the application in
//!   front with its window that has the keyboard focus (`AXFocusedWindow`,
//!   compared with `CFEqual`; the application alone where it doesn't
//!   answer in time), Windows the foreground window's handle, X11
//!   `_NET_ACTIVE_WINDOW`; Wayland doesn't say.
//! - The way each key takes is asked of the host for each key, once it
//!   waited for the modifier keys (`PlatformHost::own_key_reach`).
//! - The modifier keys held now ([`modifiers_held`]): macOS asks the HID
//!   system's state key by key, Windows `GetAsyncKeyState`, X11 the
//!   keyboard's map against its modifier mapping; Wayland can't be asked
//!   and counts as none held.
//! - [`send`] sends from a worker thread, each press on the main thread as
//!   every Enigo call; the shortcuts step aside there through the app
//!   ([`PlatformHost::step_aside`]). [`send_on_main_thread`] is for a paste
//!   that runs there with Enigo in hand: nothing steps aside and nothing
//!   waits for the person, since a shortcut's registration may itself wait
//!   for the main thread.

use std::time::Duration;

use danywhere_core::append_text::AppendKey;
use danywhere_core::own_keys::{
    CannotStepAside, FrontWindow, KeySender, OwnKeys, Pace, Reach, Unsent, Why,
};
use enigo::{Direction, Enigo, Key, Keyboard, Settings};

use crate::platform_host::{Host, PlatformHost};

/// The value handy-keys' event tap (macOS) and keyboard hook (Windows) let
/// pass without judging the event: the mark it puts on the events it sends
/// on for a tapped tap-through key ("HKTT", `REPLAY_MARKER` and
/// `REPLAY_EXTRA_INFO` in `src/platform/macos/listener.rs` and
/// `src/platform/windows/listener.rs` of the pinned fork). The library
/// doesn't export it; a test reads it from the pinned fork's source.
pub const HANDY_KEYS_PASS_MARK: u32 = 0x484B_5454;

/// Sends `keys` after a dictation's text, as `host`'s reach lets them pass
/// the shortcuts (`own_keys`), only into `window`, the one [`front_window`]
/// named right before the text went in, and tells `host` what came of it.
/// Call from a worker thread, never the main thread.
pub fn send(host: &Host, keys: &[AppendKey], window: Option<FrontWindow>) -> Result<(), Unsent> {
    let own = host.own_keys().unwrap_or_default();
    let mut sender = WorkerKeys { host, mark: None };
    let mut aside = host.step_aside();
    let sent = own.send(keys, window, &mut sender, aside.as_mut(), Pace::WORKER);
    host.own_keys_sent(&sent);
    sent
}

/// [`send`] from the main thread with `enigo` in hand (the receipt
/// sequenced paste): a key that would need its shortcuts to step aside, or
/// meets a modifier held, isn't sent.
pub fn send_on_main_thread(
    enigo: &mut Enigo,
    host: &dyn PlatformHost,
    keys: &[AppendKey],
    window: Option<FrontWindow>,
) -> Result<(), Unsent> {
    let own: OwnKeys = host.own_keys().unwrap_or_default();
    let mut sender = MainKeys { host, plain: enigo };
    let mut aside = CannotStepAside("the shortcuts can't step aside from the main thread");
    let sent = own.send(keys, window, &mut sender, &mut aside, Pace::MAIN_THREAD);
    host.own_keys_sent(&sent);
    sent
}

/// Tells `host` that `keys` weren't sent, for `why`: where a paste never
/// got as far as [`send`] or [`send_on_main_thread`].
pub fn not_sent(host: &dyn PlatformHost, keys: &[AppendKey], why: Why) {
    host.own_keys_sent(&Err(Unsent {
        keys: keys.to_vec(),
        why,
    }));
}

/// The keys from a worker thread: each press on the main thread.
struct WorkerKeys<'a> {
    host: &'a Host,
    /// Whether an Enigo with the mark can be made, once asked.
    mark: Option<bool>,
}

impl KeySender for WorkerKeys<'_> {
    fn reach(&mut self) -> Reach {
        self.host.own_key_reach()
    }

    fn front_window(&mut self) -> Option<FrontWindow> {
        front_window()
    }

    fn can_mark(&mut self) -> bool {
        if !MARKS {
            return false;
        }
        let host = self.host;
        *self.mark.get_or_insert_with(|| {
            crate::clipboard::with_enigo(host, |_| Ok(Enigo::new(&marked_settings()).is_ok()))
                .unwrap_or(false)
        })
    }

    fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
        crate::clipboard::with_enigo(self.host, move |plain| {
            if marked {
                let mut enigo = Enigo::new(&marked_settings())
                    .map_err(|e| format!("No Enigo with the mark: {e}"))?;
                press(&mut enigo, key)
            } else {
                press(plain, key)
            }
        })
    }

    fn modifiers_held(&mut self) -> bool {
        modifiers_held()
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// The keys on the main thread, with Enigo in hand.
struct MainKeys<'a> {
    host: &'a dyn PlatformHost,
    plain: &'a mut Enigo,
}

impl KeySender for MainKeys<'_> {
    fn reach(&mut self) -> Reach {
        self.host.own_key_reach()
    }

    fn front_window(&mut self) -> Option<FrontWindow> {
        front_window()
    }

    fn can_mark(&mut self) -> bool {
        MARKS && Enigo::new(&marked_settings()).is_ok()
    }

    fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
        if marked {
            let mut enigo = Enigo::new(&marked_settings())
                .map_err(|e| format!("No Enigo with the mark: {e}"))?;
            press(&mut enigo, key)
        } else {
            press(self.plain, key)
        }
    }

    fn modifiers_held(&mut self) -> bool {
        modifiers_held()
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// Whether this system's backend reads a mark on a key (handy-keys on
/// macOS and Windows); on Linux nothing does.
const MARKS: bool = cfg!(any(target_os = "macos", target_os = "windows"));

/// Enigo's settings for keys that carry [`HANDY_KEYS_PASS_MARK`]. Never a
/// prompt for permission: a key is sent only where DanyWhere may already.
fn marked_settings() -> Settings {
    Settings {
        windows_dw_extra_info: Some(HANDY_KEYS_PASS_MARK as usize),
        event_source_user_data: Some(i64::from(HANDY_KEYS_PASS_MARK)),
        open_prompt_to_get_permissions: false,
        ..Settings::default()
    }
}

/// Presses and releases `key` with its modifier around it.
fn press(enigo: &mut Enigo, key: AppendKey) -> Result<(), String> {
    let (modifier, key) = match key {
        AppendKey::Enter => (None, Key::Return),
        AppendKey::Tab => (None, Key::Tab),
        AppendKey::ShiftEnter => (Some(Key::Shift), Key::Return),
        AppendKey::CtrlEnter => (Some(Key::Control), Key::Return),
        AppendKey::CmdEnter => (Some(Key::Meta), Key::Return),
    };
    if let Some(modifier) = modifier {
        enigo
            .key(modifier, Direction::Press)
            .map_err(|e| format!("Failed to press {modifier:?}: {e}"))?;
    }
    let tapped = enigo
        .key(key, Direction::Press)
        .map_err(|e| format!("Failed to press {key:?}: {e}"))
        .and_then(|()| {
            enigo
                .key(key, Direction::Release)
                .map_err(|e| format!("Failed to release {key:?}: {e}"))
        });
    if let Some(modifier) = modifier {
        enigo
            .key(modifier, Direction::Release)
            .map_err(|e| format!("Failed to release {modifier:?}: {e}"))?;
    }
    tapped
}

/// Whether a modifier key (Shift, Control, Option or Alt, Command or the
/// Windows key, and Fn on macOS) is held now; `false` where the system
/// can't say (Wayland).
pub fn modifiers_held() -> bool {
    platform::modifiers_held()
}

/// The place a text goes into, for `own_keys` to compare after a wait
/// (`FrontWindow::still`): macOS the frontmost application's process and,
/// inside it, the window with the keyboard focus, its `AXFocusedWindow`
/// asked within 100 ms (a list of suggestions, a completion list, a tooltip
/// or a palette doesn't take that focus; a dialog or another window of the
/// application does); Windows the foreground window's handle, Linux on X11
/// `_NET_ACTIVE_WINDOW`. `None` where the system doesn't say: Wayland, no
/// window in front.
pub fn front_window() -> Option<FrontWindow> {
    platform::front_window()
}

#[cfg(target_os = "macos")]
mod platform {
    use danywhere_core::own_keys::{FocusedWindow, FrontWindow};
    use objc2_app_kit::NSWorkspace;

    pub fn modifiers_held() -> bool {
        crate::selected_text::modifier_keys_held()
    }

    pub fn front_window() -> Option<FrontWindow> {
        let pid = NSWorkspace::sharedWorkspace()
            .frontmostApplication()?
            .processIdentifier();
        Some(FrontWindow {
            front: pid.to_string(),
            focused: crate::selected_text::FocusedAxWindow::of(pid).map(FocusedWindow::new),
        })
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
    };

    pub fn modifiers_held() -> bool {
        [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN]
            .iter()
            // SAFETY: a plain query of a key's state; the high bit says it
            // is down now.
            .any(|key| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
    }

    pub fn front_window() -> Option<danywhere_core::own_keys::FrontWindow> {
        use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
        // SAFETY: no arguments; a null handle when no window is in front.
        let window = unsafe { GetForegroundWindow() };
        (!window.is_invalid()).then(|| {
            danywhere_core::own_keys::FrontWindow::named(format!("{:#x}", window.0 as usize))
        })
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{AtomEnum, ConnectionExt};
    use x11rb::rust_connection::RustConnection;

    pub fn front_window() -> Option<danywhere_core::own_keys::FrontWindow> {
        if crate::utils::is_wayland() {
            // XWayland's active window says nothing of a Wayland window.
            return None;
        }
        let (conn, screen) = RustConnection::connect(None).ok()?;
        let root = conn.setup().roots.get(screen)?.root;
        let atom = conn
            .intern_atom(true, b"_NET_ACTIVE_WINDOW")
            .ok()?
            .reply()
            .ok()?
            .atom;
        let reply = conn
            .get_property(false, root, atom, AtomEnum::WINDOW, 0, 1)
            .ok()?
            .reply()
            .ok()?;
        let window = reply.value32()?.next()?;
        (window != 0).then(|| danywhere_core::own_keys::FrontWindow::named(format!("{window:#x}")))
    }

    pub fn modifiers_held() -> bool {
        if crate::utils::is_wayland() {
            // No client may read the keyboard's state there.
            return false;
        }
        held_on_x11().unwrap_or(false)
    }

    /// The keys down now (`QueryKeymap`) against the key codes of Shift,
    /// Control and Mod1 to Mod5 (`GetModifierMapping`); not Lock.
    fn held_on_x11() -> Option<bool> {
        let (conn, _) = RustConnection::connect(None).ok()?;
        let keymap = conn.query_keymap().ok()?.reply().ok()?.keys;
        let mapping = conn.get_modifier_mapping().ok()?.reply().ok()?;
        let per_modifier = usize::from(mapping.keycodes_per_modifier());
        if per_modifier == 0 {
            return Some(false);
        }
        let lock = 1;
        Some(
            mapping
                .keycodes
                .chunks(per_modifier)
                .enumerate()
                .filter(|(modifier, _)| *modifier != lock)
                .flat_map(|(_, codes)| codes.iter().copied())
                .filter(|&code| code != 0)
                .any(|code| keymap[usize::from(code / 8)] & (1 << (code % 8)) != 0),
        )
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
mod platform {
    pub fn modifiers_held() -> bool {
        false
    }

    pub fn front_window() -> Option<danywhere_core::own_keys::FrontWindow> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_marked_settings_carry_the_mark() {
        let settings = marked_settings();
        assert_eq!(settings.windows_dw_extra_info, Some(0x484B_5454));
        assert_eq!(settings.event_source_user_data, Some(0x484B_5454));
        assert!(!settings.open_prompt_to_get_permissions);
    }

    /// The pinned fork's source, as Cargo checked it out: the revision
    /// Cargo.lock names, in Cargo's git checkouts.
    fn pinned_handy_keys() -> std::path::PathBuf {
        let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let lock = std::fs::read_to_string(workspace.join("Cargo.lock")).expect("Cargo.lock");
        let source = lock
            .split("[[package]]")
            .find(|package| package.contains("name = \"handy-keys\""))
            .and_then(|package| package.lines().find(|line| line.starts_with("source = ")))
            .expect("handy-keys in Cargo.lock");
        let commit = source
            .trim_end_matches('"')
            .rsplit('#')
            .next()
            .expect("a pinned commit");
        let cargo_home = std::env::var_os("CARGO_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(|home| std::path::PathBuf::from(home).join(".cargo"))
            })
            .expect("Cargo's home");
        let checkouts = cargo_home.join("git").join("checkouts");
        std::fs::read_dir(&checkouts)
            .expect("Cargo's git checkouts")
            .flatten()
            .filter(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("handy-keys-")
            })
            .map(|entry| entry.path().join(&commit[..7]))
            .find(|path| path.is_dir())
            .unwrap_or_else(|| panic!("no checkout of handy-keys {commit} in {checkouts:?}"))
    }

    /// The value of `const <name>: <type> = <value>;` in `file`.
    fn constant(file: &std::path::Path, name: &str) -> u64 {
        let source = std::fs::read_to_string(file).expect("the listener's source");
        let line = source
            .lines()
            .find(|line| line.trim_start().starts_with(&format!("const {name}:")))
            .unwrap_or_else(|| panic!("no {name} in {file:?}"));
        let value = line
            .split('=')
            .nth(1)
            .expect("a value")
            .trim()
            .trim_end_matches(';')
            .replace('_', "");
        let hex = value.strip_prefix("0x").expect("a hexadecimal value");
        u64::from_str_radix(hex, 16).expect("a number")
    }

    #[test]
    fn the_mark_is_the_pinned_handy_keys_replay_marker() {
        let fork = pinned_handy_keys();
        let platform = fork.join("src").join("platform");
        assert_eq!(
            constant(&platform.join("macos").join("listener.rs"), "REPLAY_MARKER"),
            u64::from(HANDY_KEYS_PASS_MARK),
            "macOS's event tap"
        );
        assert_eq!(
            constant(
                &platform.join("windows").join("listener.rs"),
                "REPLAY_EXTRA_INFO"
            ),
            u64::from(HANDY_KEYS_PASS_MARK),
            "Windows' keyboard hook"
        );
    }

    #[test]
    fn the_reach_follows_the_stored_keyboard_implementation() {
        use crate::platform_host::testing::FakeHost;
        use danywhere_core::append_text::KeyPlatform;
        use danywhere_core::own_keys::Reach;
        use danywhere_core::settings::{get_default_settings, KeyboardImplementation};
        for implementation in [
            KeyboardImplementation::HandyKeys,
            KeyboardImplementation::Tauri,
            KeyboardImplementation::None,
        ] {
            let mut settings = get_default_settings();
            settings.keyboard_implementation = implementation;
            let host = FakeHost::with_settings(&settings);
            assert_eq!(
                host.own_key_reach(),
                Reach::of(implementation, KeyPlatform::current())
                    .with_carbon_hot_keys(crate::secure_input::is_enabled_now()),
                "{implementation:?}"
            );
        }
    }
}
