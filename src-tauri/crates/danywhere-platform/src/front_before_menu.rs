//! DanyWhere: the window that was in front before the tray's menu opened,
//! for a line of that menu that puts a text into it ("Insert",
//! `danywhere_core::insert_now`). On Windows a click on the tray gives the
//! focus to the taskbar and its menu to a hidden window of the app's own,
//! and neither gives it back, so the text would go nowhere. On macOS and
//! Linux a menu of the tray leaves the focus where it is or gives it back
//! itself: nothing is noted or done there.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Whether the tray's menu takes the focus from the window in front, which is
/// noted only then.
pub const MENU_TAKES_THE_FOCUS: bool = cfg!(target_os = "windows");

/// How long a window noted counts without another look: an earlier
/// dictation's may be long out of use. Offers of dictations that overlap
/// follow each other sooner, also under an open menu.
const KEPT: Duration = Duration::from_secs(4);

/// The window noted last; the app keeps one in its state.
#[derive(Default)]
pub struct FrontBeforeMenu(Mutex<Noted>);

#[derive(Default)]
struct Noted {
    window: Option<isize>,
    looked: Option<Instant>,
}

impl Noted {
    /// A look at `now` that found `in_front`; `None`: the menu's own window
    /// or a part of the system's shell, which leaves the window noted before.
    fn look(&mut self, now: Instant, in_front: Option<isize>) {
        let old = self
            .looked
            .is_none_or(|looked| now.saturating_duration_since(looked) > KEPT);
        if old {
            self.window = None;
        }
        self.looked = Some(now);
        self.window = in_front.or(self.window);
    }
}

impl FrontBeforeMenu {
    /// Notes the window in front, unless it is the taskbar's or another
    /// part of the system's shell, or the menu's own.
    pub fn note(&self) {
        let in_front = platform::window_worked_in();
        self.noted().look(Instant::now(), in_front);
    }

    fn noted(&self) -> std::sync::MutexGuard<'_, Noted> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Brings the window noted last to the front again, unless a window
    /// one works in is in front already.
    pub fn give_back(&self) {
        let noted = self.noted().window.take();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_noted_stays_under_the_menu_and_not_for_a_later_dictation() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut noted = Noted::default();
        noted.look(at(0), Some(1));
        // The menu opens, the offer passes to another dictation meanwhile.
        noted.look(at(25), None);
        noted.look(at(1_100), None);
        assert_eq!(noted.window, Some(1));
        // Longer open than a window is kept, looked at all the time.
        for ms in (1_200..9_000).step_by(1_000) {
            noted.look(at(ms), None);
        }
        assert_eq!(noted.window, Some(1));
        noted.look(at(9_100), Some(2));
        assert_eq!(noted.window, Some(2));
        // The next dictation's, whose menu is open already.
        noted.look(at(14_200), None);
        assert_eq!(noted.window, None);
    }
}
