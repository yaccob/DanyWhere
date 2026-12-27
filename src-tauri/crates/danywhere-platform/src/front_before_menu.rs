//! DanyWhere: the window that was in front before the tray's menu opened,
//! for a line of that menu that puts a text into it ("Insert",
//! `danywhere_core::insert_now`). On Windows a click on the tray gives the
//! focus to the taskbar and its menu to a hidden window of the app's own,
//! and neither gives it back, so the text would go nowhere. On macOS and
//! Linux a menu of the tray leaves the focus where it is or gives it back
//! itself: nothing is noted or done there.

use std::sync::{Mutex, PoisonError};

/// The window noted last; the app keeps one in its state.
#[derive(Default)]
pub struct FrontBeforeMenu(Mutex<Option<isize>>);

impl FrontBeforeMenu {
    /// Forgets the window noted for an earlier dictation: it may have been
    /// in front an hour ago.
    pub fn forget(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// Notes the window in front, unless it is the taskbar's or another
    /// part of the system's shell, or the menu's own.
    pub fn note(&self) {
        if let Some(window) = platform::window_worked_in() {
            *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Some(window);
        }
    }

    /// Brings the window noted last to the front again, unless a window
    /// one works in is in front already.
    pub fn give_back(&self) {
        let noted = self.0.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(window) = noted {
            if platform::window_worked_in().is_none() && !platform::bring_to_front(window) {
                log::warn!("The window in front before the tray's menu didn't come back");
            }
        }
    }
}

#[cfg(target_os = "windows")]
mod platform {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible, SetForegroundWindow,
    };

    /// The window in front, if it is one a person works in: another
    /// application's (`window_capture::other_frontmost_app` leaves the
    /// shell's out) or a visible one of the app's own, which the menu's isn't.
    pub fn window_worked_in() -> Option<isize> {
        // SAFETY: no arguments; a null handle when no window is in front.
        let window = unsafe { GetForegroundWindow() };
        if window.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        // SAFETY: plain queries of a window; `pid` is written by the call
        // and stays 0 for a window that is gone.
        let own_shown = unsafe {
            GetWindowThreadProcessId(window, Some(&mut pid as *mut u32));
            pid == std::process::id() && IsWindowVisible(window).as_bool()
        };
        (own_shown || crate::window_capture::other_frontmost_app().is_some())
            .then_some(window.0 as isize)
    }

    /// Whether `window` came to the front. The click on the menu was this
    /// program's, so Windows lets it choose the window in front.
    pub fn bring_to_front(window: isize) -> bool {
        // SAFETY: a call on a window's handle; `false` for one that is gone.
        unsafe { SetForegroundWindow(HWND(window as *mut _)) }.as_bool()
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    pub fn window_worked_in() -> Option<isize> {
        None
    }

    pub fn bring_to_front(_window: isize) -> bool {
        true
    }
}
