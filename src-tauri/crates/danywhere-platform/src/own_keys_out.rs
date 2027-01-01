//! DanyWhere: the keys DanyWhere sends itself after a dictation's text, as
//! they leave through Enigo, and on Linux through the paste keys' tools
//! first: the core's [`KeySender`]
//! (`danywhere_core::own_keys`, which decides how each key goes out).
//!
//! - The mark: handy-keys lets an event pass unjudged that carries the
//!   value [`HANDY_KEYS_PASS_MARK`], in `EventSourceUserData` on macOS and
//!   in `dwExtraInfo` on Windows. A marked key goes out through an Enigo of
//!   its own that sets it, so the paste chord and typed text keep Enigo's
//!   usual mark. Linux has no mark.
//! - The place a text went into ([`front_window`], asked through
//!   `PlatformHost::front_window`), taken by the caller right before the
//!   text goes in and compared before a key after a wait or a pause of the
//!   text's way (`own_keys::Place`),
//!   so such a key goes only where the text went: macOS the application in
//!   front with its window that has the keyboard focus (`AXFocusedWindow`,
//!   compared with `CFEqual`; the application alone where it doesn't
//!   answer in time), Windows the foreground window's handle, X11
//!   `_NET_ACTIVE_WINDOW`; Wayland doesn't say.
//! - The way each key takes past the shortcuts is asked of the host for
//!   each key, once it waited for the modifier keys
//!   (`PlatformHost::own_key_reach`), with the ways it may leave by
//!   ([`own_key_ways`]): Enigo on macOS and Windows; on Linux the paste
//!   keys' ways, the tools wtype, dotool, ydotool and xdotool as the
//!   desktop has them and Enigo last (`clipboard::linux_tools::key_ways`),
//!   each handing over to the next where it fails.
//! - The modifier keys held now ([`modifiers_held`]): macOS asks the HID
//!   system's state key by key, Windows `GetAsyncKeyState`, X11 the
//!   keyboard's map against its modifier mapping; Wayland can't be asked
//!   and counts as none held. macOS doesn't wait for them at all
//!   ([`HELD_MODIFIERS_JOIN`]): Enigo sets each event's flags itself.
//! - [`send`] sends from a worker thread, each press on the main thread as
//!   every Enigo call; the shortcuts step aside there through the app
//!   ([`PlatformHost::step_aside`]). [`send_on_main_thread`] is for a paste
//!   that runs there with Enigo in hand: nothing steps aside and nothing
//!   waits for the person, since a shortcut's registration may itself wait
//!   for the main thread; a key no shortcut lies on goes out all the same
//!   ([`PlatformHost::shortcuts_on_key`]).

use std::time::Duration;

use danywhere_core::append_text::AppendKey;
use danywhere_core::key_combo::{
    key_codes::{pressed_for, Code},
    keys_here::KeysHere,
    Hotkey,
};
use danywhere_core::own_keys::{
    After, FrontWindow, KeySender, KeyWay, OwnKeys, Pace, Place, Reach, ShortcutsOnKey, StayPut,
    Unsent, Why,
};
use enigo::{Direction, Enigo, InputError, Key, Keyboard, Settings};

use crate::clipboard::PasteCaller;
use crate::platform_host::{Host, PlatformHost};

/// The value handy-keys' event tap (macOS) and keyboard hook (Windows) let
/// pass without judging the event ("HKTT", `REPLAY_MARKER` and
/// `REPLAY_EXTRA_INFO` in `src/platform/macos/listener.rs` and
/// `src/platform/windows/listener.rs` of the pinned fork): on macOS also the
/// mark of what it sends on for a tapped tap-through key; on Windows the
/// mark of the caller's own keys alone, whose modifiers its sluice never
/// takes for the person's (it marks what it sends itself otherwise). The
/// library doesn't export it; a test reads it from the pinned fork's
/// source.
pub const HANDY_KEYS_PASS_MARK: u32 = 0x484B_5454;

/// How a dictation's text went in, as far as the keys after it go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextWay {
    /// By the clipboard, a tool or Enigo, which the keys can follow.
    #[default]
    Other,
    /// Typed by kwtype, through KWin's fake input: it reaches a Wayland
    /// window, which Enigo's XTest doesn't, and it sends no key itself.
    Kwtype,
}

/// The ways the keys after a text that went in by `text` may take, of
/// `ways`: after kwtype not Enigo, which under Wayland reaches XWayland's
/// windows only and would be told as sent where the text went into a
/// Wayland window; unless an XWayland window is in front
/// (`x11_window_in_front`), which Enigo's XTest reaches as before. With no
/// tool left the key isn't sent, and the notice says so (`KeyNotSent`).
pub(crate) fn ways_after(
    ways: Vec<KeyWay>,
    text: TextWay,
    x11_window_in_front: bool,
) -> Vec<KeyWay> {
    match text {
        TextWay::Other => ways,
        TextWay::Kwtype if x11_window_in_front => ways,
        TextWay::Kwtype => {
            let tools: Vec<KeyWay> = ways
                .into_iter()
                .filter(|way| *way != KeyWay::Enigo)
                .collect();
            if tools.is_empty() {
                log::warn!(
                    "kwtype typed the text and sends no key, and Enigo's XTest doesn't reach a \
                     Wayland window: no way is left for the keys after it"
                );
            }
            tools
        }
    }
}

