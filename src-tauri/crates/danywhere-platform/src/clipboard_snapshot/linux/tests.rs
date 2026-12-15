//! Round trips through a real X server and a real Wayland compositor: what
//! another program put on the clipboard is read, the dictation replaces it,
//! and after the put-back the clipboard offers the same targets with the
//! same bytes, as `xclip` and `wl-paste` read them, each a program of its
//! own.
//!
//! They take the session's clipboard, so they are `ignore`d and run only in
//! a display of their own, one at a time:
//!
//! ```text
//! xvfb-run -a cargo test -p danywhere-platform --lib clipboard_snapshot::linux::tests::x11 -- --include-ignored --test-threads=1
//! WAYLAND_DISPLAY=<a headless compositor's> cargo test -p danywhere-platform --lib clipboard_snapshot::linux::tests::wayland -- --include-ignored --test-threads=1
//! ```
//!
//! (`xclip` for X11, `wl-copy` and `wl-paste` and a compositor with the
//! data-control protocol, such as `sway` with `WLR_BACKENDS=headless`, for
//! Wayland.) Without them they fail, never pass.

use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::super::bounded::read_within;
use super::super::linux_targets::{
    dictation_offers, keep_target, offers_of, Offer, KDE_PASSWORD_HINT, KDE_SECRET,
};
use super::super::{ClipboardSnapshot, Limits, LIMITS};

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner())
}

fn offer(target: &str, data: &[u8]) -> Offer {
    Offer {
        target: target.into(),
        kind: target.into(),
        format: 8,
        data: data.to_vec(),
    }
}

/// Bytes that are neither text nor short, the same on every run.
fn noise(len: usize) -> Vec<u8> {
    let mut state = 0x2545_f491_4f6c_dd1du64;
    (0..len)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 24) as u8
        })
        .collect()
}

/// Runs `program` with `args`, `input` on its standard input; its output
/// when it succeeded. A program that is given input stays in the
/// background as the clipboard's owner, so its output isn't waited for.
fn run(program: &str, args: &[&str], input: Option<&[u8]>) -> Option<Vec<u8>> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(if input.is_some() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stderr(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| panic!("{program} isn't there: {e}"));
    if let Some(input) = input {
        child.stdin.take().unwrap().write_all(input).unwrap();
    }
    let output = child.wait_with_output().unwrap();
    output.status.success().then_some(output.stdout)
}

/// What a dictation leaves on the clipboard while it is inserted.
const DICTATION: &str = "Hallo Welt, das ist das Diktat";

mod x11 {
    use super::super::x11;
    use super::*;

    fn xclip_out(target: &str) -> Option<Vec<u8>> {
        run(
            "xclip",
            &["-selection", "clipboard", "-o", "-t", target],
            None,
        )
    }

    /// Puts `data` on the clipboard as `target` with `xclip`, a program
    /// of its own that stays the owner until another one takes it.
    fn xclip_in(target: &str, data: &[u8]) {
        run(
            "xclip",
            &["-selection", "clipboard", "-i", "-t", target],
            Some(data),
        )
        .expect("xclip -i");
        wait_until(|| xclip_out(target).is_some(), "xclip to own the clipboard");
    }

