//! Tauri global-shortcut implementation
//!
//! This module provides shortcut functionality using Tauri's built-in
//! global-shortcut plugin.

use log::{debug, error, warn};
use std::time::Instant;
use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use danywhere_core::key_combo::accelerator::{accelerator, cannot_take};
use danywhere_core::main_key::MainKeyReleases;
use danywhere_core::settings::{KeyboardImplementation, ShortcutBinding};
use danywhere_platform::hotkey_time;

use super::backend::ShortcutBackend;
use super::handler::handle_shortcut_event;

/// DanyWhere: Tauri's global-shortcut plugin as a [`ShortcutBackend`]. It
/// registers through Carbon on macOS, which needs no Accessibility.
pub(crate) struct TauriBackend {
    app: AppHandle,
}

impl TauriBackend {
    pub(crate) fn new(app: &AppHandle) -> Self {
        Self { app: app.clone() }
    }
}

impl ShortcutBackend for TauriBackend {
    fn implementation(&self) -> KeyboardImplementation {
        KeyboardImplementation::Tauri
    }

    fn register(&self, binding: &ShortcutBinding) -> Result<(), String> {
        register_shortcut(&self.app, binding)
    }

    fn unregister(&self, binding: &ShortcutBinding) -> Result<(), String> {
        unregister_shortcut(&self.app, binding)
    }

    fn let_go(&self, last: &ShortcutBinding) {
        let Ok(shortcut) = accelerator(&last.current_binding).parse::<Shortcut>() else {
            return;
        };
        let_go(|| self.app.global_shortcut().unregister(shortcut));
    }
}

/// DanyWhere: what the handler is told of a key of the shortcut registered
/// for `stored`, a combination as DanyWhere stores it: its keys, and the
/// combination whose main key a release waits for, since macOS's system
/// shortcuts report a release with the first key that goes up (`main_key`).
/// Both in the stored spelling, never in Tauri's (`control+alt+KeyS`): the
/// core can't read a letter, a digit or a sign as Tauri spells it, and a
/// key it can't read is in no workflow.
pub(super) fn reported_as(stored: &str) -> (String, Option<String>) {
    (stored.to_string(), Some(stored.to_string()))
}

/// Register a shortcut using Tauri's global-shortcut plugin
fn register_shortcut(app: &AppHandle, binding: &ShortcutBinding) -> Result<(), String> {
    // Validate for Tauri requirements
    if let Err(e) = danywhere_core::key_combo::rules::check_for_tauri(&binding.current_binding) {
        warn!(
            "register_tauri_shortcut validation error for binding '{}': {}",
            binding.current_binding, e
        );
        return Err(e);
    }

    // DanyWhere: a start or hold shortcut without Ctrl, Alt or ⌘/Win isn't
    // registered here: a system shortcut takes its key from typing for good
    // (`key_combo::registration`; Linux out of the box, macOS without
    // Accessibility, the Secure Input fallback).
    if let Some(refusal) = danywhere_core::key_combo::registration::key_registration(
        &binding.id,
        &binding.current_binding,
        danywhere_core::append_text::KeyPlatform::current(),
        KeyboardImplementation::Tauri,
    )
    .refusal()
    {
        debug!(
            "Not registering '{}' ({}) as a system shortcut: {refusal}",
            binding.id, binding.current_binding
        );
        return Err(refusal.to_string());
    }

    // DanyWhere: a key the plugin would take another one for (Num Lock under
    // X11 is F1 to it) stays stored and isn't registered.
    if cannot_take(
        &binding.current_binding,
        danywhere_core::append_text::KeyPlatform::current(),
    ) {
        let error_msg = format!(
            "The system's shortcuts can't take '{}'",
            binding.current_binding
        );
        warn!("Not registering '{}': {error_msg}", binding.id);
        return Err(error_msg);
    }

    // Parse shortcut and return error if it fails
    let shortcut = match accelerator(&binding.current_binding).parse::<Shortcut>() {
        Ok(s) => s,
        Err(e) => {
            let error_msg = format!(
                "Failed to parse shortcut '{}': {}",
                binding.current_binding, e
            );
            error!("register_tauri_shortcut parse error: {}", error_msg);
            return Err(error_msg);
        }
    };

    // Prevent duplicate registrations that would silently shadow one another
    if app.global_shortcut().is_registered(shortcut) {
        let error_msg = format!("Shortcut '{}' is already in use", binding.current_binding);
        warn!("register_tauri_shortcut duplicate error: {}", error_msg);
        return Err(error_msg);
    }

    // Clone binding.id for use in the closure
    let binding_id_for_closure = binding.id.clone();
    let (keys, waits_for_main_key) = reported_as(&binding.current_binding);

    // DanyWhere: a key that is down already stays the press it is.
    let releases = app.try_state::<MainKeyReleases>();
    if let Some(releases) = &releases {
        releases.registers(&binding.current_binding);
    }
    app.global_shortcut()
        .on_shortcut(shortcut, move |app_handle, scut, event| {
            if scut == &shortcut {
                let shortcut_string = scut.into_string();
                let is_pressed = event.state == ShortcutState::Pressed;
                // Mirrors the handy-keys event log line; the distinct prefix
                // makes it possible to tell which backend fired a shortcut
                // (e.g. when diagnosing the Secure Input fallback)
                // DanyWhere: the key moved earlier than this is heard of when
                // the main thread was busy.
                let age = hotkey_time::event_age(is_pressed);
                let at = hotkey_time::time_of(Instant::now(), age);
                debug!(
                    "tauri global-shortcut event: binding={}, shortcut={}, state={:?}, heard of after {age:?}",
                    binding_id_for_closure, shortcut_string, event.state
                );
                handle_shortcut_event(
                    app_handle,
                    &binding_id_for_closure,
                    &keys,
                    is_pressed,
                    at,
                    waits_for_main_key.as_deref(),
                );
            }
        })
        .map_err(|e| {
            let error_msg = format!(
                "Couldn't register shortcut '{}': {}",
                binding.current_binding, e
            );
            error!("register_tauri_shortcut registration error: {}", error_msg);
            if let Some(releases) = &releases {
                releases.let_go(&binding.current_binding);
            }
            error_msg
        })?;

    Ok(())
}

