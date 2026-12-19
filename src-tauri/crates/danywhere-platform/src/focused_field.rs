//! The field that has the keyboard focus, as "Forward typed keys" asks it
//! (`danywhere_core::typed_keys::FocusedField`, and Windows' gate,
//! `danywhere_core::typed_keys::gate`): does it take a password?
//!
//! Linux reads it through the desktop's accessibility service, AT-SPI, on
//! X11 and Wayland alike ([`atspi`]): the object that took the focus last
//! (its focus events), its role and states, and whether its window is the
//! active one; and whether the screen is locked. Only a focused object of
//! the active window that is no password field and no terminal (whose
//! password prompts AT-SPI doesn't tell) counts as no secret; anything else
//! is a secret or unknown, and nothing is held ([`look_of`]). An application
//! that doesn't speak AT-SPI (Chromium and Electron without it switched on)
//! leaves the focus unknown.
//!
//! Windows looks at it ([`look_now`]): a classic `Edit`'s own style first,
//! which asks the other program nothing, then UI Automation's `IsPassword`,
//! which may take long, so the caller looks on a thread of its own. A look
//! names the window in front only where the same window was in front before
//! and after it. A terminal, a remote desktop or a virtual machine in front
//! knows nothing (`danywhere_core::typed_keys::keys_go_beyond`): their keys
//! go on past any field a look can see. Elsewhere a look knows nothing.
//!
//! macOS needs none: Secure Input keeps a password's keys from every
//! listener.

#[cfg(target_os = "linux")]
pub mod atspi;

use std::sync::Arc;

#[cfg(windows)]
use danywhere_core::typed_keys::{asks_automation, field_of, keys_go_beyond};
use danywhere_core::typed_keys::{FieldLook, FocusedField, Look};

/// The focused field as this system tells it, and word of when it may have
/// changed.
pub trait WatchedField: FocusedField {
    /// `call` runs whenever the focus may have changed, on a thread of the
    /// reader's.
    fn on_change(&self, call: Box<dyn Fn() + Send + Sync>);
}

#[cfg(target_os = "linux")]
impl WatchedField for atspi::AtSpiFocus {
    fn on_change(&self, call: Box<dyn Fn() + Send + Sync>) {
        atspi::AtSpiFocus::on_change(self, call);
    }
}

/// This system's reading, started: Linux's through AT-SPI; none elsewhere
/// (macOS's Secure Input keeps a password's keys from DanyWhere itself).
pub fn system() -> Option<Arc<dyn WatchedField>> {
    #[cfg(target_os = "linux")]
    {
        Some(atspi::AtSpiFocus::start() as Arc<dyn WatchedField>)
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// Whether the focused field can be read here: on Linux, whether the
/// accessibility bus answers; elsewhere the question doesn't arise.
pub fn readable() -> bool {
    #[cfg(target_os = "linux")]
    {
        atspi::readable()
    }
    #[cfg(not(target_os = "linux"))]
    {
        true
    }
}

/// AT-SPI's roles and states this reading needs (`AtspiRole`,
/// `AtspiStateType` of at-spi2-core).
pub mod atspi_ids {
    pub const ROLE_ALERT: u32 = 2;
    pub const ROLE_DIALOG: u32 = 16;
    pub const ROLE_FILE_CHOOSER: u32 = 19;
    pub const ROLE_FRAME: u32 = 23;
    pub const ROLE_PASSWORD_TEXT: u32 = 40;
    pub const ROLE_TERMINAL: u32 = 60;
    pub const ROLE_WINDOW: u32 = 69;
    pub const STATE_ACTIVE: u32 = 1;
    pub const STATE_DEFUNCT: u32 = 6;
    pub const STATE_FOCUSED: u32 = 12;

    /// Whether a role is one of a window's.
    pub fn is_window(role: u32) -> bool {
        matches!(
            role,
            ROLE_ALERT | ROLE_DIALOG | ROLE_FILE_CHOOSER | ROLE_FRAME | ROLE_WINDOW
        )
    }

    /// Whether `state` is set in AT-SPI's state set (two words of 32 bits).
    pub fn has(states: &[u32], state: u32) -> bool {
        states
            .get((state / 32) as usize)
            .is_some_and(|word| word & (1 << (state % 32)) != 0)
    }
}

/// What was read of the focused object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusFacts {
    pub role: u32,
    pub states: Vec<u32>,
    /// Whether the window it lies in is the active one; `None` where no
    /// window was found above it.
    pub window_active: Option<bool>,
}

/// What was read, for [`look_of`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Facts {
    /// The screen is locked (`Some(true)`), isn't, or nobody said.
    pub locked: Option<bool>,
    /// The object that took the focus last, if any answered.
    pub focus: Option<FocusFacts>,
}

/// The rule: a locked screen and a password field are secrets; a field
/// counts as none only where it still has the focus, in the active window,
/// and is no terminal. Anything else is unknown.
pub fn look_of(facts: &Facts) -> FieldLook {
    use atspi_ids::*;
    if facts.locked == Some(true) {
        return FieldLook::Secret;
    }
    let Some(focus) = &facts.focus else {
        return FieldLook::Unknown;
    };
    if focus.role == ROLE_PASSWORD_TEXT {
        return FieldLook::Secret;
    }
    if focus.role == ROLE_TERMINAL
        || has(&focus.states, STATE_DEFUNCT)
        || !has(&focus.states, STATE_FOCUSED)
        || focus.window_active != Some(true)
    {
        return FieldLook::Unknown;
    }
    FieldLook::NotSecret
}