    fn targets() -> Vec<String> {
        xclip_out("TARGETS")
            .map(|out| {
                String::from_utf8_lossy(&out)
                    .lines()
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The clipboard as `xclip` reads it: every target that is data, in
    /// order, with its bytes.
    fn board() -> Vec<(String, Vec<u8>)> {
        targets()
            .into_iter()
            .filter(|t| keep_target(t))
            .map(|t| {
                let data = xclip_out(&t).unwrap_or_else(|| panic!("xclip couldn't read {t}"));
                (t, data)
            })
            .collect()
    }

    fn capture() -> Option<ClipboardSnapshot> {
        read_within(LIMITS, x11::capture)
    }

    fn write_back(snapshot: &ClipboardSnapshot) {
        if snapshot.is_empty() {
            x11::clear().unwrap();
        } else {
            x11::serve(offers_of(snapshot)).unwrap();
        }
    }

    /// Saves what the clipboard holds, puts a dictation there, puts the
    /// save back, and compares the clipboard before and after.
    fn round_trip(label: &str) -> ClipboardSnapshot {
        let before = board();
        let started = Instant::now();
        let snapshot = capture().unwrap_or_else(|| panic!("{label}: nothing saved"));
        let saved_in = started.elapsed();

        let started = Instant::now();
        x11::serve(dictation_offers(DICTATION, true)).unwrap();
        let written_in = started.elapsed();
        assert_eq!(
            xclip_out("UTF8_STRING").as_deref(),
            Some(DICTATION.as_bytes()),
            "{label}"
        );
        assert_eq!(
            xclip_out(KDE_PASSWORD_HINT).as_deref(),
            Some(KDE_SECRET),
            "{label}"
        );

        let started = Instant::now();
        write_back(&snapshot);
        let put_back_in = started.elapsed();
        let after = board();
        println!(
            "{label}: saved in {saved_in:?}, dictation written in {written_in:?}, put back in {put_back_in:?}"
        );
        assert_eq!(
            after.iter().map(|(t, _)| t).collect::<Vec<_>>(),
            before.iter().map(|(t, _)| t).collect::<Vec<_>>(),
            "{label}: the targets"
        );
        for ((target, was), (_, is)) in before.iter().zip(&after) {
            assert!(
                was == is,
                "{label}: {target} isn't byte for byte what it was"
            );
        }
        snapshot
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip: xvfb-run"]
    fn plain_text_comes_back() {
        let _one = one_at_a_time();
        xclip_in("UTF8_STRING", "vorher äöü\nzweite Zeile".as_bytes());
        round_trip("plain text");
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip: xvfb-run"]
    fn formatted_text_comes_back() {
        let _one = one_at_a_time();
        xclip_in("text/html", b"<b>fett</b> und <i>schr\xc3\xa4g</i>");
        round_trip("formatted text from xclip");
        // As a browser offers it: HTML, its text, and TEXT as UTF-8.
        x11::serve(vec![
            offer("text/html", b"<b>fett</b>"),
            offer("text/plain;charset=utf-8", b"fett"),
            offer("UTF8_STRING", b"fett"),
            Offer {
                target: "TEXT".into(),
                kind: "UTF8_STRING".into(),
                format: 8,
                data: b"fett".to_vec(),
            },
        ])
        .unwrap();
        round_trip("formatted text with several targets");
    }

    // 20 MB: past the X server's largest request, so xclip hands it over
    // in increments, and DanyWhere does the same when it puts it back.
    #[test]
    #[ignore = "needs an X server of its own and xclip: xvfb-run"]
    fn a_large_image_comes_back_byte_for_byte() {
        let _one = one_at_a_time();
        xclip_in("image/png", &noise(20 * 1024 * 1024));
        round_trip("a 20 MB image");
        xclip_in("image/png", &noise(4096));
        round_trip("a small image");
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip: xvfb-run"]
    fn files_come_back() {
        let _one = one_at_a_time();
        // As Nautilus offers two copied files.
        x11::serve(vec![
            offer(
                "x-special/gnome-copied-files",
                b"copy\nfile:///tmp/a.txt\nfile:///tmp/b%20c.txt",
            ),
            offer(
                "text/uri-list",
                b"file:///tmp/a.txt\r\nfile:///tmp/b%20c.txt\r\n",
            ),
            offer("UTF8_STRING", b"/tmp/a.txt\n/tmp/b c.txt"),
        ])
        .unwrap();
        round_trip("files");
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip: xvfb-run"]
    fn several_formats_at_once_come_back() {
        let _one = one_at_a_time();
        x11::serve(vec![
            offer("application/x-app-cells", &[0, 1, 2, 0, 255, 254]),
            offer("text/html", b"<table><tr><td>1</td></tr></table>"),
            offer("image/png", &noise(70_000)),
            offer("UTF8_STRING", b"1"),
            Offer {
                target: "x-app/numbers".into(),
                kind: "INTEGER".into(),
                format: 32,
                data: [7u32, 8, 9].iter().flat_map(|n| n.to_ne_bytes()).collect(),
            },
        ])
        .unwrap();
        let snapshot = round_trip("several formats");
        assert_eq!(snapshot.items.len(), 1);
        assert_eq!(snapshot.items[0].len(), 5);
    }

    // KeePassXC marks a copied password this way; Klipper leaves it out of
    // its history, and does so again after the put-back.
    #[test]
    #[ignore = "needs an X server of its own and xclip: xvfb-run"]
    fn a_marked_password_stays_marked() {
        let _one = one_at_a_time();
        x11::serve(vec![
            offer("UTF8_STRING", b"geheim"),
            offer(KDE_PASSWORD_HINT, KDE_SECRET),
        ])
        .unwrap();
        let snapshot = round_trip("a marked password");
        assert!(snapshot.has_type(KDE_PASSWORD_HINT));
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip: xvfb-run"]
    fn an_empty_clipboard_is_empty_again() {
        let _one = one_at_a_time();
        x11::clear().unwrap();
        assert_eq!(x11::is_empty(), Ok(true));
        let snapshot = round_trip("an empty clipboard");
        assert!(snapshot.is_empty());
        assert_eq!(x11::is_empty(), Ok(true));
        assert_eq!(xclip_out("UTF8_STRING"), None);
        xclip_in("UTF8_STRING", b"da");
        assert_eq!(x11::is_empty(), Ok(false));
    }

    // Whether the dictation is still on the clipboard when its put-back is
    // due: the number of DanyWhere's offer while it holds the clipboard.
    #[test]
    #[ignore = "needs an X server of its own and xclip: xvfb-run"]
    fn the_offer_holding_the_clipboard_is_known() {
        let _one = one_at_a_time();
        x11::serve(dictation_offers(DICTATION, true)).unwrap();
        let first = x11::holding_offer();
        assert_ne!(first, 0);
        x11::serve(dictation_offers("noch eins", true)).unwrap();
        let second = x11::holding_offer();
        assert_ne!(second, 0);
        assert_ne!(second, first);
        xclip_in("UTF8_STRING", b"vom Menschen kopiert");
        assert_eq!(x11::holding_offer(), 0);
    }

    #[test]
    #[ignore = "needs an X server of its own and xclip: xvfb-run"]
    fn a_clipboard_past_the_bytes_limit_isn_t_saved() {
        let _one = one_at_a_time();
        xclip_in("image/png", &noise(5000));
        let small = Limits {
            time: LIMITS.time,
            bytes: 4000,
        };
        assert_eq!(read_within(small, x11::capture), None);
    }

    // A program that offers a target and never sends it holds the read up
    // for the time limit only.
    #[test]
    #[ignore = "needs an X server of its own and xclip: xvfb-run"]
    fn a_target_that_never_comes_holds_the_read_up_for_its_limit_only() {
        let _one = one_at_a_time();
        let _owner = silent_owner::Owner::start("x-app/never");
        let started = Instant::now();
        assert_eq!(capture(), None);
        let took = started.elapsed();
        assert!(took < LIMITS.time + Duration::from_millis(250), "{took:?}");
    }

    /// An owner that offers UTF8_STRING and one target it never sends,
    /// written here with x11rb alone.
    mod silent_owner {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        use x11rb::connection::Connection;
        use x11rb::protocol::xproto::{
            AtomEnum, ConnectionExt, CreateWindowAux, EventMask, PropMode, SelectionNotifyEvent,
            WindowClass, SELECTION_NOTIFY_EVENT,
        };
        use x11rb::protocol::Event;
        use x11rb::wrapper::ConnectionExt as _;
        use x11rb::{CURRENT_TIME, NONE};

        pub struct Owner(Arc<AtomicBool>);

        impl Owner {
            pub fn start(silent: &'static str) -> Self {
                let stop = Arc::new(AtomicBool::new(false));
                let (ready, owned) = std::sync::mpsc::channel();
                let flag = stop.clone();
                std::thread::spawn(move || {
                    let (conn, screen) = x11rb::connect(None).unwrap();
                    let root = conn.setup().roots[screen].root;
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
                        &CreateWindowAux::new().event_mask(EventMask::NO_EVENT),
                    )
                    .unwrap();
                    let atom = |name: &str| {
                        conn.intern_atom(false, name.as_bytes())
                            .unwrap()
                            .reply()
                            .unwrap()
                            .atom
                    };
                    let (clipboard, targets, utf8, silent) = (
                        atom("CLIPBOARD"),
                        atom("TARGETS"),
                        atom("UTF8_STRING"),
                        atom(silent),
                    );
                    conn.set_selection_owner(window, clipboard, CURRENT_TIME)
                        .unwrap();
                    conn.flush().unwrap();
                    ready.send(()).unwrap();
                    while !flag.load(Ordering::SeqCst) {
                        let Ok(Some(event)) = conn.poll_for_event() else {
                            std::thread::sleep(std::time::Duration::from_millis(5));
                            continue;
                        };
                        let Event::SelectionRequest(req) = event else {
                            continue;
                        };
                        if req.target == silent {
                            continue;
                        }
                        let property = if req.target == targets {
                            conn.change_property32(
                                PropMode::REPLACE,
                                req.requestor,
                                req.property,
                                AtomEnum::ATOM,
                                &[targets, utf8, silent],
                            )
                            .unwrap();
                            req.property
                        } else if req.target == utf8 {
                            conn.change_property8(
                                PropMode::REPLACE,
                                req.requestor,
                                req.property,
                                utf8,
                                b"da",
                            )
                            .unwrap();
                            req.property
                        } else {
                            NONE
                        };
                        let notify = SelectionNotifyEvent {
                            response_type: SELECTION_NOTIFY_EVENT,
                            sequence: 0,
                            time: req.time,
                            requestor: req.requestor,
                            selection: req.selection,
                            target: req.target,
                            property,
                        };
                        conn.send_event(false, req.requestor, EventMask::NO_EVENT, notify)
                            .unwrap();
                        conn.flush().unwrap();
                    }
                });
                owned.recv().unwrap();
                Owner(stop)
            }
        }

        impl Drop for Owner {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
    }
}

mod wayland {
    use super::super::wayland;
    use super::*;

    fn wl_out(kind: &str) -> Option<Vec<u8>> {
        run("wl-paste", &["--no-newline", "--type", kind], None)
    }

    /// Puts `data` on the clipboard as `kind` with `wl-copy`, a program of
    /// its own that stays in the background until another one takes it.
    fn wl_in(kind: &str, data: &[u8]) {
        run("wl-copy", &["--type", kind], Some(data)).expect("wl-copy");
        wait_until(|| wl_out(kind).is_some(), "wl-copy to hold the clipboard");
    }

    fn types() -> Vec<String> {
        run("wl-paste", &["--list-types"], None)
            .map(|out| {
                String::from_utf8_lossy(&out)
                    .lines()
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The clipboard as `wl-paste` reads it, each type with its bytes,
    /// sorted: wl-clipboard-rs offers its types in an order of its own.
    fn board() -> Vec<(String, Vec<u8>)> {
        let mut board: Vec<_> = types()
            .into_iter()
            .map(|t| {
                let data = wl_out(&t).unwrap_or_else(|| panic!("wl-paste couldn't read {t}"));
                (t, data)
            })
            .collect();
        board.sort();
        board
    }

    fn capture() -> Option<ClipboardSnapshot> {
        read_within(LIMITS, wayland::capture)
    }

    fn round_trip(label: &str) -> ClipboardSnapshot {
        assert!(
            wayland::data_control(),
            "the compositor has no data-control protocol"
        );
        let before = board();
        let started = Instant::now();
        let snapshot = capture().unwrap_or_else(|| panic!("{label}: nothing saved"));
        let saved_in = started.elapsed();

        let started = Instant::now();
        wayland::serve(dictation_offers(DICTATION, true)).unwrap();
        let written_in = started.elapsed();
        assert_eq!(
            wl_out("text/plain;charset=utf-8").as_deref(),
            Some(DICTATION.as_bytes()),
            "{label}"
        );
        assert_eq!(
            wl_out(KDE_PASSWORD_HINT).as_deref(),
            Some(KDE_SECRET),
            "{label}"
        );

        let started = Instant::now();
        if snapshot.is_empty() {
            wayland::clear().unwrap();
        } else {
            wayland::serve(offers_of(&snapshot)).unwrap();
        }
        let put_back_in = started.elapsed();
        let after = board();
        println!(
            "{label}: saved in {saved_in:?}, dictation written in {written_in:?}, put back in {put_back_in:?}"
        );
        assert_eq!(
            after.iter().map(|(t, _)| t).collect::<Vec<_>>(),
            before.iter().map(|(t, _)| t).collect::<Vec<_>>(),
            "{label}: the types"
        );
        for ((kind, was), (_, is)) in before.iter().zip(&after) {
            assert!(was == is, "{label}: {kind} isn't byte for byte what it was");
        }
        snapshot
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control, wl-copy and wl-paste"]
    fn plain_text_comes_back() {
        let _one = one_at_a_time();
        wl_in(
            "text/plain;charset=utf-8",
            "vorher äöü\nzweite Zeile".as_bytes(),
        );
        round_trip("plain text");
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control, wl-copy and wl-paste"]
    fn formatted_text_comes_back() {
        let _one = one_at_a_time();
        wl_in("text/html", b"<b>fett</b>");
        round_trip("formatted text from wl-copy");
        wayland::serve(vec![
            offer("text/html", b"<b>fett</b>"),
            offer("text/plain;charset=utf-8", b"fett"),
            offer("UTF8_STRING", b"fett"),
        ])
        .unwrap();
        round_trip("formatted text with several types");
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control, wl-copy and wl-paste"]
    fn an_image_comes_back_byte_for_byte() {
        let _one = one_at_a_time();
        wl_in("image/png", &noise(10 * 1024 * 1024));
        round_trip("a 10 MB image");
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control, wl-copy and wl-paste"]
    fn files_come_back() {
        let _one = one_at_a_time();
        // As Dolphin offers two copied files.
        wayland::serve(vec![
            offer(
                "text/uri-list",
                b"file:///tmp/a.txt\r\nfile:///tmp/b%20c.txt\r\n",
            ),
            offer("x-special/gnome-copied-files", b"copy\nfile:///tmp/a.txt"),
            offer("application/x-kde-cutselection", b"0"),
            offer("text/plain;charset=utf-8", b"/tmp/a.txt\n/tmp/b c.txt"),
        ])
        .unwrap();
        round_trip("files");
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control, wl-copy and wl-paste"]
    fn several_formats_at_once_come_back() {
        let _one = one_at_a_time();
        wayland::serve(vec![
            offer("application/x-app-cells", &[0, 1, 2, 0, 255, 254]),
            offer("text/html", b"<table><tr><td>1</td></tr></table>"),
            offer("image/png", &noise(70_000)),
            offer("text/plain;charset=utf-8", b"1"),
        ])
        .unwrap();
        let snapshot = round_trip("several formats");
        assert_eq!(snapshot.items[0].len(), 4);
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control, wl-copy and wl-paste"]
    fn a_marked_password_stays_marked() {
        let _one = one_at_a_time();
        wayland::serve(vec![
            offer("text/plain;charset=utf-8", b"geheim"),
            offer(KDE_PASSWORD_HINT, KDE_SECRET),
        ])
        .unwrap();
        let snapshot = round_trip("a marked password");
        assert!(snapshot.has_type(KDE_PASSWORD_HINT));
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control, wl-copy and wl-paste"]
    fn an_empty_clipboard_is_empty_again() {
        let _one = one_at_a_time();
        wayland::clear().unwrap();
        wait_until(|| wayland::is_empty() == Ok(true), "an empty clipboard");
        let snapshot = round_trip("an empty clipboard");
        assert!(snapshot.is_empty());
        wait_until(
            || wayland::is_empty() == Ok(true),
            "an empty clipboard again",
        );
        wl_in("text/plain", b"da");
        assert_eq!(wayland::is_empty(), Ok(false));
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control, wl-copy and wl-paste"]
    fn the_offer_holding_the_clipboard_is_known() {
        let _one = one_at_a_time();
        wayland::serve(dictation_offers(DICTATION, true)).unwrap();
        let first = super::super::holding();
        assert_ne!(first, 0);
        wl_in("text/plain", b"vom Menschen kopiert");
        wait_until(
            || super::super::holding() == 0,
            "the offer to lose the clipboard",
        );
    }

    #[test]
    #[ignore = "needs a Wayland compositor with data-control, wl-copy and wl-paste"]
    fn a_clipboard_past_the_bytes_limit_isn_t_saved() {
        let _one = one_at_a_time();
        wl_in("image/png", &noise(5000));
        let small = Limits {
            time: LIMITS.time,
            bytes: 4000,
        };
        assert_eq!(read_within(small, wayland::capture), None);
    }
}

/// Waits up to two seconds for `done`.
fn wait_until(done: impl Fn() -> bool, what: &str) {
    let deadline = Instant::now() + Duration::from_secs(2);
    while !done() {
        assert!(Instant::now() < deadline, "waited in vain for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}
