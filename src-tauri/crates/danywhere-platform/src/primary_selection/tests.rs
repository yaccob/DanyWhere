//! "Add Selected Text" against a real X server: another program (`xclip`)
//! selects, DanyWhere reads through the reader a press uses
//! (`RequestedSelection`), and the paste's saving reads the same way.
//!
//! They take the session's primary selection, so they are `ignore`d and run
//! only in a display of their own, one at a time:
//!
//! ```text
//! xvfb-run -a -s -noreset cargo test -p danywhere-platform --lib primary_selection::tests::x11 -- --include-ignored --test-threads=1
//! ```
//!
//! (`xclip` is needed.) Without an X server they fail, never pass.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use danywhere_core::selection_request::primary::READ_LIMIT;
use danywhere_core::selection_request::{NoSelection, SelectionAnswer, SelectionOnRequest};

use crate::selected_text::RequestedSelection;

/// A press of "Add Selected Text", as the app makes it.
fn press() -> SelectionAnswer {
    RequestedSelection::new(None).read_now(&[], false, &|| {})
}

fn text_of(answer: &SelectionAnswer) -> Option<&str> {
    match answer {
        SelectionAnswer::Text(piece) => Some(piece.text.as_str()),
        SelectionAnswer::None(_) => None,
    }
}