#[cfg(test)]
mod tests;

/// Looks once at the window in front and its focused field.
pub fn look_now() -> Look {
    #[cfg(windows)]
    {
        windows_look::look()
    }
    #[cfg(not(windows))]
    {
        Look {
            window: None,
            field: FieldLook::Unknown,
        }
    }
}

#[cfg(windows)]
mod windows_look {
    use super::*;
    use crate::selected_text::edit_range::is_edit_class;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongPtrW,
        GetWindowThreadProcessId, GUITHREADINFO, GWL_STYLE,
    };

    /// `ES_PASSWORD`, an `Edit`'s style that hides what is typed.
    const ES_PASSWORD: isize = 0x20;

    pub(super) fn look() -> Look {
        // SAFETY: no arguments; a null handle means no window in front.
        let front = unsafe { GetForegroundWindow() };
        if front.is_invalid() {
            return Look {
                window: None,
                field: FieldLook::Unknown,
            };
        }
        if beyond_a_look(front) {
            return Look {
                window: None,
                field: FieldLook::Unknown,
            };
        }
        let classic = classic_password(front);
        let automation = if asks_automation(classic) {
            crate::selected_text::uia::focused_is_password(front)
        } else {
            None
        };
        // SAFETY: as above.
        let still = unsafe { GetForegroundWindow() } == front;
        Look {
            window: still.then_some(front.0 as isize),
            field: field_of(classic, automation),
        }
    }

    /// Whether `front` is a terminal, a remote desktop or a virtual
    /// machine, by its program and its class.
    fn beyond_a_look(front: HWND) -> bool {
        // SAFETY: a window handle that may be gone, which these calls
        // answer with a failure; a buffer of the size said.
        let (pid, class) = unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(front, Some(&mut pid));
            let mut class = [0u16; 128];
            let length = GetClassNameW(front, &mut class).max(0) as usize;
            (pid, String::from_utf16_lossy(&class[..length]))
        };
        let exe = crate::selected_text::uia::exe_of(pid).unwrap_or_default();
        keys_go_beyond(&exe, &class)
    }

    /// Whether the classic `Edit` with the focus in `front`'s thread hides
    /// what is typed; `None` where the focus is no classic `Edit`.
    fn classic_password(front: HWND) -> Option<bool> {
        // SAFETY: Win32 calls on a window handle that may be gone, which
        // they answer with a failure; the structure is as large as said.
        let focus = unsafe {
            let thread = GetWindowThreadProcessId(front, None);
            if thread == 0 {
                return None;
            }
            let mut info = GUITHREADINFO {
                cbSize: std::mem::size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            GetGUIThreadInfo(thread, &mut info).ok()?;
            info.hwndFocus
        };
        classic_of(focus)
    }

    /// Whether `focus`, a classic `Edit`, hides what is typed; `None` for
    /// any other window.
    pub(super) fn classic_of(focus: HWND) -> Option<bool> {
        if focus.is_invalid() {
            return None;
        }
        // SAFETY: as above.
        unsafe {
            let mut class = [0u16; 64];
            let length = GetClassNameW(focus, &mut class);
            if length <= 0 {
                return None;
            }
            let class = String::from_utf16_lossy(&class[..length as usize]);
            if !is_edit_class(&class) {
                return None;
            }
            Some(GetWindowLongPtrW(focus, GWL_STYLE) & ES_PASSWORD != 0)
        }
    }
}

#[cfg(test)]
mod look_tests {
    use super::*;

    /// A classic field's own style says it, without asking its program,
    /// and quickly; another window says nothing. On Windows only, with
    /// windows of the test's own; the times go to the output.
    #[cfg(windows)]
    #[test]
    fn a_classic_password_field_is_told_by_its_style() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, ES_PASSWORD, WINDOW_EX_STYLE, WINDOW_STYLE,
            WS_OVERLAPPEDWINDOW,
        };
        // SAFETY: windows of this thread, destroyed at the end.
        unsafe {
            let make = |class, style: u32| {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    class,
                    w!(""),
                    WS_OVERLAPPEDWINDOW | WINDOW_STYLE(style),
                    0,
                    0,
                    200,
                    100,
                    None,
                    None,
                    None,
                    None,
                )
                .expect("a window")
            };
            let password = make(w!("Edit"), ES_PASSWORD as u32);
            let plain = make(w!("Edit"), 0);
            let other = make(w!("Static"), 0);
            let began = std::time::Instant::now();
            assert_eq!(windows_look::classic_of(password), Some(true));
            println!("classic look: {:?}", began.elapsed());
            assert_eq!(windows_look::classic_of(plain), Some(false));
            assert_eq!(windows_look::classic_of(other), None);
            for window in [password, plain, other] {
                let _ = DestroyWindow(window);
            }
        }
    }

    /// What one whole look takes here, whatever is in front: printed, never
    /// judged, since the runner's desktop decides what is there.
    #[cfg(windows)]
    #[test]
    fn a_whole_look_is_timed() {
        for _ in 0..3 {
            let began = std::time::Instant::now();
            let look = look_now();
            println!("look: {:?} in {:?}", look.field, began.elapsed());
        }
    }

    /// Where nothing is looked at, nothing is known, and nothing is held.
    #[cfg(not(windows))]
    #[test]
    fn elsewhere_a_look_knows_nothing() {
        let look = look_now();
        assert_eq!(look.window, None);
        assert_eq!(look.field, FieldLook::Unknown);
        assert_eq!(
            danywhere_core::typed_keys::open_until(look, std::time::Instant::now()),
            None
        );
    }
}
