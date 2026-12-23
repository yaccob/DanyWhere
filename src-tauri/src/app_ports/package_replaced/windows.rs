//! DanyWhere: the app's own windows as the restart into a package replaced
//! on disk takes them off the screen, asks them and gives them back
//! ([`shut`], [`reopen`]).

use danywhere_core::app_windows::AppWindow;
use danywhere_core::updates::replaced::{WindowShut, WindowUse};
use log::{info, warn};
use tauri::Manager;

use super::{ask_windows, WINDOW_ANSWERS_WITHIN};

/// A window a restart took off the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct TakenOff {
    label: String,
    had_focus: bool,
}

/// A window of the app's own as the restart takes it off the screen and
/// gives it back: Tauri's window, a test's fake.
pub(super) trait RestartWindow {
    /// On the screen: shown and not minimized (a state the system doesn't
    /// tell counts as not).
    fn on_screen(&self) -> bool;
    /// It has the keyboard's focus.
    fn focused(&self) -> bool;
    /// Off the screen.
    fn hide(&self);
    /// Back on the screen without taking the focus and without coming in
    /// front of the application in front now ([`show_without_focus`]).
    fn show_without_focus(&self);
    /// Back on the screen, in front and with the focus, as DanyWhere shows
    /// it by itself.
    fn show_with_focus(&self);
}

impl RestartWindow for tauri::WebviewWindow {
    fn on_screen(&self) -> bool {
        self.is_visible().unwrap_or(false) && !self.is_minimized().unwrap_or(false)
    }
    fn focused(&self) -> bool {
        self.is_focused().unwrap_or(false)
    }
    fn hide(&self) {
        if let Err(error) = tauri::WebviewWindow::hide(self) {
            warn!("Package: the window isn't hidden for the restart ({error})");
        }
    }
    fn show_without_focus(&self) {
        show_without_focus(self);
        if let Some(window) = AppWindow::of(self.label()) {
            crate::app_ports::windows::shown(self.app_handle(), window);
        }
    }
    fn show_with_focus(&self) {
        if let Some(window) = AppWindow::of(self.label()) {
            crate::app_ports::main_window::show(self.app_handle(), window);
        }
    }
}