/// Unregister a shortcut from Tauri's global-shortcut plugin
///
/// DanyWhere: a failure names the shortcut by its id. It may be on the key an
/// action presses just now, which isn't written into the log (`own_keys`), and
/// the plugin's own errors say nothing but the key.
fn unregister_shortcut(app: &AppHandle, binding: &ShortcutBinding) -> Result<(), String> {
    let Ok(shortcut) = accelerator(&binding.current_binding).parse::<Shortcut>() else {
        let error_msg = format!(
            "The keys of shortcut '{}' can't be read, so it isn't unregistered",
            binding.id
        );
        error!("unregister_tauri_shortcut parse error: {}", error_msg);
        return Err(error_msg);
    };

    let releases = app.try_state::<MainKeyReleases>();
    unregistering(releases.as_deref(), &binding.current_binding, || {
        app.global_shortcut().unregister(shortcut)
    })
    .map_err(|_| {
        let error_msg = format!("Failed to unregister shortcut '{}'", binding.id);
        error!("unregister_tauri_shortcut error: {}", error_msg);
        error_msg
    })
}

/// DanyWhere: takes the shortcut on `combination` off with `unregister`, which
/// then reports nothing more of a press of it: one still held ends once its
/// key is up, as the system reads it, and its main key no longer belongs to
/// the shortcut (`main_key`).
pub(crate) fn unregistering<E>(
    releases: Option<&MainKeyReleases>,
    combination: &str,
    unregister: impl FnOnce() -> Result<(), E>,
) -> Result<(), E> {
    unregister()?;
    if let Some(releases) = releases {
        // Only now: until then the plugin may still have reported the release
        // itself.
        releases.ends_with_its_key(combination);
        releases.let_go(combination);
    }
    Ok(())
}

/// DanyWhere: the system's shortcuts as the core asks whether another
/// program has keys (`danywhere_core::key_choice::KeysTaken`): registering
/// them through the plugin fails with global-hotkey's `AlreadyRegistered`
/// then on Linux (an X11 grab another client holds); any other failure is
/// no word about another program (`answer_to`). macOS never says that
/// another program has the keys: Carbon lets several programs register the
/// same ones. Asked while the field records keys, when DanyWhere's own
/// shortcuts are suspended; a combination DanyWhere holds itself counts as
/// free, and one the plugin can't read is left to the rules that read it.
pub(crate) struct SystemKeys<'a>(pub(crate) &'a AppHandle);

