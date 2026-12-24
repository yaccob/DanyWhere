//! DanyWhere: the symbols of the keyboard's keys as the X server lists them,
//! XWayland's on Wayland, for `danywhere_core::key_combo::pressed_keys`: the
//! very list global-hotkey looks a shortcut's key up in. macOS and Windows
//! have none.

use danywhere_core::key_combo::pressed_keys::{Keymap, SystemKeymap};

/// The X server's keyboard. Reading it waits for the server: not on the main
/// thread.
pub struct XKeymap;

impl SystemKeymap for XKeymap {
    #[cfg(target_os = "linux")]
    fn keymap(&self) -> Option<Keymap> {
        read()
            .inspect_err(|e| log::info!("Can't read the keyboard's symbols: {e}"))
            .ok()
    }

    #[cfg(not(target_os = "linux"))]
    fn keymap(&self) -> Option<Keymap> {
        None
    }
}

#[cfg(target_os = "linux")]
fn read() -> Result<Keymap, Box<dyn std::error::Error>> {
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xproto::ConnectionExt as _;

    let (conn, _) = x11rb::connect(None)?;
    let (first, last) = (conn.setup().min_keycode, conn.setup().max_keycode);
    let mapping = conn
        .get_keyboard_mapping(first, last - first + 1)?
        .reply()?;
    Ok(Keymap {
        first_code: first,
        per_code: usize::from(mapping.keysyms_per_keycode),
        symbols: mapping.keysyms,
    })
}