/// Shows `window` again without the focus and without coming in front of
/// the application in front now. macOS: ordered in directly behind that
/// application's frontmost window (`orderWindow:relativeTo:` with
/// `NSWindowBelow`), never key, so it stays in front of the windows that
/// were behind; at the back of its level (`orderBack:`) where no other
/// application shows a window in front. The same where the
/// window found is gone by the time it runs (checked with `isVisible`
/// afterwards). With a full-screen application in front its window lies on
/// its own Space: DanyWhere's window is ordered in on the Space the person
/// left, and shows once they leave full screen. tao's `show` would be
/// `makeKeyAndOrderFront:`, which brings it in front of that application.
/// Linux: shown with GTK's focus on map off (X11's `_NET_WM_USER_TIME` 0),
/// which a window manager of the EWMH takes as a window that is not to
/// take the focus; whether it comes in front is the window manager's
/// choice. Wayland has no such hint: a compositor decides by its own rules
/// whether a new window gets the focus (GNOME's Mutter usually gives it to
/// a window shown without an activation token), so there the window may
/// take the focus from the application in front; nothing here can keep it
/// away. Windows never restarts for a
/// replaced package.
fn show_without_focus(window: &tauri::WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        // The window list is read here, off the main thread.
        let behind = danywhere_platform::window_capture::frontmost_window_number();
        let shown = window.clone();
        let ordered = window.run_on_main_thread(move || {
            let Ok(ptr) = shown.ns_window() else {
                return;
            };
            // SAFETY: `ns_window` is the live NSWindow behind `shown`, and
            // this runs on the main thread.
            let ns_window = unsafe { &*(ptr as *const objc2_app_kit::NSWindow) };
            match behind {
                Some(number) => ns_window.orderWindow_relativeTo(
                    objc2_app_kit::NSWindowOrderingMode::Below,
                    number as isize,
                ),
                None => ns_window.orderBack(None),
            }
            // The number came from a list read before this ran: the window
            // may be gone by now (closed, or its app switched to another
            // Space), and ordering relative to nothing shows nothing.
            // Then the window goes to the back of its level instead.
            if behind.is_some() && !ns_window.isVisible() {
                ns_window.orderBack(None);
            }
        });
        if let Err(error) = ordered {
            warn!("Package: the window doesn't come back ({error})");
        }
    }
    #[cfg(target_os = "linux")]
    {
        use gtk::prelude::{GtkWindowExt as _, WidgetExt as _};
        let shown = window.clone();
        let mapped = window.run_on_main_thread(move || match shown.gtk_window() {
            Ok(gtk_window) => {
                gtk_window.set_focus_on_map(false);
                // As tao shows a window; the map, and with it the hint,
                // happens in this call, so the next show takes the focus
                // again.
                gtk_window.show_all();
                gtk_window.set_focus_on_map(true);
                restore_user_time(&gtk_window);
            }
            Err(error) => {
                warn!("Package: no GTK window to show without the focus ({error})");
                if let Err(error) = shown.show() {
                    warn!("Package: the window doesn't come back ({error})");
                }
            }
        });
        if let Err(error) = mapped {
            warn!("Package: the window doesn't come back ({error})");
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    if let Err(error) = window.show() {
        warn!("Package: the window doesn't come back ({error})");
    }
}

/// X11: `set_focus_on_map(false)` sets the window's `_NET_WM_USER_TIME` to
/// 0, and turning it on again doesn't undo that, so a later show (from the
/// tray) would come without the focus until the next key or click in the
/// window. The window is mapped by now: its user time is set to the
/// server's time, which changes nothing about the map that happened. Not
/// on Wayland, which has no user time.
#[cfg(target_os = "linux")]
fn restore_user_time(gtk_window: &gtk::ApplicationWindow) {
    use gtk::prelude::{Cast as _, WidgetExt as _};
    if let Some(x11) = gtk_window
        .window()
        .and_then(|window| window.downcast::<gdkx11::X11Window>().ok())
    {
        x11.set_user_time(gdkx11::functions::x11_get_server_time(&x11));
    }
}

/// Takes the app's own `windows` (each with its label) off the screen where
/// they show, after reading which of them showed and had the focus, and asks
/// every one (`ask`, the windows' use) whether it holds text typed and not
/// saved, also one that was hidden already: what it told last may still be
/// on its way, and its answer comes after it. What came of it, and the
/// windows taken off.
pub(super) fn shut(
    windows: &[(String, &dyn RestartWindow)],
    window_use: Option<&WindowUse>,
    ask: impl FnOnce(u32) -> Result<(), String>,
) -> (WindowShut, Vec<TakenOff>) {
    if windows.is_empty() {
        return (WindowShut::default(), Vec::new());
    }
    // All of them before the first one goes: macOS hands its focus to the
    // next window of the app.
    let taken: Vec<(TakenOff, &dyn RestartWindow)> = windows
        .iter()
        .filter(|(_, window)| window.on_screen())
        .map(|(label, window)| {
            let taken = TakenOff {
                label: label.clone(),
                had_focus: window.focused(),
            };
            (taken, *window)
        })
        .collect();
    for (_, window) in &taken {
        window.hide();
    }
    let labels: Vec<String> = windows.iter().map(|(label, _)| label.clone()).collect();
    let unsaved_or_unknown = window_use
        .is_some_and(|window_use| ask_windows(window_use, &labels, ask, WINDOW_ANSWERS_WITHIN));
    let taken: Vec<TakenOff> = taken.into_iter().map(|(taken, _)| taken).collect();
    (
        WindowShut {
            was_shown: !taken.is_empty(),
            had_focus: taken.iter().any(|taken| taken.had_focus),
            unsaved_or_unknown,
        },
        taken,
    )
}

/// Gives the windows [`shut`] took off back (`window` by its label), the
/// one that had the focus last, so that it lies in front of the others: with
/// the focus and in front (`focus`), as the others and without it where the
/// focus isn't theirs any more.
pub(super) fn reopen<'a>(
    mut taken: Vec<TakenOff>,
    window: impl Fn(&str) -> Option<&'a dyn RestartWindow>,
    focus: bool,
) {
    info!("Package: the restart doesn't come; the windows come back");
    taken.sort_by_key(|taken| taken.had_focus);
    for TakenOff { label, had_focus } in taken {
        let Some(window) = window(&label) else {
            continue;
        };
        if focus && had_focus {
            window.show_with_focus();
        } else {
            window.show_without_focus();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use danywhere_core::app_windows::{MAIN, SETTINGS};

    /// A window as the restart sees it: what it shows, and what is done
    /// to it, in order.
    #[derive(Default)]
    struct FakeWindow {
        shown: std::cell::Cell<bool>,
        focused: std::cell::Cell<bool>,
        done: std::cell::RefCell<Vec<&'static str>>,
    }

    impl RestartWindow for FakeWindow {
        fn on_screen(&self) -> bool {
            self.done.borrow_mut().push("on_screen");
            self.shown.get()
        }
        fn focused(&self) -> bool {
            self.done.borrow_mut().push("focused");
            self.focused.get()
        }
        fn hide(&self) {
            self.done.borrow_mut().push("hide");
            self.shown.set(false);
            self.focused.set(false);
        }
        fn show_without_focus(&self) {
            self.done.borrow_mut().push("show_without_focus");
        }
        fn show_with_focus(&self) {
            self.done.borrow_mut().push("show_with_focus");
        }
    }

    /// [`shut`] of `windows`, each answering whether it holds text typed
    /// and not saved; which of them were asked.
    fn shut_answering(
        windows: &[(&str, &FakeWindow, bool)],
    ) -> (WindowShut, Vec<TakenOff>, Vec<String>) {
        let window_use = WindowUse::default();
        let shown: Vec<(String, &dyn RestartWindow)> = windows
            .iter()
            .map(|(label, window, _)| (label.to_string(), *window as &dyn RestartWindow))
            .collect();
        let mut asked = Vec::new();
        let (shut, taken) = shut(&shown, Some(&window_use), |question| {
            for (label, window, unsaved) in windows {
                assert!(!window.shown.get(), "asked once every window is off");
                window_use.answered(label, question, *unsaved);
                asked.push(label.to_string());
            }
            Ok(())
        });
        (shut, taken, asked)
    }

    fn showing(focused: bool) -> FakeWindow {
        let window = FakeWindow::default();
        window.shown.set(true);
        window.focused.set(focused);
        window
    }

    fn taken(label: &str, had_focus: bool) -> TakenOff {
        TakenOff {
            label: label.to_string(),
            had_focus,
        }
    }

    /// The window shown with the focus: both are read before it is hidden
    /// (hidden, it shows nothing and has no focus), then it is asked.
    /// A window off the screen isn't hidden again, its focus isn't asked,
    /// and it is asked all the same; with no window there is nothing.
    #[test]
    fn the_window_is_read_then_hidden_then_asked() {
        let window = showing(true);
        let (shut_now, off, asked) = shut_answering(&[(MAIN, &window, false)]);
        assert_eq!(
            shut_now,
            WindowShut {
                was_shown: true,
                had_focus: true,
                unsaved_or_unknown: false,
            }
        );
        assert_eq!(*window.done.borrow(), ["on_screen", "focused", "hide"]);
        assert_eq!(off, [taken(MAIN, true)]);
        assert_eq!(asked, [MAIN]);

        let hidden = FakeWindow::default();
        let (shut_now, off, asked) = shut_answering(&[(MAIN, &hidden, true)]);
        assert_eq!(
            shut_now,
            WindowShut {
                was_shown: false,
                had_focus: false,
                unsaved_or_unknown: true,
            }
        );
        assert_eq!(*hidden.done.borrow(), ["on_screen"]);
        assert!(off.is_empty());
        assert_eq!(asked, [MAIN], "asked although hidden");

        let (shut_now, off) = shut(&[], Some(&WindowUse::default()), |_| panic!("asked"));
        assert_eq!(shut_now, WindowShut::default());
        assert!(off.is_empty());
    }

    /// The settings window counts as the main one does: a restart takes both
    /// off the screen, and text typed in either keeps it off, whichever is
    /// closed.
    #[test]
    fn both_windows_are_taken_off_and_text_in_either_keeps_the_restart_off() {
        for (main_typed, settings_typed) in [(true, false), (false, true), (false, false)] {
            for settings_shown in [true, false] {
                let main = showing(!settings_shown);
                let settings = FakeWindow::default();
                settings.shown.set(settings_shown);
                settings.focused.set(settings_shown);
                let (shut_now, off, asked) = shut_answering(&[
                    (MAIN, &main, main_typed),
                    (SETTINGS, &settings, settings_typed),
                ]);
                assert_eq!(
                    shut_now,
                    WindowShut {
                        was_shown: true,
                        had_focus: true,
                        unsaved_or_unknown: main_typed || settings_typed,
                    }
                );
                assert_eq!(asked, [MAIN, SETTINGS]);
                let mut expected = vec![taken(MAIN, !settings_shown)];
                if settings_shown {
                    expected.push(taken(SETTINGS, true));
                }
                assert_eq!(off, expected);
            }
        }
    }

    /// What a restart that doesn't come does to the windows it took off.
    fn given_back(off: Vec<TakenOff>, focus: bool) -> Vec<(String, &'static str)> {
        struct Noting<'a>(&'a str, &'a std::cell::RefCell<Vec<(String, &'static str)>>);
        impl RestartWindow for Noting<'_> {
            fn on_screen(&self) -> bool {
                false
            }
            fn focused(&self) -> bool {
                false
            }
            fn hide(&self) {}
            fn show_without_focus(&self) {
                self.1.borrow_mut().push((self.0.into(), "without"));
            }
            fn show_with_focus(&self) {
                self.1.borrow_mut().push((self.0.into(), "with"));
            }
        }
        let done = std::cell::RefCell::default();
        let (main, settings) = (Noting(MAIN, &done), Noting(SETTINGS, &done));
        reopen(
            off,
            |label| match label {
                MAIN => Some(&main as &dyn RestartWindow),
                SETTINGS => Some(&settings),
                _ => None,
            },
            focus,
        );
        done.into_inner()
    }

    /// Given back with the focus, the window that had it is shown as
    /// DanyWhere shows it by itself; without it, and the others always,
    /// without the focus and behind the application in front. The one that
    /// had it comes last, in front of the other; one that didn't show stays
    /// away.
    #[test]
    fn the_windows_come_back_each_by_its_way() {
        for (off, focus, back) in [
            (vec![taken(MAIN, true)], true, vec![(MAIN, "with")]),
            (vec![taken(MAIN, true)], false, vec![(MAIN, "without")]),
            (
                vec![taken(MAIN, true), taken(SETTINGS, false)],
                true,
                vec![(SETTINGS, "without"), (MAIN, "with")],
            ),
            (
                vec![taken(MAIN, false), taken(SETTINGS, true)],
                false,
                vec![(MAIN, "without"), (SETTINGS, "without")],
            ),
            (vec![taken("gone", true)], true, vec![]),
        ] {
            let back: Vec<(String, &str)> = back
                .into_iter()
                .map(|(label, way)| (label.to_string(), way))
                .collect();
            assert_eq!(given_back(off, focus), back);
        }
    }
}