/// Whether an X11 window is in front (Linux; elsewhere there is none).
fn x11_window_in_front() -> bool {
    #[cfg(target_os = "linux")]
    {
        platform::x11_window_in_front()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Sends `keys` after a dictation's text that went in by `text`
/// ([`ways_after`]), as `host`'s reach lets them pass the shortcuts
/// (`own_keys`), only into `place`, the window [`PlatformHost::front_window`]
/// named right before the text went in, and tells `host` what came of it;
/// `caller` may cancel them while they wait for a key of the person's. Call
/// from a worker thread, never the main thread.
pub fn send(
    host: &Host,
    keys: &[AppendKey],
    place: Place,
    text: TextWay,
    caller: &dyn PasteCaller,
) -> Result<(), Unsent> {
    let own = host.own_keys().unwrap_or_default();
    let x11_in_front = text == TextWay::Kwtype && x11_window_in_front();
    let mut sender = WorkerKeys {
        host,
        caller,
        mark: None,
        ways: ways_after(host.key_ways(), text, x11_in_front),
    };
    let mut aside = host.step_aside();
    let sent = own.send(keys, place, &mut sender, aside.as_mut(), Pace::WORKER);
    host.own_keys_sent(&sent);
    sent
}

/// [`send`] from the main thread with `enigo` in hand (the receipt
/// sequenced paste): nothing steps aside and nothing waits for the person.
/// A key a shortcut lies on now, or of which the app can't tell that
/// without waiting (`PlatformHost::shortcuts_on_key`), isn't sent; nor is
/// one that meets a modifier held where held modifiers join a key.
pub fn send_on_main_thread(
    enigo: &mut Enigo,
    host: &dyn PlatformHost,
    keys: &[AppendKey],
    place: Place,
) -> Result<(), Unsent> {
    let own: OwnKeys = host.own_keys().unwrap_or_default();
    own.go_after(After::Text);
    let mut sender = MainKeys { host, plain: enigo };
    let mut aside = main_thread_aside(host);
    let sent = own.send(keys, place, &mut sender, &mut aside, Pace::MAIN_THREAD);
    host.own_keys_sent(&sent);
    sent
}

/// The shortcuts as a key from the main thread meets them: none can step
/// aside there, since a registration may itself wait for the main thread.
fn main_thread_aside(host: &dyn PlatformHost) -> StayPut<OnKey<'_>> {
    StayPut {
        why: "the shortcuts can't step aside from the main thread",
        shortcuts: OnKey(host),
    }
}

/// Asks the app whether a shortcut lies on a key.
struct OnKey<'a>(&'a dyn PlatformHost);

impl ShortcutsOnKey for OnKey<'_> {
    fn on_key(&mut self, key: AppendKey) -> Option<bool> {
        self.0.shortcuts_on_key(key)
    }
}

/// Tells `host` that `keys` after a paste weren't sent, for `why`: where it
/// never got as far as [`send`] or [`send_on_main_thread`].
pub fn not_sent(host: &dyn PlatformHost, keys: &[AppendKey], why: Why) {
    if let Some(own) = host.own_keys() {
        own.go_after(After::Text);
    }
    host.own_keys_sent(&Err(Unsent {
        keys: keys.to_vec(),
        why,
    }));
}

/// The ways DanyWhere's own keys may leave by now, in their order: on
/// Linux the paste keys' ([`ways_on`]), elsewhere Enigo.
pub(crate) fn own_key_ways() -> Vec<KeyWay> {
    #[cfg(target_os = "linux")]
    {
        ways_on(
            crate::clipboard::linux_tools::Desktop::now(),
            crate::tool_lookup::is_installed,
        )
    }
    #[cfg(not(target_os = "linux"))]
    {
        vec![KeyWay::Enigo]
    }
}

/// The ways DanyWhere's own keys take on `desktop` with the tools
/// `installed` names: the paste keys' list.
#[cfg(target_os = "linux")]
fn ways_on(
    desktop: crate::clipboard::linux_tools::Desktop,
    installed: impl Fn(&str) -> bool,
) -> Vec<KeyWay> {
    crate::clipboard::linux_tools::key_ways(desktop, installed)
}

/// Presses `key` through the first of `ways` that takes it: a tool through
/// `tool` with the key as that tool writes it, Enigo through `enigo`; a way
/// that fails hands over to the next. Every way's error where none took it.
#[cfg(target_os = "linux")]
fn press_through(
    ways: &[KeyWay],
    key: AppendKey,
    mut tool: impl FnMut(
        KeyWay,
        crate::clipboard::linux_tools::Chord,
    ) -> Result<(), crate::clipboard::linux_tools::WayFailure>,
    mut enigo: impl FnMut(AppendKey) -> Result<(), String>,
) -> Result<(), String> {
    // The tools send the named keys alone.
    let Some(chord) = crate::clipboard::linux_tools::Chord::of(key) else {
        return enigo(key);
    };
    crate::clipboard::linux_tools::send_through(ways, |way| match way {
        KeyWay::Enigo => enigo(key).map_err(Into::into),
        tool_way => tool(tool_way, chord),
    })
    .map(|_| ())
}

/// Runs `send`, which presses DanyWhere's `key` by one way: where the
/// shortcuts hear that way's modifiers alone (`heard`: dotool and ydotool
/// under handy-keys), they count as DanyWhere's in `own` while it runs
/// (`OwnKeys::key_modifiers_going`); wtype's, xdotool's and Enigo's keys
/// note nothing.
#[cfg(target_os = "linux")]
fn noted_key<T>(own: Option<&OwnKeys>, heard: bool, key: AppendKey, send: impl FnOnce() -> T) -> T {
    let out = own
        .filter(|_| heard)
        .map(|own| own.key_modifiers_going(key));
    let sent = send();
    if let Some(out) = out {
        out.went_out(std::time::Instant::now());
    }
    sent
}