/// The start of global-hotkey's text of its `AlreadyRegistered` error,
/// which the plugin hands on as text only.
const ALREADY_REGISTERED: &str = "HotKey already registered";

/// What a failed registration, as the plugin's error text says it, means:
/// only `AlreadyRegistered` says another program has the keys, and not on
/// macOS (`macos`), whose system never says so.
pub(crate) fn answer_to(error: &str, macos: bool) -> danywhere_core::key_choice::SystemAnswer {
    use danywhere_core::key_choice::SystemAnswer;
    if !macos && error.starts_with(ALREADY_REGISTERED) {
        SystemAnswer::Taken
    } else {
        SystemAnswer::CannotRegister
    }
}

impl danywhere_core::key_choice::KeysTaken for SystemKeys<'_> {
    fn taken_elsewhere(&self, combination: &str) -> bool {
        self.answer(combination) == danywhere_core::key_choice::SystemAnswer::Taken
    }

    fn answer(&self, combination: &str) -> danywhere_core::key_choice::SystemAnswer {
        use danywhere_core::key_choice::SystemAnswer;
        let Ok(shortcut) = accelerator(combination).parse::<Shortcut>() else {
            return SystemAnswer::Free;
        };
        let shortcuts = self.0.global_shortcut();
        if shortcuts.is_registered(shortcut) {
            return SystemAnswer::Free;
        }
        match shortcuts.register(shortcut) {
            Ok(()) => {
                if let Err(e) = shortcuts.unregister(shortcut) {
                    warn!("Couldn't let go of '{combination}' after trying it: {e}");
                }
                let_go(|| shortcuts.unregister(shortcut));
                SystemAnswer::Free
            }
            Err(e) => {
                let answer = answer_to(&e.to_string(), cfg!(target_os = "macos"));
                debug!("'{combination}' can't be registered ({answer:?}): {e}");
                answer
            }
        }
    }
}

