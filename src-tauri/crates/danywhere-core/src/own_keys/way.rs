//! The ways a key DanyWhere sends leaves the app, and which of DanyWhere's
//! shortcuts hear it on each way (see the module `own_keys`).

use super::Reach;
use crate::append_text::KeyPlatform;
use crate::settings::KeyboardImplementation;

/// A way a key press leaves the app: the Linux tools the paste keys take
/// (`danywhere_platform::clipboard::linux_tools`), and Enigo, the only way
/// on macOS and Windows and the last one on Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KeyWay {
    /// The Wayland virtual-keyboard protocol: the compositor hands the key
    /// to the window with the keyboard focus, Wayland's or XWayland's.
    Wtype,
    /// A uinput device of its own for each run: the key comes through the
    /// kernel as a keyboard's.
    Dotool,
    /// The uinput device of the daemon ydotoold.
    Ydotool,
    /// X11's XTest, as the X server's own key.
    Xdotool,
    /// Enigo: XTest on Linux (the crate is built with X11 only), so under
    /// Wayland only XWayland's windows get it; `SendInput` on Windows,
    /// `CGEvent` on macOS.
    Enigo,
}

impl KeyWay {
    /// Whether the key comes through an input device of the kernel
    /// (`/dev/input`, through uinput), where handy-keys on Linux reads every
    /// keyboard and so hears it as a key the person pressed.
    pub fn through_input_device(self) -> bool {
        matches!(self, KeyWay::Dotool | KeyWay::Ydotool)
    }
}

impl Reach {
    /// The reach of a key that goes out by the first of `ways` that takes
    /// it, while `implementation` holds the shortcuts on `platform`: as
    /// [`Reach::of`], except that handy-keys on Linux, which reads every
    /// keyboard's device and so never hears Enigo, wtype or xdotool, hears
    /// a key that comes through a uinput device (dotool, ydotool). Which
    /// way takes the key is known only once the ways before it failed, so
    /// a list with such a way counts as [`Reach::Taken`]: the shortcuts on
    /// the key step aside for it, which costs nothing where a way the
    /// listener doesn't hear takes it after all.
    ///
    /// Tauri's plugin takes the key on every way it hears (X11's grab: the
    /// X server's keys, XTest's and uinput's alike) and steps aside anyway;
    /// on macOS and Windows only Enigo goes.
    pub fn of_ways(
        implementation: KeyboardImplementation,
        platform: KeyPlatform,
        ways: &[KeyWay],
    ) -> Self {
        let reads_devices =
            implementation == KeyboardImplementation::HandyKeys && platform == KeyPlatform::Linux;
        match Reach::of(implementation, platform) {
            Reach::Unheard
                if reads_devices && ways.iter().any(|way| way.through_input_device()) =>
            {
                Reach::Taken
            }
            reach => reach,
        }
    }
}