/// The keys from a worker thread: each press on the main thread.
struct WorkerKeys<'a> {
    host: &'a Host,
    /// Whose keys they are.
    caller: &'a dyn PasteCaller,
    /// Whether an Enigo with the mark can be made, once asked.
    mark: Option<bool>,
    /// The ways a key may leave by (`PlatformHost::key_ways`).
    ways: Vec<KeyWay>,
}

impl KeySender for WorkerKeys<'_> {
    fn reach(&mut self) -> Reach {
        self.host.own_key_reach(&self.ways)
    }

    fn keys_here(&mut self) -> KeysHere {
        self.host.keys_here()
    }

    fn modifiers_heard(&mut self) -> bool {
        self.host.own_modifiers_heard(&self.ways)
    }

    fn front_window(&mut self) -> Option<FrontWindow> {
        self.host.front_window()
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
        #[cfg(target_os = "linux")]
        {
            // No mark on Linux (`MARKS`).
            let _ = marked;
            let host = self.host;
            let here = host.keys_here();
            let own = host.own_keys();
            press_through(
                &self.ways,
                key,
                |way, chord| {
                    noted_key(own.as_ref(), host.own_modifiers_heard(&[way]), key, || {
                        crate::clipboard::linux_tools::send_chord_via(way, chord, false)
                    })
                },
                |key| {
                    let here = here.clone();
                    crate::clipboard::with_enigo(host, move |plain| press(plain, key, &here))
                        .map_err(|error| error.message)
                },
            )
        }
        #[cfg(not(target_os = "linux"))]
        {
            let here = self.host.keys_here();
            crate::clipboard::with_enigo(self.host, move |plain| {
                if marked {
                    let mut enigo = Enigo::new(&marked_settings())
                        .map_err(|e| format!("No Enigo with the mark: {e}"))?;
                    press(&mut enigo, key, &here)
                } else {
                    press(plain, key, &here)
                }
            })
            .map_err(|error| error.message)
        }
    }

    fn modifiers_held(&mut self) -> bool {
        modifiers_held()
    }

    fn held_modifiers_join(&mut self) -> bool {
        HELD_MODIFIERS_JOIN
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }

    fn wait_while(&mut self, held: &mut dyn FnMut() -> bool) -> Result<(), Why> {
        crate::clipboard::until_up(self.host, self.caller, held)
    }
}

/// The keys on the main thread, with Enigo in hand.
struct MainKeys<'a> {
    host: &'a dyn PlatformHost,
    plain: &'a mut Enigo,
}

impl KeySender for MainKeys<'_> {
    /// Only Enigo, the one in hand: the main thread sends only for the
    /// receipt-sequenced paste of macOS and Windows.
    fn reach(&mut self) -> Reach {
        self.host.own_key_reach(&[KeyWay::Enigo])
    }

    fn keys_here(&mut self) -> KeysHere {
        self.host.keys_here()
    }

    fn front_window(&mut self) -> Option<FrontWindow> {
        self.host.front_window()
    }

    fn can_mark(&mut self) -> bool {
        MARKS && Enigo::new(&marked_settings()).is_ok()
    }

    fn press(&mut self, key: AppendKey, marked: bool) -> Result<(), String> {
        let here = self.host.keys_here();
        if marked {
            let mut enigo = Enigo::new(&marked_settings())
                .map_err(|e| format!("No Enigo with the mark: {e}"))?;
            press(&mut enigo, key, &here)
        } else {
            press(self.plain, key, &here)
        }
    }

    fn modifiers_held(&mut self) -> bool {
        modifiers_held()
    }

    fn held_modifiers_join(&mut self) -> bool {
        HELD_MODIFIERS_JOIN
    }

    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}

/// Whether a modifier key the person holds joins a key Enigo sends now
/// (`KeySender::held_modifiers_join`). Not on macOS: Enigo sets every
/// keyboard event's flags itself, to the modifiers it pressed and no
/// others, so a Return it sends while the person holds Control for the next
/// dictation arrives as Return (a test reads it from the pinned Enigo's
/// source). Windows' `SendInput` and X11's XTest go into the keyboard's
/// state as it is: an Enter sent while Control is held arrives as
/// Control+Enter. Letting the modifier go and pressing it again around the
/// key isn't done there: a release of the person's in that moment would be
/// lost and the press put back would keep the modifier down after they let
/// go, and the release sent would reach a shortcut that listens for it.
/// Wayland can't be asked whether one is held (`modifiers_held`).
const HELD_MODIFIERS_JOIN: bool = !cfg!(target_os = "macos");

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

/// That Enigo failed to do `what`, for the log: which kind of failure, never
/// the key, which two of its errors name.
fn refused(what: &str, error: &InputError) -> String {
    let why = match error {
        InputError::Mapping(_) => "the keyboard's layout takes no key for it".to_string(),
        InputError::Unmapping(_) => "a key put into the keyboard's layout stays there".to_string(),
        other => other.to_string(),
    };
    format!("Failed to {what}: {why}")
}

