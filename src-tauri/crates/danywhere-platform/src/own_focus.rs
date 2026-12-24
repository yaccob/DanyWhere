//! DanyWhere: whether the keyboard's focus is still in a window of
//! DanyWhere's own after the system told that window of a focus lost
//! (`danywhere_core::app_windows::WindowInFront::worked_in`).
//!
//! On X11 the key of a system-wide shortcut is a grab of the keyboard for as
//! long as it is held down, and GTK tells the window in front of a focus
//! lost then, as if the person had gone elsewhere: a dictation started or
//! ended with a key in the settings would go into no window of DanyWhere's.
//! The X server's own focus doesn't move with a grab, so it is asked. No
//! other system tells of a grab this way.

/// Whether a window told of a focus lost may have it all the same: on X11.
/// Not under Wayland, where DanyWhere's windows aren't the X server's and
/// asking it would start XWayland on some desktops.
pub fn may_be_kept() -> bool {
    #[cfg(target_os = "linux")]
    {
        !crate::utils::is_wayland()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// Whether the focus never left DanyWhere. Asks the X server, which answers
/// without any window; `false` where that can't be asked, and on every
/// system but X11.
pub fn kept() -> bool {
    #[cfg(target_os = "linux")]
    {
        may_be_kept() && x11::focus_is_ours().unwrap_or(false)
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(target_os = "linux")]
mod x11 {
    use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
    use x11rb::protocol::xproto::ConnectionExt as _;
    use x11rb::rust_connection::RustConnection;

    /// Whether the window with the X server's focus is one this process
    /// made, by the X-Resource extension: GTK gives the focus to a window of
    /// its own inside the one a person sees, which carries no process id.
    pub fn focus_is_ours() -> Option<bool> {
        let (conn, _) = RustConnection::connect(None).ok()?;
        let focus = conn.get_input_focus().ok()?.reply().ok()?.focus;
        // 0: no window has it, 1: whichever is under the pointer.
        if focus <= 1 {
            return Some(false);
        }
        let spec = ClientIdSpec {
            client: focus,
            mask: ClientIdMask::LOCAL_CLIENT_PID,
        };
        let ids = conn.res_query_client_ids(&[spec]).ok()?.reply().ok()?.ids;
        Some(ids.iter().any(|id| {
            id.spec.mask == ClientIdMask::LOCAL_CLIENT_PID
                && id.value.first() == Some(&std::process::id())
        }))
    }
}

#[cfg(test)]
mod tests {
    /// Against a real X server, with a window of this process: the focus
    /// stays its own while a grabbed key is down, though the server tells the
    /// window of a focus lost, and is another's once it went elsewhere. Run
    /// with an X server, such as
    /// `xvfb-run -a cargo test -p danywhere-platform --lib own_focus::tests -- --include-ignored`.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "needs an X server"]
    fn a_grabbed_key_held_down_leaves_the_focus_where_it_is() {
        use x11rb::connection::Connection as _;
        use x11rb::protocol::xproto::{
            ConnectionExt as _, CreateWindowAux, EventMask, GrabMode, InputFocus, NotifyMode,
            WindowClass,
        };
        use x11rb::protocol::Event;
        use x11rb::rust_connection::RustConnection;
        use x11rb::{COPY_DEPTH_FROM_PARENT, CURRENT_TIME, NONE};

        let (conn, screen) = RustConnection::connect(None).expect("an X server (DISPLAY)");
        // The window's next event `wanted` says yes to.
        let heard = |wanted: &dyn Fn(&Event) -> bool| {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
            while std::time::Instant::now() < until {
                match conn.poll_for_event().unwrap() {
                    Some(event) if wanted(&event) => return,
                    Some(_) => {}
                    None => std::thread::sleep(std::time::Duration::from_millis(5)),
                }
            }
            panic!("the window never heard of it");
        };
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
                .event_mask(EventMask::FOCUS_CHANGE | EventMask::STRUCTURE_NOTIFY),
        )
        .unwrap();
        conn.map_window(window).unwrap();
        conn.flush().unwrap();
        heard(&|event| matches!(event, Event::MapNotify(_)));
        conn.set_input_focus(InputFocus::PARENT, window, CURRENT_TIME)
            .unwrap();
        conn.get_input_focus().unwrap().reply().unwrap();
        assert_eq!(super::x11::focus_is_ours(), Some(true));

        // Another connection takes the keyboard, as the X server does for
        // global-hotkey while a shortcut's key is down.
        let (keys, _) = RustConnection::connect(None).unwrap();
        keys.grab_keyboard(false, root, CURRENT_TIME, GrabMode::ASYNC, GrabMode::ASYNC)
            .unwrap()
            .reply()
            .unwrap();
        heard(&|event| matches!(event, Event::FocusOut(out) if out.mode == NotifyMode::GRAB));
        assert_eq!(super::x11::focus_is_ours(), Some(true), "the key is down");
        keys.ungrab_keyboard(CURRENT_TIME).unwrap().check().unwrap();
        conn.set_input_focus(InputFocus::NONE, NONE, CURRENT_TIME)
            .unwrap();
        conn.get_input_focus().unwrap().reply().unwrap();
        assert_eq!(
            super::x11::focus_is_ours(),
            Some(false),
            "it went elsewhere"
        );
    }

    /// No other system tells a window of a focus lost while a key is held.
    #[cfg(not(target_os = "linux"))]
    #[test]
    fn without_x11_a_focus_lost_is_lost() {
        assert!(!super::may_be_kept() && !super::kept());
    }
}