mod x11 {
    use super::*;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        AtomEnum, ConnectionExt as _, CreateWindowAux, PropMode, WindowClass,
    };
    use x11rb::rust_connection::RustConnection;
    use x11rb::wrapper::ConnectionExt as _;
    use x11rb::{CURRENT_TIME, NONE};

    /// Selects `text` in `xclip`, a program of its own that stays the
    /// primary selection's owner until another one takes it.
    fn xclip_selects(text: &str) {
        let mut child = Command::new("xclip")
            .args(["-selection", "primary", "-i"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("xclip is there");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
        let deadline = Instant::now() + Duration::from_secs(2);
        while xclip_reads().as_deref() != Some(text) {
            assert!(Instant::now() < deadline, "xclip never owned PRIMARY");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn xclip_reads() -> Option<String> {
        let out = Command::new("xclip")
            .args(["-selection", "primary", "-o"])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn connect() -> (RustConnection, u32) {
        let (conn, screen) = RustConnection::connect(None).expect("an X server");
        let root = conn.setup().roots[screen].root;
        (conn, root)
    }

    fn atom(conn: &RustConnection, name: &str) -> u32 {
        conn.intern_atom(false, name.as_bytes())
            .unwrap()
            .reply()
            .unwrap()
            .atom
    }

    /// Nobody owns PRIMARY, and the root names no window in front.
    fn fresh() {
        let (conn, root) = connect();
        conn.set_selection_owner(NONE, AtomEnum::PRIMARY.into(), CURRENT_TIME)
            .unwrap();
        conn.delete_property(root, atom(&conn, "_NET_ACTIVE_WINDOW"))
            .unwrap();
        conn.sync().unwrap();
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn another_program_selects_and_danywhere_reads_it_whole() {
        fresh();
        let text = "  Zwei Zeilen,\nmit Umlauten: äöü ✓  ";
        xclip_selects(text);
        let answer = press();
        assert_eq!(text_of(&answer), Some(text));
        // Without a window manager nothing names xclip's window.
        let SelectionAnswer::Text(piece) = answer else {
            unreachable!()
        };
        assert_eq!((piece.app_name, piece.window_title), (None, None));
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn a_large_selection_comes_whole() {
        fresh();
        let text: String = "Ein langer Absatz. ".repeat(60_000);
        xclip_selects(&text);
        assert_eq!(text_of(&press()), Some(text.as_str()));
    }

    // The owner's window is the window in front, as a window manager says
    // it: its class names the application and its title the window. Its
    // process is told by the X server, since xclip sets no _NET_WM_PID.
    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn the_application_in_front_is_named_with_its_title() {
        fresh();
        xclip_selects("aus dem Terminal");
        let (conn, root) = connect();
        let owner = conn
            .get_selection_owner(AtomEnum::PRIMARY.into())
            .unwrap()
            .reply()
            .unwrap()
            .owner;
        conn.change_property8(
            PropMode::REPLACE,
            owner,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            b"xterm\0XTerm\0",
        )
        .unwrap();
        let utf8 = atom(&conn, "UTF8_STRING");
        conn.change_property8(
            PropMode::REPLACE,
            owner,
            atom(&conn, "_NET_WM_NAME"),
            utf8,
            "~/notizen – bash".as_bytes(),
        )
        .unwrap();
        conn.change_property32(
            PropMode::REPLACE,
            root,
            atom(&conn, "_NET_ACTIVE_WINDOW"),
            AtomEnum::WINDOW,
            &[owner],
        )
        .unwrap();
        conn.sync().unwrap();

        let SelectionAnswer::Text(piece) = press() else {
            panic!("no text")
        };
        assert_eq!(piece.text, "aus dem Terminal");
        assert_eq!(piece.app_name.as_deref(), Some("XTerm"));
        assert_eq!(piece.app_id.as_deref(), Some("xterm"));
        assert_eq!(piece.window_title.as_deref(), Some("~/notizen – bash"));

        // Excluded, the same selection gives nothing.
        let excluded =
            RequestedSelection::new(None).read_now(&["XTerm".to_string()], false, &|| {});
        assert_eq!(excluded, SelectionAnswer::None(NoSelection::ExcludedApp));
        fresh();
    }

    // Point 2: what DanyWhere put there for Shift+Insert is no selection;
    // what another program selects afterwards is.
    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn danywheres_own_transcript_is_nothing_selected() {
        fresh();
        crate::primary_selection::write("Das Diktat für Shift+Insert").unwrap();
        assert_eq!(press(), SelectionAnswer::None(NoSelection::NothingSelected));
        xclip_selects("danach markiert");
        assert_eq!(text_of(&press()), Some("danach markiert"));
    }

    // Point 2 with the paste's own way: the earlier selection, saved and
    // put back by DanyWhere around a Shift+Insert, was DanyWhere's write.
    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn the_selection_danywhere_put_back_is_nothing_selected() {
        fresh();
        xclip_selects("vorher markiert");
        let saved = crate::primary_selection::read();
        assert_eq!(saved.as_deref(), Some("vorher markiert"));
        crate::primary_selection::write("Das Diktat").unwrap();
        crate::primary_selection::restore(saved);
        assert_eq!(xclip_reads().as_deref(), Some("vorher markiert"));
        assert_eq!(press(), SelectionAnswer::None(NoSelection::NothingSelected));
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip"]
    fn nobody_owning_it_is_nothing_selected() {
        fresh();
        assert_eq!(press(), SelectionAnswer::None(NoSelection::NothingSelected));
    }

    // Acceptance 2: an owner that never hands its text over costs the
    // limit at most, for a press and for the paste's saving alike.
    #[test]
    #[ignore = "needs an X server of its own"]
    fn an_owner_that_does_not_answer_costs_the_limit_at_most() {
        fresh();
        let (conn, root) = connect();
        let window = conn.generate_id().unwrap();
        conn.create_window(
            0,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_ONLY,
            0,
            &CreateWindowAux::new(),
        )
        .unwrap();
        conn.set_selection_owner(window, AtomEnum::PRIMARY.into(), CURRENT_TIME)
            .unwrap();
        conn.sync().unwrap();
        // `conn` owns PRIMARY and never reads its requests.

        let started = Instant::now();
        let answer = press();
        let took = started.elapsed();
        assert_eq!(answer, SelectionAnswer::None(NoSelection::NotGivenAway));
        assert!(took >= READ_LIMIT / 2, "gave up after {took:?}");
        assert!(
            took < READ_LIMIT + Duration::from_millis(300),
            "took {took:?}"
        );

        let started = Instant::now();
        assert_eq!(crate::primary_selection::read(), None);
        let took = started.elapsed();
        assert!(
            took < READ_LIMIT + Duration::from_millis(300),
            "took {took:?}"
        );
        drop(conn);
        fresh();
    }
}

/// The same against a headless Wayland compositor with the data-control
/// protocol (`sway` with `WLR_BACKENDS=headless`), where `wl-copy` is the
/// other program and DanyWhere reads without a window of its own:
///
/// ```text
/// WAYLAND_DISPLAY=<the compositor's> cargo test -p danywhere-platform --lib primary_selection::tests::wayland -- --include-ignored --test-threads=1
/// ```
mod wayland {
    use super::*;

    /// Selects `text` in `wl-copy`, which stays the owner in the
    /// background; with `--clear`, empties the primary selection.
    fn wl_copy(args: &[&str], text: &str) {
        let mut child = Command::new("wl-copy")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("wl-copy is there");
        child
            .stdin
            .take()
            .unwrap()
            .write_all(text.as_bytes())
            .unwrap();
        assert!(child.wait().unwrap().success());
        std::thread::sleep(Duration::from_millis(100));
    }

    fn selects(text: &str) {
        wl_copy(&["--primary"], text);
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn another_program_selects_and_danywhere_reads_it_whole() {
        let text = "  Wayland,\nzweite Zeile: äöü ✓  ";
        selects(text);
        let SelectionAnswer::Text(piece) = press() else {
            panic!("no text")
        };
        assert_eq!(piece.text, text);
        // Wayland names no owner.
        assert_eq!((piece.app_name, piece.window_title), (None, None));
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn danywheres_own_transcript_is_nothing_selected() {
        crate::primary_selection::write("Das Diktat unter Wayland").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(press(), SelectionAnswer::None(NoSelection::NothingSelected));
        selects("danach markiert");
        assert_eq!(text_of(&press()), Some("danach markiert"));
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control and wl-clipboard"]
    fn an_empty_primary_selection_is_nothing_selected() {
        wl_copy(&["--primary", "--clear"], "");
        assert_eq!(press(), SelectionAnswer::None(NoSelection::NothingSelected));
    }
}