/// DanyWhere: on X11 the plugin's global-hotkey ungrabs a key with an
/// `UngrabKey` that waits in its connection's write buffer, since x11rb
/// sends what it buffered only when a request waits for its answer; until
/// then the grab still takes the key, also a key DanyWhere presses right
/// after taking its shortcuts off (`own_keys`). DanyWhere's own connection
/// can't send another's buffer, so the last shortcut unregistered is
/// unregistered once more (`unregister_again`): global-hotkey begins every
/// unregister with `GetKeyboardMapping`, whose answer it waits for, which
/// sends every `UngrabKey` buffered before it, in order, and comes back
/// only once the server handled them. That call's own `UngrabKey`, of a key
/// no longer grabbed, changes nothing, and its result counts for nothing.
/// One such request after several unregistered together is enough; each
/// takes about one turn of global-hotkey's X11 thread (it looks for work
/// every 50 ms). Linux only: there the plugin runs global-hotkey's X11 side
/// (XWayland on Wayland); macOS and Windows let go of a hot key before the
/// unregister returns, and the call there would only fail.
pub(crate) fn let_go<E>(unregister_again: impl FnOnce() -> Result<(), E>) {
    if cfg!(target_os = "linux") {
        let _ = unregister_again();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{answer_to, reported_as};
    use danywhere_core::key_choice::SystemAnswer;
    use danywhere_core::key_combo::accelerator::{accelerator, KEY_NAMES, MODIFIER_NAMES};
    use danywhere_core::key_combo::rules::check_for_tauri as validate_shortcut;
    use danywhere_core::key_combo::Hotkey;
    use tauri_plugin_global_shortcut::Shortcut;

    /// Only the error that means another program has the keys says so, and
    /// not on macOS, where the system never says it; any other failure
    /// (X11 doesn't know the key, a lost connection) says the keys can't
    /// be registered here.
    #[test]
    fn only_already_registered_means_another_program_has_the_keys() {
        let already =
            "HotKey already registered: HotKey { mods: Modifiers(CONTROL), key: KeyD, id: 1 }";
        for (error, macos, answer) in [
            (already, false, SystemAnswer::Taken),
            (already, true, SystemAnswer::CannotRegister),
            (
                "Unable to register hotkey: no keycode for the keysym",
                false,
                SystemAnswer::CannotRegister,
            ),
            (
                "Unable to register hotkey: BadValue",
                false,
                SystemAnswer::CannotRegister,
            ),
            (
                "Failed to unregister hotkey: HotKey { mods: Modifiers(CONTROL) }",
                false,
                SystemAnswer::CannotRegister,
            ),
            ("", false, SystemAnswer::CannotRegister),
            (
                "Unable to register hotkey: HotKey already registered",
                false,
                SystemAnswer::CannotRegister,
            ),
        ] {
            assert_eq!(answer_to(error, macos), answer, "{error:?}, macos {macos}");
        }
    }

    /// What the plugin's own parser says, with its error text.
    fn plugin(raw: &str) -> Result<(), String> {
        raw.parse::<Shortcut>()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    /// The core's copy of the accelerator syntax (`key_combo::accelerator`)
    /// takes and refuses what the plugin does, with the same texts: every
    /// key name alone, after a modifier, before one, in lower case and
    /// twice; every modifier name with a key and alone; and handy-keys'
    /// names, which the recorder writes.
    #[test]
    fn the_core_copy_parses_as_the_plugin_does() {
        assert!(
            KEY_NAMES.len() > 150,
            "too few key names: {}",
            KEY_NAMES.len()
        );
        let mut corpus: Vec<String> = Vec::new();
        for name in KEY_NAMES {
            let lower = name.to_lowercase();
            corpus.push(name.to_string());
            corpus.push(format!("ctrl+{lower}"));
            corpus.push(format!("{lower}+ctrl"));
            corpus.push(format!("shift + {lower}"));
            corpus.push(format!("{lower}+{lower}"));
            corpus.push(format!(" {lower}"));
        }
        for name in MODIFIER_NAMES {
            corpus.push(name.to_string());
            corpus.push(format!("{name}+k"));
            corpus.push(format!("{}+shift", name.to_lowercase()));
        }
        for name in [
            "return",
            "option_left",
            "ctrl_right",
            "fn",
            "meta",
            "win",
            "",
            "+",
            "ctrl++k",
        ] {
            corpus.push(name.to_string());
            corpus.push(format!("ctrl+{name}"));
        }
        for raw in &corpus {
            assert_eq!(
                danywhere_core::key_combo::accelerator::parse(raw),
                plugin(raw),
                "{raw:?}"
            );
        }
    }

    /// Every combination that can be registered here is the same keys for
    /// the core once the handler is told of it: a key the core can't read
    /// is in no workflow, so its press would start, hold and end nothing.
    #[test]
    fn the_core_reads_the_keys_as_they_are_reported() {
        let signs = ["-", "=", "[", "]", "\\", ";", "'", ",", ".", "/", "`"];
        let named = [
            "space", "return", "tab", "up", "down", "left", "right", "home", "end", "pageup",
            "pagedown", "insert", "escape",
        ];
        let sure: Vec<String> = ('a'..='z')
            .chain('0'..='9')
            .map(String::from)
            .chain((1..=20).map(|n| format!("f{n}")))
            .chain(signs.into_iter().chain(named).map(String::from))
            .collect();
        let also = KEY_NAMES.iter().map(|name| name.to_lowercase());
        let (mut read, mut wrong) = (0, Vec::new());
        for key in sure.iter().cloned().chain(also) {
            for modifiers in ["ctrl+alt", "shift+ctrl", "cmd+shift"] {
                let stored = format!("{modifiers}+{key}");
                let Ok(keys) = stored.parse::<Hotkey>() else {
                    assert!(!sure.contains(&key), "{stored} is no combination");
                    continue;
                };
                if let Err(refusal) = validate_shortcut(&stored) {
                    assert!(!sure.contains(&key), "{stored}: {refusal}");
                    continue;
                }
                read += 1;
                let (reported, waits_for) = reported_as(&stored);
                assert_eq!(waits_for.as_deref(), Some(stored.as_str()));
                if reported.parse::<Hotkey>().ok() != Some(keys) {
                    wrong.push(format!("{stored} as {reported}"));
                }
            }
        }
        assert!(
            wrong.is_empty(),
            "{} of {read} aren't their keys any more: {}",
            wrong.len(),
            wrong.join(", ")
        );
    }

    #[test]
    fn rejects_side_specific_modifiers_the_parser_cannot_register() {
        for raw in ["option_left+space", "ctrl_right+space"] {
            assert!(validate_shortcut(raw).is_err(), "{raw} should be rejected");
        }
    }

    #[test]
    fn accepts_the_default_shortcuts() {
        for raw in [
            "option+space",
            "option+shift+space",
            "ctrl+space",
            "ctrl+shift+space",
            "ctrl+alt+space",
            "ctrl+alt+shift+space",
            "alt+space",
            "escape",
            // DanyWhere's macOS defaults since 2026-11-13.
            "ctrl+shift+command+space",
            "ctrl+shift+v",
            "ctrl+shift+l",
        ] {
            assert_eq!(validate_shortcut(raw), Ok(()), "{raw} should be accepted");
        }
    }

    /// handy-keys' recorder writes Return as `return`, which the
    /// accelerator parser doesn't know; the factory end shortcuts on macOS
    /// have it (2026-11-24) and must register without Accessibility too.
    #[test]
    fn takes_return_as_the_recorder_writes_it() {
        for raw in [
            "return",
            "shift+return",
            "option+return",
            "option+shift+return",
        ] {
            assert_eq!(validate_shortcut(raw), Ok(()), "{raw} should be accepted");
        }
        assert_eq!(
            accelerator("ctrl+option+shift+return")
                .parse::<Shortcut>()
                .ok(),
            "ctrl+option+shift+enter".parse::<Shortcut>().ok()
        );
        assert_eq!(accelerator("ctrl+space"), "ctrl+space");
    }

    /// Against a real X server: a key pressed right after the shortcut on it
    /// was taken off reaches the window in front, and the shortcut takes the
    /// key again once it is back; and what a key held as its shortcut comes or
    /// goes does. Run with an X server, such as
    /// `xvfb-run -a cargo test -p danywhere --lib shortcut::tauri_impl::tests::on_x11 -- --include-ignored --test-threads=1`.
    #[cfg(target_os = "linux")]
    pub(crate) mod on_x11 {
        pub(crate) mod pasting;

        use std::cell::{Cell, RefCell};
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        use danywhere_core::append_text::{AppendKey, KeyPlatform};
        use danywhere_core::key_combo::accelerator::accelerator;
        use danywhere_core::key_combo::keys_here::KeysHere;
        use danywhere_core::main_key::{MainKeyReleases, Release, Reported};
        use danywhere_core::own_keys::{
            held_down, FrontWindow, Going, KeySender, OwnKeys, Pace, Reach, StepAside,
        };
        use danywhere_core::settings::KeyboardImplementation;
        use global_hotkey::hotkey::{Code, HotKey};
        use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::{
            ConnectionExt as _, CreateWindowAux, EventMask, InputFocus, KeyPressEvent, Window,
            WindowClass, KEY_PRESS_EVENT, KEY_RELEASE_EVENT,
        };
        use x11rb::protocol::xtest::ConnectionExt as _;
        use x11rb::protocol::Event;
        use x11rb::rust_connection::RustConnection;
        use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME};

        /// The person's application: a window with the focus that hears
        /// the keys pressed in it.
        pub(crate) struct Window1 {
            conn: RustConnection,
            root: Window,
            window: Window,
            pub(crate) enter: u8,
            held: RefCell<Vec<u8>>,
        }

        /// A test that fails leaves no key down for the next.
        impl Drop for Window1 {
            fn drop(&mut self) {
                for code in self.held.take() {
                    self.let_go(code);
                }
            }
        }

        impl Window1 {
            pub(crate) fn open() -> Self {
                // What a test before left in the one receiver.
                while GlobalHotKeyEvent::receiver().try_recv().is_ok() {}
                let (conn, screen) = RustConnection::connect(None).expect("an X server (DISPLAY)");
                let root = conn.setup().roots[screen].root;
                let window = conn.generate_id().unwrap();
                conn.create_window(
                    COPY_DEPTH_FROM_PARENT,
                    window,
                    root,
                    0,
                    0,
                    200,
                    200,
                    0,
                    WindowClass::INPUT_OUTPUT,
                    0,
                    &CreateWindowAux::new()
                        .event_mask(EventMask::KEY_PRESS | EventMask::STRUCTURE_NOTIFY),
                )
                .unwrap();
                conn.map_window(window).unwrap();
                conn.flush().unwrap();
                loop {
                    if let Event::MapNotify(_) = conn.wait_for_event().unwrap() {
                        break;
                    }
                }
                conn.set_input_focus(InputFocus::POINTER_ROOT, window, CURRENT_TIME)
                    .unwrap();
                let enter = keycode_of(&conn, 0xff0d);
                conn.get_input_focus().unwrap().reply().unwrap();
                Self {
                    conn,
                    root,
                    window,
                    enter,
                    held: RefCell::default(),
                }
            }

            /// Presses and releases Enter through XTest, as Enigo does.
            fn press_enter(&self) {
                self.press(self.enter);
            }

            /// Presses and releases the key `code` through XTest.
            pub(crate) fn press(&self, code: u8) {
                self.send(&[KEY_PRESS_EVENT, KEY_RELEASE_EVENT], code);
            }

            /// Presses the key `code` and holds it: the server repeats it.
            pub(crate) fn hold(&self, code: u8) {
                self.held.borrow_mut().push(code);
                self.send(&[KEY_PRESS_EVENT], code);
            }

            pub(crate) fn let_go(&self, code: u8) {
                self.send(&[KEY_RELEASE_EVENT], code);
            }

            fn send(&self, kinds: &[u8], code: u8) {
                for kind in kinds {
                    self.conn
                        .xtest_fake_input(*kind, code, CURRENT_TIME, self.root, 0, 0, 0)
                        .unwrap();
                }
                // Handled by the server once this answer is back.
                self.conn.get_input_focus().unwrap().reply().unwrap();
            }

            /// Whether the window heard an Enter within `time`.
            pub(crate) fn heard_enter(&self, time: Duration) -> bool {
                self.heard(self.enter, time)
            }

            /// Whether the window heard the key `code` within `time`.
            fn heard(&self, code: u8, time: Duration) -> bool {
                let until = Instant::now() + time;
                while Instant::now() < until {
                    match self.next_press() {
                        Some(press) if press.detail == code => return true,
                        Some(_) => {}
                        None => std::thread::sleep(Duration::from_millis(5)),
                    }
                }
                false
            }

            /// The next key press the window heard, if one came.
            fn next_press(&self) -> Option<KeyPressEvent> {
                loop {
                    match self.conn.poll_for_event().unwrap()? {
                        Event::KeyPress(press) if press.event == self.window => return Some(press),
                        _ => {}
                    }
                }
            }

            /// The key code of `keysym` in the window's connection.
            pub(crate) fn code_of(&self, keysym: u32) -> u8 {
                keycode_of(&self.conn, keysym)
            }
        }

        fn keycode_of(conn: &RustConnection, keysym: u32) -> u8 {
            let setup = conn.setup();
            let (min, max) = (setup.min_keycode, setup.max_keycode);
            let mapping = conn
                .get_keyboard_mapping(min, max - min + 1)
                .unwrap()
                .reply()
                .unwrap();
            let per = usize::from(mapping.keysyms_per_keycode);
            let index = mapping
                .keysyms
                .chunks(per)
                .position(|syms| syms.contains(&keysym))
                .expect("a key code for Return");
            min + u8::try_from(index).unwrap()
        }

        /// Whether the shortcut heard a press within `time`.
        fn shortcut_heard(time: Duration) -> bool {
            let heard = GlobalHotKeyEvent::receiver().recv_timeout(time).is_ok();
            while GlobalHotKeyEvent::receiver().try_recv().is_ok() {}
            heard
        }

        #[test]
        #[ignore = "needs an X server"]
        fn a_shortcut_taken_off_lets_the_next_key_through_at_once_and_comes_back() {
            let app = Window1::open();
            let manager = GlobalHotKeyManager::new().unwrap();
            let enter = HotKey::new(None, Code::Enter);

            manager.register(enter).unwrap();
            app.press_enter();
            assert!(
                shortcut_heard(Duration::from_secs(2)),
                "the shortcut has it"
            );
            assert!(
                !app.heard_enter(Duration::from_millis(200)),
                "the grab keeps it from the window"
            );

            manager.unregister(enter).unwrap();
            super::super::let_go(|| manager.unregister(enter));
            app.press_enter();
            assert!(
                app.heard_enter(Duration::from_millis(500)),
                "the key right after reaches the window"
            );
            assert!(
                !shortcut_heard(Duration::from_millis(200)),
                "not the shortcut"
            );

            manager.register(enter).unwrap();
            app.press_enter();
            assert!(
                shortcut_heard(Duration::from_secs(2)),
                "the shortcut is back"
            );
            assert!(!app.heard_enter(Duration::from_millis(200)));
        }

        /// Each name the field may store for a key takes that very key on the
        /// keyboard the X server has, and that key is the one read for it,
        /// whichever layout that is. Set another
        /// one before (`setxkbmap de`) to try it.
        #[test]
        #[ignore = "needs an X server"]
        fn a_key_recorded_is_the_key_registered_on_this_keyboard() {
            use danywhere_core::key_combo::pressed_keys::{names, x_key_code};
            use danywhere_core::key_combo::Hotkey;

            let app = Window1::open();
            let manager = GlobalHotKeyManager::new().unwrap();
            let names = names(KeyPlatform::Linux, &danywhere_platform::keymap::XKeymap);
            assert!(names.len() > 40, "no keyboard: {names:?}");
            let keys = danywhere_platform::key_state::key_state();
            let (mut wrong, mut unread) = (Vec::new(), Vec::new());
            for (place, names) in &names {
                for name in names {
                    let hotkey: HotKey = accelerator(name).parse().unwrap();
                    manager.register(hotkey).unwrap();
                    let key = name.parse::<Hotkey>().unwrap().key.unwrap();
                    let is_down = || keys.as_ref().and_then(|keys| keys.down(key));
                    let code = x_key_code(place).unwrap();
                    app.hold(code);
                    let held = is_down();
                    app.let_go(code);
                    if !shortcut_heard(Duration::from_secs(1)) {
                        wrong.push(format!("{name} at {place}"));
                    }
                    if (held, is_down()) != (Some(true), Some(false)) {
                        unread.push(format!("{name} at {place}"));
                    }
                    manager.unregister(hotkey).unwrap();
                }
            }
            super::super::let_go(|| manager.unregister(HotKey::new(None, Code::Enter)));
            assert!(wrong.is_empty(), "other keys: {}", wrong.join(", "));
            assert!(unread.is_empty(), "not read: {}", unread.join(", "));
        }

        /// Who is told of a shortcut's edges: whether it went down, and when.
        type Tells = Arc<dyn Fn(bool, Instant) + Send + Sync>;

        /// `keys` as a shortcut, registered and heard of as the app does.
        pub(crate) struct Shortcut {
            keys: &'static str,
            manager: GlobalHotKeyManager,
            pub(crate) releases: MainKeyReleases,
            told: Arc<Mutex<Vec<&'static str>>>,
            tells: Tells,
        }

        impl Shortcut {
            fn on(keys: &'static str) -> Self {
                Self::telling(keys, Arc::new(|_, _| {}))
            }

            pub(crate) fn telling(keys: &'static str, tells: Tells) -> Self {
                let state = danywhere_platform::key_state::key_state();
                Self {
                    keys,
                    manager: GlobalHotKeyManager::new().unwrap(),
                    releases: MainKeyReleases::new(state).reported(Reported::WithItsMainKey),
                    told: Arc::default(),
                    tells,
                }
            }

            fn hotkey(&self) -> HotKey {
                accelerator(self.keys).parse().unwrap()
            }

            /// `register_shortcut`.
            pub(crate) fn register(&self) {
                self.releases.registers(self.keys);
                // The manager of the test before lets go of its keys only up to
                // 50 ms after it is dropped.
                let until = Instant::now() + Duration::from_secs(2);
                while let Err(error) = self.manager.register(self.hotkey()) {
                    assert!(Instant::now() < until, "{error}");
                    std::thread::sleep(Duration::from_millis(20));
                }
            }

            /// `unregister_shortcut`, and the system lets go.
            fn unregister(&self) {
                let off = || self.manager.unregister(self.hotkey());
                super::super::unregistering(Some(&self.releases), self.keys, || {
                    let gone = off();
                    // The plugin hands each event on before it comes back.
                    self.told_after(Duration::ZERO);
                    gone
                })
                .unwrap();
                super::super::let_go(off);
            }

            /// What the workflow was told of it once `time` passed
            /// (`handler::handle_shortcut_event`).
            pub(crate) fn told_after(&self, time: Duration) -> Vec<&'static str> {
                let until = Instant::now() + time;
                let next = || {
                    let left = until.saturating_duration_since(Instant::now());
                    GlobalHotKeyEvent::receiver().recv_timeout(left).ok()
                };
                while let Some(event) = next() {
                    let (told, tells) = (self.told.clone(), self.tells.clone());
                    let up: Release = Box::new(move |at| {
                        told.lock().unwrap().push("up");
                        tells(false, at);
                    });
                    let now = Instant::now();
                    if event.state == HotKeyState::Released {
                        self.releases.released(self.keys, now, up);
                    } else if self.releases.pressed(self.keys, now, up) {
                        self.told.lock().unwrap().push("down");
                        (self.tells)(true, now);
                    }
                }
                self.told.lock().unwrap().clone()
            }
        }

        const MOMENT: Duration = Duration::from_millis(300);

        /// The person holds F9 in the application in front; only then it
        /// becomes a shortcut, and X11 hands its next repeat to the shortcut.
        #[test]
        #[ignore = "needs an X server"]
        fn a_key_down_as_its_shortcut_is_registered_presses_nothing_until_the_next_press() {
            let app = Window1::open();
            let f9 = app.code_of(0xffc6);
            let shortcut = Shortcut::on("f9");
            app.hold(f9);
            for _ in 0..3 {
                let time = Duration::from_secs(2);
                assert!(app.heard(f9, time), "the server repeats it");
            }
            shortcut.register();
            assert_eq!(shortcut.told_after(2 * MOMENT), [""; 0], "held on");
            app.let_go(f9);
            assert_eq!(shortcut.told_after(MOMENT), [""; 0], "up");
            app.press(f9);
            assert_eq!(shortcut.told_after(MOMENT), ["down", "up"], "a press");
        }

        /// The keys as Tauri's library has them under X11.
        fn on_x11() -> KeysHere {
            KeysHere::new(KeyPlatform::Linux, KeyboardImplementation::Tauri, None)
        }

        /// DanyWhere at the X server: it presses F9 itself.
        struct Ours<'a> {
            app: &'a Window1,
            shortcut: &'a Shortcut,
            code: u8,
            /// The person lets go of F9 after this many pauses.
            pauses: &'a Cell<usize>,
        }

        impl KeySender for Ours<'_> {
            fn reach(&mut self) -> Reach {
                Reach::Taken
            }
            fn keys_here(&mut self) -> KeysHere {
                on_x11()
            }
            fn front_window(&mut self) -> Option<FrontWindow> {
                Some(FrontWindow::named("chat"))
            }
            fn can_mark(&mut self) -> bool {
                false
            }
            fn press(&mut self, _key: AppendKey, _marked: bool) -> Result<(), String> {
                self.app.press(self.code);
                Ok(())
            }
            fn modifiers_held(&mut self) -> bool {
                false
            }
            fn held_modifiers_join(&mut self) -> bool {
                true
            }
            fn pause(&mut self, time: Duration) {
                self.shortcut.told_after(time);
                if self.pauses.replace(self.pauses.get().saturating_sub(1)) == 1 {
                    self.app.let_go(self.code);
                }
            }
        }

        impl StepAside for Ours<'_> {
            fn held(&mut self, going: Going) -> bool {
                held_down(&self.shortcut.releases, going, &on_x11(), || false)
            }
            fn take_off(&mut self, _key: AppendKey) -> Result<bool, String> {
                self.shortcut.unregister();
                Ok(true)
            }
            fn put_back(&mut self) {}
        }

        /// F9 ends the recording, and the workflow presses F9 after the text,
        /// while the person still holds it. While a shortcut's key is down, X11
        /// hands every key to the shortcut's program, also ours.
        #[test]
        #[ignore = "needs an X server"]
        fn our_key_reaches_the_window_though_the_person_still_held_it() {
            let app = Window1::open();
            let f9 = app.code_of(0xffc6);
            let shortcut = Shortcut::on("f9");
            shortcut.register();
            app.hold(f9);
            assert_eq!(shortcut.told_after(MOMENT), ["down"]);
            let pauses = Cell::new(50);
            let ours = || Ours {
                app: &app,
                shortcut: &shortcut,
                code: f9,
                pauses: &pauses,
            };
            let key = AppendKey::sent_as("f9", KeyPlatform::Linux, false).unwrap();
            let chat = Some(FrontWindow::named("chat"));
            let sent = OwnKeys::new().send(&[key], chat, &mut ours(), &mut ours(), Pace::WORKER);
            assert_eq!(sent, Ok(()));
            assert!(app.heard(f9, MOMENT), "ours reaches the window");
            assert!(!app.heard(f9, MOMENT), "once, and no repeat");
            app.let_go(f9);
            assert_eq!(shortcut.told_after(MOMENT), ["down", "up"]);
        }
    }
}
