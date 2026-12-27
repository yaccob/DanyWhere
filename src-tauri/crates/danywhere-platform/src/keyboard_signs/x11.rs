//! Linux's side of [`super`]: what the X server's symbols say, and the thread
//! that waits for another keyboard or layout.

use danywhere_core::key_combo::key_labels::{KeySign, Keyboard, Layout};
use danywhere_core::key_combo::pressed_keys::{x_key_code, Keymap};
use xkeysym::Keysym;

use super::PC_PLACES;

/// The accents of the dead keys, which are no characters to X:
/// `dead_grave` and those after it.
const DEAD: [char; 13] = [
    '`', '´', '^', '~', '¯', '˘', '˙', '¨', '°', '˝', 'ˇ', '¸', '˛',
];
const DEAD_GRAVE: u32 = 0xfe50;

/// The character of an X symbol, a dead key's accent by itself.
fn character(symbol: u32) -> Option<char> {
    symbol
        .checked_sub(DEAD_GRAVE)
        .and_then(|dead| DEAD.get(dead as usize).copied())
        .or_else(|| Keysym::new(symbol).key_char())
}

/// What the keys say in the layout `group` of the list, counted from 0: the
/// list has the first two layouts' plain and shifted symbols in its first
/// four columns, and the first one's again where there is no second.
fn signs(keymap: &Keymap, group: usize) -> Layout {
    let sign = |place: &str| {
        let symbols = keymap.of(x_key_code(place)?)?;
        let said = |column: usize| character(*symbols.get(column)?);
        Some(KeySign {
            plain: said(2 * group)?,
            shifted: said(2 * group + 1),
            virtual_key: 0,
        })
    };
    Layout(
        PC_PLACES
            .iter()
            .filter_map(|place| Some((*place, sign(place)?)))
            .collect(),
    )
}

/// The keyboard with the layout `group` in use. A third or fourth layout
/// lies where the list doesn't say, so nothing is known then.
fn keyboard(keymap: Keymap, group: usize) -> Option<Keyboard> {
    let other = match group {
        0 => 1,
        1 => 0,
        _ => return None,
    };
    Some(Keyboard {
        layouts: vec![signs(&keymap, group), signs(&keymap, other)],
        keymap: Some(keymap),
    })
}

#[cfg(target_os = "linux")]
pub(super) use system::follow;

#[cfg(target_os = "linux")]
mod system {
    use super::keyboard;
    use danywhere_core::key_combo::key_labels::Keyboard;
    use std::borrow::Cow;
    use x11rb::connection::Connection as _;
    use x11rb::protocol::xkb::{
        ConnectionExt as _, EventType, MapPart, NKNDetail, SelectEventsAux,
        SelectEventsAuxNewKeyboardNotify, SelectEventsAuxStateNotify, SelectEventsRequest,
        StatePart, ID,
    };
    use x11rb::protocol::Event;
    use x11rb::rust_connection::RustConnection;

    type Failure = Box<dyn std::error::Error>;

    pub(in super::super) fn follow(hears: &dyn Fn(Option<Keyboard>)) {
        if let Err(e) = wait(hears) {
            log::info!("The X server doesn't tell the keyboard's layout: {e}");
            // What was read before may be another keyboard's by now.
            hears(None);
        }
    }

    /// Tells the keyboard now and at each change until the connection ends.
    fn wait(hears: &dyn Fn(Option<Keyboard>)) -> Result<(), Failure> {
        let (conn, _) = x11rb::connect(None)?;
        // Which layout is in use only XKB tells; without it, the first is.
        let xkb = follow_with_xkb(&conn)
            .inspect_err(|e| log::info!("The X server doesn't tell the layout in use: {e}"))
            .is_ok();
        hears(read(&conn, xkb)?);
        loop {
            // Without XKB every client hears of another list of symbols.
            let changed = matches!(
                conn.wait_for_event()?,
                Event::MappingNotify(_)
                    | Event::XkbStateNotify(_)
                    | Event::XkbNewKeyboardNotify(_)
                    | Event::XkbMapNotify(_)
            );
            if changed {
                hears(read(&conn, xkb)?);
            }
        }
    }

    /// Asks to hear of another list of symbols and of another layout of it in
    /// use.
    fn follow_with_xkb(conn: &RustConnection) -> Result<(), Failure> {
        conn.xkb_use_extension(1, 0)?.reply()?;
        let asked = events();
        conn.xkb_select_events(
            asked.device_spec,
            asked.clear,
            asked.select_all,
            asked.affect_map,
            asked.map,
            &asked.details,
        )?
        .check()?;
        Ok(())
    }

    /// The events asked for. The list of symbols is among them, since a
    /// client that uses XKB is told of another one only where it asks: a
    /// session may set up the person's layouts after DanyWhere has started.
    pub(super) fn events() -> SelectEventsRequest<'static> {
        // Not of the modifiers, which would be each press of one.
        let state = SelectEventsAuxStateNotify {
            affect_state: StatePart::GROUP_LOCK,
            state_details: StatePart::GROUP_LOCK,
        };
        SelectEventsRequest {
            device_spec: ID::USE_CORE_KBD.into(),
            clear: EventType::from(0u16),
            // `MapNotify` has no details of its own but the parts below.
            select_all: EventType::MAP_NOTIFY,
            affect_map: MapPart::KEY_SYMS,
            map: MapPart::KEY_SYMS,
            details: Cow::Owned(
                SelectEventsAux::new()
                    .new_keyboard_notify(SelectEventsAuxNewKeyboardNotify {
                        affect_new_keyboard: NKNDetail::KEYCODES,
                        new_keyboard_details: NKNDetail::KEYCODES,
                    })
                    .state_notify(state),
            ),
        }
    }

    fn read(conn: &RustConnection, xkb: bool) -> Result<Option<Keyboard>, Failure> {
        let keymap = crate::keymap::read_from(conn)?;
        let group = if xkb {
            let state = conn.xkb_get_state(ID::USE_CORE_KBD.into())?.reply()?;
            usize::from(u8::from(state.locked_group))
        } else {
            0
        };
        Ok(keyboard(keymap, group))
    }
}

#[cfg(test)]
#[path = "x11_tests.rs"]
mod tests;