/// Presses and releases `key` with its modifier around it, on the keyboard
/// `here`.
fn press(enigo: &mut Enigo, key: AppendKey, here: &KeysHere) -> Result<(), String> {
    let (modifier, key) = match key {
        AppendKey::Enter => (None, Key::Return),
        AppendKey::Tab => (None, Key::Tab),
        AppendKey::ShiftEnter => (Some(Key::Shift), Key::Return),
        AppendKey::CtrlEnter => (Some(Key::Control), Key::Return),
        AppendKey::CmdEnter => (Some(Key::Meta), Key::Return),
        AppendKey::Other(keys) => return press_codes(enigo, &keys, here),
    };
    if let Some(modifier) = modifier {
        enigo
            .key(modifier, Direction::Press)
            .map_err(|e| refused("press a modifier key", &e))?;
    }
    let tapped = enigo
        .key(key, Direction::Press)
        .map_err(|e| refused("press a key", &e))
        .and_then(|()| {
            enigo
                .key(key, Direction::Release)
                .map_err(|e| refused("release a key", &e))
        });
    if let Some(modifier) = modifier {
        enigo
            .key(modifier, Direction::Release)
            .map_err(|e| refused("release a modifier key", &e))?;
    }
    tapped
}

/// Presses and releases `keys` by its codes on the keyboard `here`, its
/// modifiers around the key. What went down goes up again, also where a later one fails.
fn press_codes(enigo: &mut Enigo, keys: &Hotkey, here: &KeysHere) -> Result<(), String> {
    let codes = pressed_for(keys, here).ok_or("this system has no such key")?;
    let mut send = |code: &Code, direction| {
        match *code {
            Code::Virtual(key) => enigo.key(Key::Other(u32::from(key)), direction),
            Code::Place(place) => enigo.raw(place, direction),
        }
        .map_err(|e| {
            let what = match direction {
                Direction::Press => "press a key",
                Direction::Release => "release a key",
                Direction::Click => "press and release a key",
            };
            refused(what, &e)
        })
    };
    let mut down = 0;
    let mut sent = Ok(());
    while sent.is_ok() && down < codes.len() {
        sent = send(&codes[down], Direction::Press);
        down += usize::from(sent.is_ok());
    }
    for code in codes[..down].iter().rev() {
        sent = sent.and(send(code, Direction::Release));
    }
    sent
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
        let window = active_window()?;
        (window != 0).then(|| danywhere_core::own_keys::FrontWindow::named(format!("{window:#x}")))
    }

    /// Whether an X11 window is in front, under Wayland an XWayland one:
    /// KWin names the X11 window in front as XWayland's
    /// `_NET_ACTIVE_WINDOW` and sets it to none while a Wayland window is.
    /// `false` where that can't be asked.
    pub fn x11_window_in_front() -> bool {
        active_window().is_some_and(|window| window != 0)
    }

    /// The X server's `_NET_ACTIVE_WINDOW`.
    fn active_window() -> Option<u32> {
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
        let window = reply.value32()?.next();
        window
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
pub(crate) mod tests {
    use super::*;

    /// Enigo names the key in two of its errors under X11 (`keymap.rs`).
    #[test]
    fn a_key_enigo_refused_is_said_without_the_key() {
        let mapping = InputError::Mapping("XK_F9".to_string());
        let unmapping = InputError::Unmapping("XK_F9".to_string());
        let simulate = InputError::Simulate("no permission");
        for (error, says) in [
            (mapping, "takes no key"),
            (unmapping, "stays there"),
            (simulate, "no permission"),
        ] {
            let line = refused("press a key", &error);
            assert!(line.starts_with("Failed to press a key: "), "{line}");
            assert!(line.contains(says) && !line.contains("F9"), "{line}");
        }
    }

    #[test]
    fn the_marked_settings_carry_the_mark() {
        let settings = marked_settings();
        assert_eq!(settings.windows_dw_extra_info, Some(0x484B_5454));
        assert_eq!(settings.event_source_user_data, Some(0x484B_5454));
        assert!(!settings.open_prompt_to_get_permissions);
    }

    /// The pinned fork's source, as Cargo checked it out: the revision
    /// Cargo.lock names, in Cargo's git checkouts.
    pub(crate) fn pinned_handy_keys() -> std::path::PathBuf {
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

    /// The codes DanyWhere presses a key by are those handy-keys reads it
    /// from, on every system: what was pressed is what goes out.
    #[test]
    fn a_pressed_key_goes_out_by_the_code_handy_keys_reads_it_from() {
        use danywhere_core::key_combo::key_codes::{codes_of, KEYS_WITH_CODES};
        let platform = pinned_handy_keys().join("src/platform");
        let read =
            |file: &str| std::fs::read_to_string(platform.join(file)).expect("handy-keys' codes");
        let (macos, windows) = (read("macos/keycode.rs"), read("windows/keycode.rs"));
        let linux = read("linux/keycode.rs");
        let named = |source: &str, name: &str| -> u16 {
            let from = source
                .split(&format!("pub const {name}: "))
                .nth(1)
                .unwrap_or_else(|| panic!("handy-keys' {name}"));
            let value = from.split(['=', ';']).nth(1).expect("a value").trim();
            u16::from_str_radix(value.trim_start_matches("0x"), 16).expect("a code")
        };
        // The pattern before `=> Some(Key::<key>)`, wherever it stands.
        let patterns = |source: &str, key: danywhere_core::key_combo::Key| -> Vec<String> {
            let arrow = format!("=> Some(Key::{key:?})");
            source
                .lines()
                .filter_map(|line| line.split_once(&arrow))
                .map(|(pattern, _)| pattern.trim().to_string())
                .collect()
        };
        for key in KEYS_WITH_CODES {
            let codes = codes_of(*key).expect("its codes");
            let on_macos: Vec<u16> = patterns(&macos, *key)
                .iter()
                .map(|pattern| named(&macos, pattern.trim_start_matches("keycodes::")))
                .collect();
            assert_eq!(codes.macos, on_macos.first().copied(), "{key:?} on macOS");
            let on_windows = patterns(&windows, *key);
            match codes.windows {
                Some(Code::Place(place)) => {
                    let pattern = on_windows.iter().find(|one| one.starts_with("sc::"));
                    let pattern = pattern.unwrap_or_else(|| panic!("{key:?} by its place"));
                    assert_eq!(place, named(&windows, &pattern[4..]), "{key:?}");
                }
                Some(Code::Virtual(code)) => assert!(
                    on_windows.iter().any(|pattern| {
                        let name = pattern.split(' ').next().unwrap_or_default();
                        match name.strip_prefix("vk::") {
                            Some(name) => named(&windows, name) == code,
                            None => {
                                u16::from_str_radix(name.trim_start_matches("0x"), 16) == Ok(code)
                            }
                        }
                    }),
                    "{key:?} on Windows: {on_windows:?}"
                ),
                None => assert!(on_windows.is_empty(), "{key:?} on Windows"),
            }
            assert_eq!(
                codes.linux.is_some(),
                !patterns(&linux, *key).is_empty(),
                "{key:?} on Linux"
            );
        }
    }

    /// Escape waits with the other keys typed while a dictation's text is on
    /// its way: handy-keys has no key that lets out what it holds whenever it is
    /// pressed, on no system. DanyWhere's own Escape is its cancel shortcut,
    /// which is registered and never gets there.
    #[test]
    fn handy_keys_lets_nothing_out_for_a_key_by_its_name() {
        let platform = pinned_handy_keys().join("src/platform");
        let files = ["macos/listener.rs", "windows/sluice.rs", "linux/sluice.rs"];
        let has_one = files.into_iter().filter(|file| {
            let source = std::fs::read_to_string(platform.join(file)).expect("its listener");
            source.contains("KeyKind::Release")
        });
        assert_eq!(has_one.collect::<Vec<_>>(), Vec::<&str>::new());
    }

    /// The value of `const <name>: <type> = <value>;` in `file`, with or
    /// without a visibility before it (`pub(super) const …`).
    fn constant(file: &std::path::Path, name: &str) -> u64 {
        let source = std::fs::read_to_string(file).expect("the listener's source");
        let line = source
            .lines()
            .find(|line| {
                let line = line.trim_start();
                let line = ["pub(super) ", "pub(crate) ", "pub "]
                    .iter()
                    .find_map(|visibility| line.strip_prefix(visibility))
                    .unwrap_or(line);
                line.starts_with(&format!("const {name}:"))
            })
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

    /// Windows' sluice lets an injected key pass only with its mark, and
    /// takes Enigo's own as DanyWhere's (`ENIGO_MARK` in the fork's
    /// windows/sluice.rs, 100): the paste's keys (`input.rs`, Enigo's
    /// default settings) carry it, and another program's injected keys,
    /// which carry none of ours, are held as typed keys.
    #[test]
    fn the_pastes_keys_carry_the_mark_the_sluice_lets_through() {
        assert_eq!(enigo::EVENT_MARKER, 100, "the fork's ENIGO_MARK");
        let settings = Settings::default();
        assert_eq!(
            settings.windows_dw_extra_info, None,
            "Enigo's default marks with EVENT_MARKER"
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
                host.own_key_reach(&[KeyWay::Enigo]),
                Reach::of(implementation, KeyPlatform::current())
                    .with_carbon_hot_keys(crate::secure_input::is_enabled_now()),
                "{implementation:?}"
            );
        }
    }

    /// The pinned Enigo's source for macOS, as Cargo unpacked it: the
    /// version Cargo.lock names, in Cargo's registry.
    fn pinned_enigo_on_macos() -> String {
        let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let lock = std::fs::read_to_string(workspace.join("Cargo.lock")).expect("Cargo.lock");
        let version = lock
            .split("[[package]]")
            .find(|package| package.contains("name = \"enigo\""))
            .and_then(|package| package.lines().find(|line| line.starts_with("version = ")))
            .map(|line| {
                line.trim_start_matches("version = ")
                    .trim_matches('"')
                    .to_string()
            })
            .expect("enigo in Cargo.lock");
        let cargo_home = std::env::var_os("CARGO_HOME")
            .map(std::path::PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME")
                    .or_else(|| std::env::var_os("USERPROFILE"))
                    .map(|home| std::path::PathBuf::from(home).join(".cargo"))
            })
            .expect("Cargo's home");
        let registry = cargo_home.join("registry").join("src");
        let file = std::fs::read_dir(&registry)
            .expect("Cargo's registry")
            .flatten()
            .map(|index| {
                index
                    .path()
                    .join(format!("enigo-{version}"))
                    .join("src")
                    .join("macos")
                    .join("macos_impl.rs")
            })
            .find(|path| path.is_file())
            .unwrap_or_else(|| panic!("no enigo {version} in {registry:?}"));
        std::fs::read_to_string(file).expect("Enigo's source for macOS")
    }

    /// Why no key waits for the modifiers on macOS: every keyboard event
    /// the pinned Enigo posts gets its flags from Enigo's own state, which
    /// starts without a modifier and changes only with the modifier keys
    /// Enigo itself presses and releases. A Control the person holds is in
    /// the keyboard's state, never in those flags.
    #[test]
    fn the_pinned_enigo_sets_each_keyboard_events_flags_on_macos() {
        assert_eq!(HELD_MODIFIERS_JOIN, !cfg!(target_os = "macos"));
        let source = pinned_enigo_on_macos();
        let flags_of = |code: &str| -> Vec<String> {
            code.split("CGEvent::new_keyboard_event(")
                .skip(1)
                .map(|after| {
                    let event = &after[..after.find(".post(").expect("each event is posted")];
                    let set = event.find("event.set_flags(").unwrap_or_else(|| {
                        panic!("a keyboard event posted with the flags it was made with: {event}")
                    });
                    event[set..event[set..].find(';').map_or(event.len(), |end| set + end)]
                        .to_string()
                })
                .collect()
        };
        // Every keyboard event: text with none, keys with Enigo's own.
        for set in flags_of(&source) {
            assert!(
                set == "event.set_flags(self.event_flags)"
                    || set == "event.set_flags(CGEventFlags::CGEventFlagNull)",
                "{set}"
            );
        }
        // A key such as Return goes through `raw`, which posts its press and
        // its release with Enigo's own flags.
        assert!(
            source.contains("self.raw(keycode, direction)?;"),
            "key → raw"
        );
        let raw = &source[source.find("fn raw(").expect("fn raw")..];
        let raw = &raw[..raw.find("\n    }\n").expect("its end")];
        assert_eq!(
            flags_of(raw),
            ["event.set_flags(self.event_flags)"; 2],
            "the press and the release"
        );
        assert!(
            source.contains("let mut event_flags = CGEventFlags::CGEventFlagNonCoalesced;"),
            "Enigo's flags start without a modifier"
        );
        let changes: Vec<&str> = source
            .lines()
            .filter(|line| line.contains("self.event_flags") && !line.contains("set_flags("))
            .map(str::trim)
            .collect();
        assert_eq!(
            changes,
            ["flag_fn(&mut self.event_flags, event_flag);"],
            "only the modifier keys Enigo presses change them (add_event_flag)"
        );
    }

    /// The event itself: a keyboard event made from the session's combined
    /// state, as Enigo makes it, carries exactly the flags set on it, the
    /// ones of a modifier held then gone (`CGEventSetFlags` replaces them).
    #[cfg(target_os = "macos")]
    #[test]
    fn on_macos_a_keyboard_events_flags_are_the_ones_set_on_it() {
        use std::ffi::c_void;
        #[link(name = "CoreGraphics", kind = "framework")]
        extern "C" {
            fn CGEventSourceCreate(state: i32) -> *const c_void;
            fn CGEventCreateKeyboardEvent(
                source: *const c_void,
                key: u16,
                down: bool,
            ) -> *const c_void;
            fn CGEventSetFlags(event: *const c_void, flags: u64);
            fn CGEventGetFlags(event: *const c_void) -> u64;
        }
        #[link(name = "CoreFoundation", kind = "framework")]
        extern "C" {
            fn CFRelease(object: *const c_void);
        }
        const COMBINED_SESSION_STATE: i32 = 0;
        const RETURN: u16 = 0x24;
        const SHIFT: u64 = 0x0002_0000;
        const CONTROL: u64 = 0x0004_0000;
        const ALTERNATE: u64 = 0x0008_0000;
        const COMMAND: u64 = 0x0010_0000;
        // Enigo's flags with no modifier pressed (`Enigo::new`).
        const ENIGOS: u64 = 0x0000_0100 | 0x2000_0000;
        // SAFETY: Core Graphics' C API with the objects it made; each is
        // released once. A null source (no window server) is allowed.
        unsafe {
            let source = CGEventSourceCreate(COMBINED_SESSION_STATE);
            let event = CGEventCreateKeyboardEvent(source, RETURN, true);
            assert!(!event.is_null(), "a keyboard event");
            CGEventSetFlags(event, ENIGOS | CONTROL);
            CGEventSetFlags(event, ENIGOS);
            let flags = CGEventGetFlags(event);
            CFRelease(event);
            if !source.is_null() {
                CFRelease(source);
            }
            assert_eq!(flags, ENIGOS);
            assert_eq!(flags & (SHIFT | CONTROL | ALTERNATE | COMMAND), 0);
        }
    }

    /// A key's Ctrl counts as DanyWhere's only while a way the shortcuts
    /// hear presses it (dotool, ydotool), never while wtype does; the
    /// shortcut on the key itself is left to the key's own entry in the
    /// ledger (`OwnKeys::sending`), which this note doesn't make.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_keys_modifiers_are_noted_only_by_a_way_the_shortcuts_hear() {
        use danywhere_core::own_keys::{Edge, HeldKeys, Keyboards};
        use std::time::Instant;
        struct Nothing;
        impl Keyboards for Nothing {
            fn held(&self) -> Option<HeldKeys> {
                Some(HeldKeys::default())
            }
        }
        for (heard, ours) in [(true, true), (false, false)] {
            let own = OwnKeys::new();
            own.read_keyboards_with(std::sync::Arc::new(Nothing));
            let during = noted_key(Some(&own), heard, AppendKey::CtrlEnter, || {
                (
                    own.is_own("ctrl", Edge::Down, Instant::now()),
                    own.is_own("ctrl+enter", Edge::Down, Instant::now()),
                )
            });
            assert_eq!(during, (ours, false), "heard {heard}");
        }
    }

    #[test]
    fn from_the_main_thread_a_key_goes_only_where_the_app_says_no_shortcut_lies() {
        use crate::platform_host::testing::FakeHost;
        use danywhere_core::own_keys::StepAside;
        use danywhere_core::settings::get_default_settings;
        // Without the app nothing can tell: as before, nothing goes.
        let host = FakeHost::with_settings(&get_default_settings());
        let error = main_thread_aside(&host)
            .take_off(AppendKey::Enter)
            .unwrap_err();
        assert!(error.contains("can't be told"), "{error}");
    }

    /// The keys after a text on Linux: the paste keys' ways, through stand-ins
    /// for the tools and Enigo.
    #[cfg(target_os = "linux")]
    mod linux_ways {
        use super::super::{press_through, ways_on};
        use crate::clipboard::linux_tools::{key_ways, Chord, Desktop};
        use danywhere_core::append_text::{AppendKey, KeyPlatform};
        use danywhere_core::key_combo::keys_here::KeysHere;
        use danywhere_core::own_keys::{
            CannotStepAside, FrontWindow, KeySender, KeyWay, OwnKeys, Pace, Place, Reach, Why,
        };
        use std::time::Duration;
        use KeyWay::{Dotool, Enigo, Wtype, Xdotool, Ydotool};

        /// Sway and Hyprland: wlroots, with the virtual-keyboard protocol.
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
        const TOOLS: [&str; 4] = ["wtype", "dotool", "ydotool", "xdotool"];

        fn every_tool(_: &str) -> bool {
            true
        }

        /// What the stand-ins were asked, in order: a tool with its chord,
        /// or Enigo with its key.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        enum Asked {
            Tool(KeyWay, Chord),
            Enigo(AppendKey),
        }

        /// Presses `key` through `ways` with stand-ins that refuse the ways
        /// in `failing`: what was asked, and the result.
        fn press_with(
            ways: &[KeyWay],
            key: AppendKey,
            failing: &[KeyWay],
        ) -> (Vec<Asked>, Result<(), String>) {
            let asked = std::cell::RefCell::new(Vec::new());
            let result = press_through(
                ways,
                key,
                |way, chord| {
                    asked.borrow_mut().push(Asked::Tool(way, chord));
                    if failing.contains(&way) {
                        Err(format!("{way:?} refused").into())
                    } else {
                        Ok(())
                    }
                },
                |key| {
                    asked.borrow_mut().push(Asked::Enigo(key));
                    if failing.contains(&Enigo) {
                        Err("no X display".to_string())
                    } else {
                        Ok(())
                    }
                },
            );
            (asked.into_inner(), result)
        }

        #[test]
        fn the_keys_after_the_text_take_the_paste_keys_ways_on_every_desktop() {
            let installed_sets: [&[&str]; 6] = [
                &TOOLS,
                &[],
                &["ydotool"],
                &["wtype"],
                &["xdotool"],
                &["dotool", "wtype"],
            ];
            for desktop in [SWAY, GNOME, KDE, X11] {
                for installed in installed_sets {
                    let installed = |tool: &str| installed.contains(&tool);
                    assert_eq!(
                        ways_on(desktop, installed),
                        key_ways(desktop, installed),
                        "{desktop:?}"
                    );
                }
            }
        }

        #[test]
        fn each_desktop_sends_the_key_with_the_tool_it_needs() {
            let enter = Chord::of(AppendKey::Enter).unwrap();
            for (desktop, first) in [
                (SWAY, Wtype),
                (GNOME, Dotool),
                (KDE, Dotool),
                (X11, Xdotool),
            ] {
                let (asked, result) =
                    press_with(&ways_on(desktop, every_tool), AppendKey::Enter, &[]);
                assert_eq!(result, Ok(()), "{desktop:?}");
                assert_eq!(asked, [Asked::Tool(first, enter)], "{desktop:?}");
            }
            // Only ydotool installed, under Wayland as under X11.
            for desktop in [SWAY, GNOME, X11] {
                let (asked, _) = press_with(
                    &ways_on(desktop, |tool| tool == "ydotool"),
                    AppendKey::ShiftEnter,
                    &[],
                );
                assert_eq!(
                    asked,
                    [Asked::Tool(
                        Ydotool,
                        Chord::of(AppendKey::ShiftEnter).unwrap()
                    )],
                    "{desktop:?}"
                );
            }
        }

        #[test]
        fn a_failing_tool_hands_the_key_to_the_next_way() {
            let tab = Chord::of(AppendKey::Tab).unwrap();
            let (asked, result) = press_with(&ways_on(SWAY, every_tool), AppendKey::Tab, &[Wtype]);
            assert_eq!(result, Ok(()));
            assert_eq!(asked, [Asked::Tool(Wtype, tab), Asked::Tool(Dotool, tab)]);

            let (asked, result) = press_with(
                &ways_on(GNOME, every_tool),
                AppendKey::Tab,
                &[Dotool, Ydotool],
            );
            assert_eq!(result, Ok(()));
            assert_eq!(
                asked,
                [
                    Asked::Tool(Dotool, tab),
                    Asked::Tool(Ydotool, tab),
                    Asked::Enigo(AppendKey::Tab)
                ]
            );
        }

        /// X11 without a tool, or under Wayland for XWayland's windows
        /// without one: Enigo, as before.
        #[test]
        fn without_a_tool_the_key_goes_through_enigo_as_before() {
            for desktop in [SWAY, GNOME, KDE, X11] {
                let (asked, result) =
                    press_with(&ways_on(desktop, |_| false), AppendKey::Enter, &[]);
                assert_eq!(result, Ok(()));
                assert_eq!(asked, [Asked::Enigo(AppendKey::Enter)], "{desktop:?}");
            }
        }

        /// The sender of [`OwnKeys::send`] with the ways and their
        /// stand-ins, as `WorkerKeys` sends on Linux.
        struct StandIns {
            ways: Vec<KeyWay>,
            failing: Vec<KeyWay>,
            asked: Vec<Asked>,
        }

        impl KeySender for StandIns {
            fn reach(&mut self) -> Reach {
                Reach::Unheard
            }
            fn keys_here(&mut self) -> KeysHere {
                KeysHere::by_place(KeyPlatform::Linux)
            }
            fn front_window(&mut self) -> Option<FrontWindow> {
                None
            }
            fn can_mark(&mut self) -> bool {
                false
            }
            fn press(&mut self, key: AppendKey, _marked: bool) -> Result<(), String> {
                let (asked, result) = press_with(&self.ways, key, &self.failing);
                self.asked.extend(asked);
                result
            }
            fn modifiers_held(&mut self) -> bool {
                false
            }
            fn held_modifiers_join(&mut self) -> bool {
                true
            }
            fn pause(&mut self, _time: Duration) {}
        }

        #[test]
        fn with_no_way_left_the_key_isnt_sent_and_says_so() {
            let ways = ways_on(SWAY, every_tool);
            let mut sender = StandIns {
                failing: ways.clone(),
                ways,
                asked: Vec::new(),
            };
            let keys = [AppendKey::Enter, AppendKey::Tab];
            let unsent = OwnKeys::new()
                .send(
                    &keys,
                    Place::default(),
                    &mut sender,
                    &mut CannotStepAside("none"),
                    Pace::WORKER,
                )
                .unwrap_err();
            assert_eq!(unsent.keys, keys);
            let Why::Failed(error) = &unsent.why else {
                panic!("{:?}", unsent.why);
            };
            for way in ["Wtype", "Dotool", "Ydotool", "Enigo"] {
                assert!(error.contains(way), "{error}");
            }
            // The Tab after the Enter wasn't tried.
            assert!(!sender.asked.contains(&Asked::Enigo(AppendKey::Tab)));
        }

        #[test]
        fn a_handy_keys_shortcut_hears_a_key_that_may_go_through_uinput() {
            use crate::platform_host::testing::FakeHost;
            use crate::platform_host::PlatformHost;
            use danywhere_core::settings::{get_default_settings, KeyboardImplementation};
            let mut settings = get_default_settings();
            settings.keyboard_implementation = KeyboardImplementation::HandyKeys;
            let host = FakeHost::with_settings(&settings);
            assert_eq!(
                host.own_key_reach(&ways_on(GNOME, every_tool)),
                Reach::Taken,
                "dotool and ydotool: uinput devices, which handy-keys reads"
            );
            assert_eq!(
                host.own_key_reach(&ways_on(SWAY, |tool| tool == "wtype")),
                Reach::Unheard,
                "wtype and Enigo go to the display server"
            );
            assert_eq!(
                host.own_key_reach(&ways_on(X11, |tool| tool == "xdotool")),
                Reach::Unheard
            );
        }

        /// KDE with kwtype alone and an XWayland window in front: Enigo's
        /// XTest reaches it, and the key goes that way as before.
        #[test]
        fn after_kwtype_into_an_xwayland_window_the_key_goes_through_enigo() {
            use super::super::{ways_after, TextWay};
            let kwtype_alone = ways_on(KDE, |tool| tool == "kwtype");
            assert_eq!(ways_after(kwtype_alone, TextWay::Kwtype, true), [Enigo]);
            assert_eq!(
                ways_after(ways_on(KDE, every_tool), TextWay::Kwtype, true),
                [Dotool, Ydotool, Enigo]
            );
            let mut sender = StandIns {
                ways: ways_after(ways_on(KDE, |tool| tool == "kwtype"), TextWay::Kwtype, true),
                failing: Vec::new(),
                asked: Vec::new(),
            };
            OwnKeys::new()
                .send(
                    &[AppendKey::Enter],
                    Place::default(),
                    &mut sender,
                    &mut CannotStepAside("none"),
                    Pace::WORKER,
                )
                .unwrap();
            assert_eq!(sender.asked, [Asked::Enigo(AppendKey::Enter)]);
        }

        /// KDE with kwtype alone: the text went into a Wayland window, which
        /// Enigo's XTest doesn't reach. The key isn't sent, and says so.
        #[test]
        fn after_kwtype_the_key_takes_no_way_enigo_cant_follow() {
            use super::super::{ways_after, TextWay};
            let kwtype_alone = ways_on(KDE, |tool| tool == "kwtype");
            assert_eq!(kwtype_alone, [Enigo]);
            assert_eq!(ways_after(kwtype_alone.clone(), TextWay::Kwtype, false), []);
            assert_eq!(
                ways_after(ways_on(KDE, every_tool), TextWay::Kwtype, false),
                [Dotool, Ydotool]
            );
            for desktop in [SWAY, GNOME, KDE, X11] {
                let ways = ways_on(desktop, every_tool);
                for x11_in_front in [false, true] {
                    assert_eq!(ways_after(ways.clone(), TextWay::Other, x11_in_front), ways);
                }
            }

            let mut sender = StandIns {
                ways: ways_after(kwtype_alone, TextWay::Kwtype, false),
                failing: Vec::new(),
                asked: Vec::new(),
            };
            let unsent = OwnKeys::new()
                .send(
                    &[AppendKey::Enter],
                    Place::default(),
                    &mut sender,
                    &mut CannotStepAside("none"),
                    Pace::WORKER,
                )
                .unwrap_err();
            assert_eq!(unsent.keys, [AppendKey::Enter]);
            assert!(matches!(unsent.why, Why::Failed(_)), "{:?}", unsent.why);
            assert!(sender.asked.is_empty(), "{:?}", sender.asked);
        }
    }
}
